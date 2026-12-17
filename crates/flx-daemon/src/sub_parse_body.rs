//! Multi-format subscription body parser with info-banner extraction & host/control-char guards.

use std::net::IpAddr;

use flx_core::config::import::import_with_report;
use flx_core::config::surge::is_surge_or_shadowrocket_conf;
use flx_core::config::uri::{decode_base64_flexible, parse_share_uri};
use flx_core::config::wg_quick::is_wg_quick_conf;
use flx_core::host::is_non_global_ipv6;
use flx_core::subscription::guard::{
    MAX_SUBSCRIPTION_PAYLOAD_BYTES, SubscriptionInfoMetadata, has_control_char,
    validate_and_sanitize_node,
};
use flx_core::{
    GuardrailError, OutboundNode, is_hard_info_placeholder_node, is_info_placeholder_name,
    is_reserved_outbound_name,
};

#[derive(Debug, Clone)]
pub(crate) struct ParsedSubscription {
    pub format: String,
    pub nodes: Vec<OutboundNode>,
    pub rules_count: usize,
    pub skipped_count: usize,
    pub filtered_info_count: usize,
    pub info_metadata: SubscriptionInfoMetadata,
    pub warnings: Vec<String>,
}

/// Backward-compatible subscription body parser supporting all 5 formats (Sing-box JSON,
/// SIP008 JSON, Shadowrocket/Surge INI, Clash YAML, Base64/plain URIs) + info metadata extraction.
pub(crate) fn parse_subscription_body(
    raw: &str,
    group: &str,
) -> Result<ParsedSubscription, GuardrailError> {
    parse_subscription_body_with_opts(raw, group, false, false)
}

/// Multi-format subscription body parser with configurable info-node filtering & strict SSRF host check.
pub(crate) fn parse_subscription_body_with_opts(
    raw: &str,
    group: &str,
    filter_info_nodes: bool,
    reject_non_global_hosts: bool,
) -> Result<ParsedSubscription, GuardrailError> {
    if raw.len() > MAX_SUBSCRIPTION_PAYLOAD_BYTES {
        return Err(GuardrailError::invalid_argument(
            "url",
            "subscription response exceeds 1 MiB limit",
        ));
    }
    if raw.contains('\0') {
        return Err(GuardrailError::invalid_argument(
            "url",
            "subscription response contains forbidden NUL byte",
        ));
    }
    let trimmed = raw.strip_prefix('\u{FEFF}').unwrap_or(raw).trim();
    if trimmed.is_empty() {
        return Err(GuardrailError::invalid_argument(
            "url",
            "subscription response is empty",
        ));
    }

    let is_structured = is_structured_payload(trimmed);
    let mut parsed = if !is_structured && trimmed.contains("://") {
        parse_uri_lines_tolerant(trimmed, "uri_bundle")
    } else if !is_structured && let Some(decoded) = decode_base64_flexible(trimmed) {
        if decoded.len() > MAX_SUBSCRIPTION_PAYLOAD_BYTES {
            return Err(GuardrailError::invalid_argument(
                "url",
                "decoded base64 subscription exceeds 1 MiB limit",
            ));
        }
        let dec = decoded.strip_prefix('\u{FEFF}').unwrap_or(&decoded).trim();
        if !is_structured_payload(dec) && dec.contains("://") {
            parse_uri_lines_tolerant(dec, "uri_bundle")
        } else {
            parse_via_universal_importer(dec)?
        }
    } else {
        parse_via_universal_importer(trimmed)?
    };

    let mut accepted = Vec::with_capacity(parsed.nodes.len());
    for mut node in parsed.nodes {
        if has_control_char(&node.name) || has_control_char(&node.server) {
            return Err(GuardrailError::invalid_argument(
                "url",
                "subscription node contains forbidden control characters",
            ));
        }
        if is_reserved_outbound_name(&node.name) {
            parsed.skipped_count += 1;
            if parsed.warnings.len() < 16 {
                parsed.warnings.push(format!(
                    "skipped reserved built-in outbound name '{}'",
                    node.name
                ));
            }
            continue;
        }
        let is_info = is_info_placeholder_name(&node.name) || is_hard_info_placeholder_node(&node);
        if is_info {
            parsed.info_metadata.record_info_banner(&node.name);
            if filter_info_nodes {
                parsed.filtered_info_count += 1;
                continue;
            }
        }
        if !is_info {
            validate_and_sanitize_node(&mut node, reject_non_global_hosts)
                .map_err(|e| GuardrailError::invalid_argument("url", &e.to_string()))?;
            if let Ok(IpAddr::V6(v6)) = node.server.parse::<IpAddr>()
                && is_non_global_ipv6(v6)
            {
                return Err(GuardrailError::invalid_argument(
                    "url",
                    "subscription node rejected: non-global IPv6 server",
                ));
            }
        }
        node.group = Some(group.to_string());
        node.last_rtt_ms = None;
        accepted.push(node);
    }
    parsed.nodes = accepted;

    if parsed.nodes.is_empty() {
        return Err(GuardrailError::invalid_argument(
            "url",
            "no valid proxy nodes parsed from subscription",
        ));
    }

    Ok(parsed)
}

fn is_structured_payload(trimmed: &str) -> bool {
    trimmed.contains("proxies:")
        || trimmed.contains("proxy-providers:")
        || trimmed.starts_with('{')
        || trimmed.starts_with('[')
        || is_surge_or_shadowrocket_conf(trimmed)
        || is_wg_quick_conf(trimmed)
}

fn parse_uri_lines_tolerant(text: &str, format: &str) -> ParsedSubscription {
    let mut nodes = Vec::new();
    let mut skipped_count = 0usize;
    let mut warnings = Vec::new();

    for (idx, line) in text.lines().enumerate() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        match parse_share_uri(l) {
            Ok(node) => nodes.push(node),
            Err(err) => {
                skipped_count += 1;
                if warnings.len() < 16 {
                    warnings.push(format!("line {}: skipped ({err})", idx + 1));
                }
            }
        }
    }

    ParsedSubscription {
        format: format.to_string(),
        nodes,
        rules_count: 0,
        skipped_count,
        filtered_info_count: 0,
        info_metadata: SubscriptionInfoMetadata::default(),
        warnings,
    }
}

fn parse_via_universal_importer(text: &str) -> Result<ParsedSubscription, GuardrailError> {
    let report = import_with_report(text)
        .map_err(|e| GuardrailError::invalid_argument("url", &e.to_string()))?;
    let warnings: Vec<String> = report
        .legacy_warnings
        .iter()
        .map(|w| format!("{}: {}", w.node_name, w.code))
        .collect();
    let info_metadata = SubscriptionInfoMetadata {
        bytes_used: report
            .general
            .get("bytes_used")
            .and_then(|s| s.parse::<u64>().ok()),
        bytes_remaining: report
            .general
            .get("bytes_remaining")
            .and_then(|s| s.parse::<u64>().ok()),
        ..Default::default()
    };
    Ok(ParsedSubscription {
        format: report.format,
        nodes: report.nodes,
        rules_count: report.rules.len(),
        skipped_count: 0,
        filtered_info_count: 0,
        info_metadata,
        warnings,
    })
}
