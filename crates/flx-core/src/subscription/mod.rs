//! Unified multi-format subscription auto-detector and zero-friction importer.
//!
//! Auto-detects and losslessly imports all 5 mainstream subscription formats:
//! 1. Sing-box JSON (`outbounds` + `route.rules` + `route.final`)
//! 2. Shadowrocket / Surge `.conf` INI (`[Proxy]`, `[Proxy Group]`, `[Rule]`)
//! 3. SIP008 JSON (`servers` array + optional quota fields)
//! 4. Clash / Mihomo YAML (`proxies:`, `proxy-groups:`, `rules:`, providers)
//! 5. Base64-encoded or plaintext multi-line share URIs (also unwraps Base64-wrapped structured payloads)

pub mod deeplink;
pub mod guard;
pub mod normalize;
mod normalize_proto;
pub mod singbox;
mod singbox_opts;
mod singbox_rules;
pub mod sip008;
pub mod warnings;

use serde::{Serialize, Serializer};
use serde_json::Value;

use crate::config::clash::parse_clash_yaml_report;
use crate::config::legacy::{ImportReport, LegacyWeakCryptoWarning, detect_legacy_warnings};
use crate::config::surge::{
    SurgeProxyGroup, SurgeRule, is_surge_or_shadowrocket_conf, parse_surge_conf,
};
use crate::config::uri::decode_base64_flexible;
use crate::config::{
    ConfigError, OutboundNode, is_hard_info_placeholder_node, is_info_placeholder_name,
    is_reserved_outbound_name,
};
use crate::routing::RouteRule;

pub use deeplink::*;
pub use guard::{
    MAX_INFO_BANNERS, MAX_SUBSCRIPTION_NODES, MAX_SUBSCRIPTION_PAYLOAD_BYTES,
    MAX_SUBSCRIPTION_RULES, SubscriptionInfoMetadata, has_control_char,
    is_globally_routable_node_ip, is_strict_loopback_ip, validate_and_sanitize_node,
    validate_and_sanitize_node_with_loopback, validate_imported_node_host,
    validate_imported_node_host_with_loopback,
};
pub use normalize::{
    PortRange, normalize_alpn_str, normalize_protocol_node, parse_bounded_timeout_ms,
    parse_port_ranges,
};
pub use singbox::{parse_singbox_json_report, parse_singbox_json_value};
pub use sip008::{is_sip008_json_root, parse_sip008_json_report, parse_sip008_json_value};
pub use warnings::{
    ImportWarning, ImportWarningCode, MAX_IMPORT_WARNINGS, classify_node_error,
    push_import_warning, safe_warning_node_name, sanitize_warning_node_name,
};

/// Auto-detected subscription format (RSI #06 Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SubscriptionFormat {
    SingboxJson,
    ShadowrocketSurgeIni,
    Sip008Json,
    ClashYaml,
    UriBundle,
}

impl SubscriptionFormat {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SingboxJson => "singbox_json",
            Self::ShadowrocketSurgeIni => "surge_shadowrocket_conf",
            Self::Sip008Json => "sip008_json",
            Self::ClashYaml => "clash_yaml",
            Self::UriBundle => "uri_bundle",
        }
    }
}

/// Configurable bounds and safety switches for `import_subscription_with_options`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubscriptionImportOptions {
    pub max_payload_bytes: usize,
    pub max_nodes: usize,
    pub max_rules: usize,
    pub filter_info_nodes: bool,
    pub reject_non_global_hosts: bool,
}

impl Default for SubscriptionImportOptions {
    fn default() -> Self {
        Self {
            max_payload_bytes: MAX_SUBSCRIPTION_PAYLOAD_BYTES,
            max_nodes: MAX_SUBSCRIPTION_NODES,
            max_rules: MAX_SUBSCRIPTION_RULES,
            filter_info_nodes: true,
            reject_non_global_hosts: true,
        }
    }
}

/// Unified multi-format subscription import output (RSI #06 Serialize-only, redacted nodes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubscriptionImportResult {
    pub format: SubscriptionFormat,
    #[serde(serialize_with = "serialize_redacted_nodes")]
    pub nodes: Vec<OutboundNode>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub proxy_groups: Vec<SurgeProxyGroup>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<SurgeRule>,
    pub info_metadata: SubscriptionInfoMetadata,
    pub filtered_info_count: usize,
    pub skipped_count: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub structured_warnings: Vec<ImportWarning>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub legacy_warnings: Vec<LegacyWeakCryptoWarning>,
}

impl SubscriptionImportResult {
    /// Convert all representable imported rules into executable `flx-core` `RouteRule`s.
    pub fn to_route_rules(&self) -> Vec<RouteRule> {
        self.rules
            .iter()
            .enumerate()
            .filter_map(|(idx, r)| r.to_route_rule(format!("sub-rule-{idx}")))
            .collect()
    }
}

fn serialize_redacted_nodes<S: Serializer>(
    nodes: &[OutboundNode],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let views: Vec<_> = nodes.iter().map(OutboundNode::to_redacted_view).collect();
    views.serialize(serializer)
}

/// Strip optional UTF-8 BOM and surrounding whitespace.
fn strip_bom_trim(raw: &str) -> &str {
    raw.strip_prefix('\u{FEFF}').unwrap_or(raw).trim()
}

/// Auto-detect the subscription format without mutating state.
#[inline(never)]
pub fn detect_subscription_format(raw: &str) -> Option<SubscriptionFormat> {
    if raw.len() > MAX_SUBSCRIPTION_PAYLOAD_BYTES || raw.contains('\0') {
        return None;
    }
    let trimmed = strip_bom_trim(raw);
    if trimmed.is_empty() {
        return None;
    }
    if let Some(fmt) = detect_plain_format(trimmed) {
        return Some(fmt);
    }
    let decoded = decode_base64_flexible(trimmed)?;
    if decoded.len() > MAX_SUBSCRIPTION_PAYLOAD_BYTES || decoded.contains('\0') {
        return None;
    }
    let dec_trimmed = strip_bom_trim(&decoded);
    detect_plain_format(dec_trimmed)
}

fn detect_plain_format(trimmed: &str) -> Option<SubscriptionFormat> {
    if is_surge_or_shadowrocket_conf(trimmed) {
        return Some(SubscriptionFormat::ShadowrocketSurgeIni);
    }
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        let root: Value = crate::parse_strict_json_str(trimmed).ok()?;
        if is_sip008_json_root(&root) {
            return Some(SubscriptionFormat::Sip008Json);
        }
        if root.get("outbounds").and_then(Value::as_array).is_some() || root.is_array() {
            return Some(SubscriptionFormat::SingboxJson);
        }
        return None;
    }
    if trimmed.contains("proxies:") || trimmed.contains("proxy-providers:") {
        return Some(SubscriptionFormat::ClashYaml);
    }
    if trimmed.contains("://") {
        return Some(SubscriptionFormat::UriBundle);
    }
    None
}

/// Unified zero-friction auto-detecting subscription importer with strict security defaults:
/// - Enforces 1 MiB payload cap, 2048 node cap, 4096 rule cap
/// - Rejects control characters & illegal/non-global SSRF hosts (`is_non_global_ipv6` / `extract_canonical_host`)
/// - Extracts provider info pseudo-nodes (`Traffic Reset:`, `剩余流量`, `过期时间`, etc.) to `info_metadata`
pub fn import_subscription_auto(raw: &str) -> Result<SubscriptionImportResult, ConfigError> {
    import_subscription_with_options(raw, SubscriptionImportOptions::default())
}

/// Unified auto-detecting importer with configurable safety/filtering options.
#[inline(never)]
pub fn import_subscription_with_options(
    raw: &str,
    opts: SubscriptionImportOptions,
) -> Result<SubscriptionImportResult, ConfigError> {
    let cap = opts.max_payload_bytes.min(MAX_SUBSCRIPTION_PAYLOAD_BYTES);
    if raw.len() > cap {
        return Err(ConfigError::ParseError(format!(
            "subscription payload exceeds {cap} byte limit"
        )));
    }
    if raw.contains('\0') {
        return Err(ConfigError::ParseError(
            "subscription payload contains forbidden NUL byte".to_string(),
        ));
    }
    let trimmed = strip_bom_trim(raw);
    if trimmed.is_empty() {
        return Err(ConfigError::ParseError(
            "empty subscription payload".to_string(),
        ));
    }

    let (format, report, bytes_used, bytes_remaining) = parse_auto_raw(trimmed, cap)?;
    if report.nodes.len() > opts.max_nodes {
        return Err(ConfigError::ParseError(format!(
            "subscription node count {} exceeds cap {}",
            report.nodes.len(),
            opts.max_nodes
        )));
    }
    if report.rules.len() > opts.max_rules {
        return Err(ConfigError::ParseError(format!(
            "subscription rule count {} exceeds cap {}",
            report.rules.len(),
            opts.max_rules
        )));
    }

    let mut info_metadata = SubscriptionInfoMetadata {
        bytes_used,
        bytes_remaining,
        ..Default::default()
    };
    let mut accepted = Vec::with_capacity(report.nodes.len());
    let mut filtered_info_count = 0usize;
    let mut skipped_count = report.skipped_nodes;
    let mut structured_warnings = Vec::new();
    let mut warnings = Vec::new();

    for w in report.import_warnings {
        if warnings.len() < MAX_IMPORT_WARNINGS {
            warnings.push(w.summary_line());
        }
        push_import_warning(&mut structured_warnings, w);
    }

    for (idx, mut node) in report.nodes.into_iter().enumerate() {
        if has_control_char(&node.name) || has_control_char(&node.server) {
            skipped_count += 1;
            let w = ImportWarning::sanitized(
                ImportWarningCode::ControlCharRejected,
                idx,
                None,
                "node name or server contains forbidden control characters",
            );
            if warnings.len() < MAX_IMPORT_WARNINGS {
                warnings.push(w.summary_line());
            }
            push_import_warning(&mut structured_warnings, w);
            continue;
        }
        if is_reserved_outbound_name(&node.name) {
            skipped_count += 1;
            let w = ImportWarning::sanitized(
                ImportWarningCode::ReservedOutboundName,
                idx,
                Some(&node.name),
                "skipped reserved built-in outbound name",
            );
            if warnings.len() < MAX_IMPORT_WARNINGS {
                warnings.push(w.summary_line());
            }
            push_import_warning(&mut structured_warnings, w);
            continue;
        }
        let is_info = is_info_placeholder_name(&node.name) || is_hard_info_placeholder_node(&node);
        if is_info {
            info_metadata.record_info_banner(&node.name);
            if opts.filter_info_nodes {
                filtered_info_count += 1;
                continue;
            }
        }
        if let Err(err) = validate_and_sanitize_node(&mut node, opts.reject_non_global_hosts) {
            skipped_count += 1;
            let (code, reason) = classify_node_error(&err);
            let raw_name = safe_warning_node_name(code, &node.name, &node.server);
            let w = ImportWarning::sanitized(code, idx, raw_name, reason);
            if warnings.len() < MAX_IMPORT_WARNINGS {
                warnings.push(w.summary_line());
            }
            push_import_warning(&mut structured_warnings, w);
            continue;
        }
        normalize_protocol_node(&mut node);
        accepted.push(node);
    }

    if accepted.is_empty() {
        return Err(ConfigError::ParseError(
            "no valid routable proxy nodes parsed from subscription".to_string(),
        ));
    }

    let legacy_warnings = detect_legacy_warnings(&accepted);
    for (idx, lw) in legacy_warnings.iter().enumerate() {
        let w = ImportWarning::sanitized(
            ImportWarningCode::LegacyWeakCrypto,
            idx,
            Some(&lw.node_name),
            &lw.code,
        );
        if warnings.len() < MAX_IMPORT_WARNINGS {
            warnings.push(w.summary_line());
        }
        push_import_warning(&mut structured_warnings, w);
    }

    Ok(SubscriptionImportResult {
        format,
        nodes: accepted,
        proxy_groups: report.proxy_groups,
        rules: report.rules,
        info_metadata,
        filtered_info_count,
        skipped_count,
        warnings,
        structured_warnings,
        legacy_warnings,
    })
}

type RawParsedSub = (SubscriptionFormat, ImportReport, Option<u64>, Option<u64>);

fn parse_auto_raw(trimmed: &str, cap: usize) -> Result<RawParsedSub, ConfigError> {
    if let Some(res) = try_parse_plain(trimmed)? {
        return Ok(res);
    }
    if let Some(decoded) = decode_base64_flexible(trimmed) {
        if decoded.len() > cap {
            return Err(ConfigError::ParseError(format!(
                "decoded base64 subscription exceeds {cap} byte limit"
            )));
        }
        if decoded.contains('\0') {
            return Err(ConfigError::ParseError(
                "decoded base64 subscription contains forbidden NUL byte".to_string(),
            ));
        }
        let dec_trimmed = strip_bom_trim(&decoded);
        if let Some(res) = try_parse_plain(dec_trimmed)? {
            return Ok(res);
        }
    }
    Err(ConfigError::ParseError(
        "unrecognized subscription format (expected Sing-box JSON, SIP008 JSON, Shadowrocket/Surge .conf, Clash YAML, or Base64/plain share URIs)".to_string(),
    ))
}

fn try_parse_plain(trimmed: &str) -> Result<Option<RawParsedSub>, ConfigError> {
    if is_surge_or_shadowrocket_conf(trimmed) {
        return Ok(Some((
            SubscriptionFormat::ShadowrocketSurgeIni,
            parse_surge_conf(trimmed)?,
            None,
            None,
        )));
    }
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        let root: Value = crate::parse_strict_json_str(trimmed)?;
        if is_sip008_json_root(&root) {
            let (rep, used, rem) = parse_sip008_json_value(&root)?;
            return Ok(Some((SubscriptionFormat::Sip008Json, rep, used, rem)));
        }
        let rep = parse_singbox_json_value(&root)?;
        return Ok(Some((SubscriptionFormat::SingboxJson, rep, None, None)));
    }
    if trimmed.contains("proxies:") || trimmed.contains("proxy-providers:") {
        return Ok(Some((
            SubscriptionFormat::ClashYaml,
            parse_clash_yaml_report(trimmed)?,
            None,
            None,
        )));
    }
    if trimmed.contains("://") {
        let report = warnings::parse_uri_lines_tolerant(trimmed)?;
        return Ok(Some((SubscriptionFormat::UriBundle, report, None, None)));
    }
    Ok(None)
}
