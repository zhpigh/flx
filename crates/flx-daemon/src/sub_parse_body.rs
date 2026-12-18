//! Multi-format subscription body parser with info-banner extraction & host/control-char guards.

use flx_core::config::import::import_with_report;
use flx_core::config::surge::is_surge_or_shadowrocket_conf;
use flx_core::config::uri::{decode_base64_flexible, parse_share_uri};
use flx_core::config::wg_quick::is_wg_quick_conf;
use flx_core::subscription::guard::{
    MAX_SUBSCRIPTION_NODES, MAX_SUBSCRIPTION_PAYLOAD_BYTES, MAX_SUBSCRIPTION_RULES,
    SubscriptionInfoMetadata, has_control_char, validate_and_sanitize_node_with_loopback,
};
use flx_core::subscription::warnings::{
    ImportWarning, ImportWarningCode, MAX_IMPORT_WARNINGS, classify_node_error,
    push_import_warning, safe_warning_node_name,
};
use flx_core::{
    GuardrailError, OutboundNode, is_hard_info_placeholder_node, is_info_placeholder_name,
    is_reserved_outbound_name, normalize_protocol_node,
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
    pub structured_warnings: Vec<ImportWarning>,
}

fn record_sanitized_warning(
    warnings: &mut Vec<String>,
    structured: &mut Vec<ImportWarning>,
    warning: ImportWarning,
) {
    if warnings.len() < MAX_IMPORT_WARNINGS {
        warnings.push(warning.summary_line());
    }
    push_import_warning(structured, warning);
}

/// Backward-compatible subscription body parser supporting all 5 formats (Sing-box JSON,
/// SIP008 JSON, Shadowrocket/Surge INI, Clash YAML, Base64/plain URIs) + info metadata extraction.
/// Unconditionally enforces SSRF non-global host rejection (including loopback).
pub(crate) fn parse_subscription_body(
    raw: &str,
    group: &str,
) -> Result<ParsedSubscription, GuardrailError> {
    parse_subscription_body_with_opts(raw, group, false, false)
}

/// Multi-format subscription body parser with mandatory SSRF non-global host rejection.
/// `filter_info_nodes` controls only whether provider info banners are stripped from `nodes`;
/// it NEVER weakens SSRF or node validation. `allow_strict_loopback` is test-only and permits
/// solely literal `127.0.0.0/8` / `::1` (never private/link-local/metadata/NAT64/ULA/`localhost`).
pub(crate) fn parse_subscription_body_with_opts(
    raw: &str,
    group: &str,
    filter_info_nodes: bool,
    allow_strict_loopback: bool,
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
        parse_uri_lines_tolerant(trimmed, "uri_bundle")?
    } else if !is_structured && let Some(decoded) = decode_base64_flexible(trimmed) {
        if decoded.len() > MAX_SUBSCRIPTION_PAYLOAD_BYTES {
            return Err(GuardrailError::invalid_argument(
                "url",
                "decoded base64 subscription exceeds 1 MiB limit",
            ));
        }
        if decoded.contains('\0') {
            return Err(GuardrailError::invalid_argument(
                "url",
                "decoded base64 subscription contains forbidden NUL byte",
            ));
        }
        let dec = decoded.strip_prefix('\u{FEFF}').unwrap_or(&decoded).trim();
        if !is_structured_payload(dec) && dec.contains("://") {
            parse_uri_lines_tolerant(dec, "uri_bundle")?
        } else {
            parse_via_universal_importer(dec)?
        }
    } else {
        parse_via_universal_importer(trimmed)?
    };

    let mut accepted = Vec::with_capacity(parsed.nodes.len());
    for (idx, mut node) in parsed.nodes.into_iter().enumerate() {
        if has_control_char(&node.name) || has_control_char(&node.server) {
            parsed.skipped_count += 1;
            record_sanitized_warning(
                &mut parsed.warnings,
                &mut parsed.structured_warnings,
                ImportWarning::sanitized(
                    ImportWarningCode::ControlCharRejected,
                    idx,
                    None,
                    "node name or server contains forbidden control characters",
                ),
            );
            continue;
        }
        if is_reserved_outbound_name(&node.name) {
            parsed.skipped_count += 1;
            record_sanitized_warning(
                &mut parsed.warnings,
                &mut parsed.structured_warnings,
                ImportWarning::sanitized(
                    ImportWarningCode::ReservedOutboundName,
                    idx,
                    Some(&node.name),
                    "skipped reserved built-in outbound name",
                ),
            );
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
        if let Err(err) =
            validate_and_sanitize_node_with_loopback(&mut node, true, allow_strict_loopback)
        {
            parsed.skipped_count += 1;
            let (code, reason) = classify_node_error(&err);
            let raw_name = safe_warning_node_name(code, &node.name, &node.server);
            record_sanitized_warning(
                &mut parsed.warnings,
                &mut parsed.structured_warnings,
                ImportWarning::sanitized(code, idx, raw_name, reason),
            );
            continue;
        }
        normalize_protocol_node(&mut node);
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

fn parse_uri_lines_tolerant(
    text: &str,
    format: &str,
) -> Result<ParsedSubscription, GuardrailError> {
    let mut nodes = Vec::new();
    let mut skipped_count = 0usize;
    let mut warnings = Vec::new();
    let mut structured_warnings = Vec::new();
    let mut seen = 0usize;

    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let idx = seen;
        seen += 1;
        if seen > MAX_SUBSCRIPTION_NODES {
            return Err(GuardrailError::invalid_argument(
                "url",
                &format!("subscription node count exceeds maximum {MAX_SUBSCRIPTION_NODES}"),
            ));
        }
        if has_control_char(l) {
            skipped_count += 1;
            record_sanitized_warning(
                &mut warnings,
                &mut structured_warnings,
                ImportWarning::sanitized(
                    ImportWarningCode::ControlCharRejected,
                    idx,
                    None,
                    "URI line contains forbidden control characters",
                ),
            );
            continue;
        }
        match parse_share_uri(l) {
            Ok(node) => nodes.push(node),
            Err(err) => {
                skipped_count += 1;
                let (code, reason) = classify_node_error(&err);
                record_sanitized_warning(
                    &mut warnings,
                    &mut structured_warnings,
                    ImportWarning::sanitized(code, idx, None, reason),
                );
            }
        }
    }

    Ok(ParsedSubscription {
        format: format.to_string(),
        nodes,
        rules_count: 0,
        skipped_count,
        filtered_info_count: 0,
        info_metadata: SubscriptionInfoMetadata::default(),
        warnings,
        structured_warnings,
    })
}

fn parse_via_universal_importer(text: &str) -> Result<ParsedSubscription, GuardrailError> {
    let report = import_with_report(text)
        .map_err(|e| GuardrailError::invalid_argument("url", &e.to_string()))?;
    if report.nodes.len() > MAX_SUBSCRIPTION_NODES {
        return Err(GuardrailError::invalid_argument(
            "url",
            &format!("subscription node count exceeds maximum {MAX_SUBSCRIPTION_NODES}"),
        ));
    }
    if report.rules.len() > MAX_SUBSCRIPTION_RULES {
        return Err(GuardrailError::invalid_argument(
            "url",
            &format!("subscription rule count exceeds maximum {MAX_SUBSCRIPTION_RULES}"),
        ));
    }
    let mut warnings = Vec::new();
    let mut structured_warnings = Vec::new();
    for w in report.import_warnings {
        record_sanitized_warning(&mut warnings, &mut structured_warnings, w);
    }
    for (idx, lw) in report.legacy_warnings.iter().enumerate() {
        record_sanitized_warning(
            &mut warnings,
            &mut structured_warnings,
            ImportWarning::sanitized(
                ImportWarningCode::LegacyWeakCrypto,
                idx,
                Some(&lw.node_name),
                &lw.code,
            ),
        );
    }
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
        skipped_count: report.skipped_nodes,
        filtered_info_count: 0,
        info_metadata,
        warnings,
        structured_warnings,
    })
}
