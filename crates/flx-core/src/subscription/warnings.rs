//! Structured, sanitized subscription import warnings (zero raw URL/token leakage).

use std::net::{Ipv4Addr, Ipv6Addr};

use serde::{Deserialize, Serialize};

use crate::config::ConfigError;
use crate::config::legacy::ImportReport;
use crate::config::uri::parse_share_uri;
use crate::subscription::guard::{
    MAX_SUBSCRIPTION_NODES, has_control_char, validate_imported_node_host_with_loopback,
};

/// Upper bound on stored warnings per subscription import to prevent memory amplification.
pub const MAX_IMPORT_WARNINGS: usize = 64;
const MAX_WARNING_NAME_CHARS: usize = 64;

/// Machine-stable warning classification emitted when a single malformed, unsupported,
/// or SSRF-blocked node is skipped while the rest of the subscription imports cleanly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportWarningCode {
    MalformedNode,
    InvalidPort,
    UnsupportedProtocol,
    EmptyHost,
    SsrfHostRejected,
    ControlCharRejected,
    ReservedOutboundName,
    LegacyWeakCrypto,
    ProviderRefreshFailed,
    DialerProxyInvalid,
}

impl ImportWarningCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MalformedNode => "malformed_node",
            Self::InvalidPort => "invalid_port",
            Self::UnsupportedProtocol => "unsupported_protocol",
            Self::EmptyHost => "empty_host",
            Self::SsrfHostRejected => "ssrf_host_rejected",
            Self::ControlCharRejected => "control_char_rejected",
            Self::ReservedOutboundName => "reserved_outbound_name",
            Self::LegacyWeakCrypto => "legacy_weak_crypto",
            Self::ProviderRefreshFailed => "provider_refresh_failed",
            Self::DialerProxyInvalid => "dialer_proxy_invalid",
        }
    }
}

/// Sanitized structured warning for a skipped or flagged subscription node.
/// NEVER contains raw subscription URLs, share URIs, query strings, passwords, or tokens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportWarning {
    pub code: ImportWarningCode,
    pub index: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_name: Option<String>,
    pub reason: String,
}

impl ImportWarning {
    /// Construct a sanitized warning, scrubbing any control chars or URI/credential tokens from `node_name`.
    pub fn sanitized(
        code: ImportWarningCode,
        index: usize,
        raw_name: Option<&str>,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            code,
            index,
            node_name: raw_name.and_then(sanitize_warning_node_name),
            reason: reason.into(),
        }
    }

    /// Format a compact, redacted human summary line safe for `SubscriptionImportResult.warnings`.
    pub fn summary_line(&self) -> String {
        match &self.node_name {
            Some(name) => format!(
                "[{}] node #{} ({name}): {}",
                self.code.as_str(),
                self.index,
                self.reason
            ),
            None => format!(
                "[{}] node #{}: {}",
                self.code.as_str(),
                self.index,
                self.reason
            ),
        }
    }
}

/// Push a bounded warning into a list without exceeding `MAX_IMPORT_WARNINGS`.
pub fn push_import_warning(list: &mut Vec<ImportWarning>, warning: ImportWarning) {
    if list.len() < MAX_IMPORT_WARNINGS {
        list.push(warning);
    }
}

/// Scrub node display names for warnings: validate & redact against the FULL input FIRST
/// (refusing any `scheme://`, query/credential delimiters, `user:pass`, or raw IP literals
/// even when located past char 64), and only THEN truncate strictly on UTF-8 char boundaries.
pub fn sanitize_warning_node_name(raw: &str) -> Option<String> {
    let full_cleaned: String = raw.chars().filter(|c| !c.is_control()).collect();
    let trimmed = full_cleaned.trim();
    if trimmed.is_empty() || contains_sensitive_warning_pattern(trimmed) {
        return None;
    }
    let bounded: String = trimmed.chars().take(MAX_WARNING_NAME_CHARS).collect();
    let final_name = bounded.trim();
    if final_name.is_empty() {
        None
    } else {
        Some(final_name.to_string())
    }
}

/// Return `Some(node_name)` for a rejected node warning ONLY when the warning classification
/// and node name cannot echo an SSRF host, malformed credential, or raw server string.
pub fn safe_warning_node_name<'a>(
    code: ImportWarningCode,
    node_name: &'a str,
    server: &str,
) -> Option<&'a str> {
    if matches!(
        code,
        ImportWarningCode::SsrfHostRejected
            | ImportWarningCode::MalformedNode
            | ImportWarningCode::ControlCharRejected
    ) {
        return None;
    }
    let srv = server.trim().trim_start_matches('[').trim_end_matches(']');
    if !srv.is_empty()
        && node_name
            .to_ascii_lowercase()
            .contains(&srv.to_ascii_lowercase())
    {
        return None;
    }
    Some(node_name)
}

/// Build a fallback synthetic node name when a share URI or SIP008 entry has no remark/fragment.
/// Never interpolates malformed credentials, URL tokens, or SSRF/non-global hosts into `node.name`.
pub(crate) fn synthetic_node_name(prefix: &str, server: &str, port: u16) -> String {
    let trimmed = server.trim();
    let clean_global = !trimmed.is_empty()
        && !has_control_char(trimmed)
        && !trimmed.contains("://")
        && !trimmed.contains('?')
        && !trimmed.contains('@')
        && !trimmed.contains('=')
        && !trimmed.contains('&')
        && validate_imported_node_host_with_loopback(trimmed, true, false).is_ok();
    if clean_global {
        format!("{prefix}-{trimmed}:{port}")
    } else {
        format!("{prefix}-node:{port}")
    }
}

fn contains_sensitive_warning_pattern(s: &str) -> bool {
    s.contains("://")
        || s.contains('?')
        || s.contains('@')
        || s.contains('=')
        || s.contains('&')
        || contains_credential_colon(s)
        || contains_raw_ip_literal(s)
}

fn contains_credential_colon(s: &str) -> bool {
    let mut chars = s.chars().peekable();
    let mut prev: Option<char> = None;
    while let Some(cur) = chars.next() {
        if cur == ':'
            && prev.is_some_and(|p| !p.is_whitespace())
            && chars.peek().is_some_and(|n| !n.is_whitespace())
        {
            return true;
        }
        prev = Some(cur);
    }
    false
}

fn contains_raw_ip_literal(s: &str) -> bool {
    for seg in s.split(|c: char| !c.is_ascii_digit() && c != '.') {
        if seg.contains('.') && seg.parse::<Ipv4Addr>().is_ok() {
            return true;
        }
    }
    for seg in s.split(|c: char| !c.is_ascii_hexdigit() && c != ':' && c != '.') {
        if seg.matches(':').count() >= 2 && seg.parse::<Ipv6Addr>().is_ok() {
            return true;
        }
    }
    false
}

/// Classify a per-node validation or parsing `ConfigError` into a stable `ImportWarningCode`
/// and a redacted reason string (never echoing raw hosts, URIs, or credentials).
pub fn classify_node_error(err: &ConfigError) -> (ImportWarningCode, &'static str) {
    let msg = err.to_string().to_ascii_lowercase();
    if msg.contains("ssrf") || msg.contains("non-global") || msg.contains("loopback") {
        (
            ImportWarningCode::SsrfHostRejected,
            "rejected non-global or SSRF-blocked host",
        )
    } else if msg.contains("control") || msg.contains("nul") || msg.contains("invisible") {
        (
            ImportWarningCode::ControlCharRejected,
            "rejected forbidden control or invisible characters",
        )
    } else if msg.contains("port") {
        (ImportWarningCode::InvalidPort, "invalid or missing port")
    } else if msg.contains("empty host") || msg.contains("missing 'server'") {
        (ImportWarningCode::EmptyHost, "missing or empty server host")
    } else if msg.contains("unsupported") {
        (
            ImportWarningCode::UnsupportedProtocol,
            "unsupported proxy protocol or URI scheme",
        )
    } else {
        (
            ImportWarningCode::MalformedNode,
            "malformed node fields or invalid host syntax",
        )
    }
}

/// Fault-tolerant multi-line share URI parser: skips single malformed/unsupported lines with
/// redacted `ImportWarning`s (never echoing raw URIs or tokens) while enforcing anti-OOM caps
/// and failing closed when zero valid URIs are parsed.
pub(crate) fn parse_uri_lines_tolerant(text: &str) -> Result<ImportReport, ConfigError> {
    let mut nodes = Vec::new();
    let mut import_warnings = Vec::new();
    let mut seen = 0usize;
    let mut skipped_nodes = 0usize;
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let idx = seen;
        seen += 1;
        if seen > MAX_SUBSCRIPTION_NODES {
            return Err(ConfigError::ParseError(format!(
                "URI subscription exceeds maximum {MAX_SUBSCRIPTION_NODES} nodes"
            )));
        }
        if has_control_char(l) {
            skipped_nodes += 1;
            push_import_warning(
                &mut import_warnings,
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
                skipped_nodes += 1;
                let (code, reason) = classify_node_error(&err);
                push_import_warning(
                    &mut import_warnings,
                    ImportWarning::sanitized(code, idx, None, reason),
                );
            }
        }
    }
    if nodes.is_empty() {
        return Err(ConfigError::ParseError(
            "no valid share URIs parsed from subscription".to_string(),
        ));
    }
    Ok(ImportReport {
        format: "uri_bundle".to_string(),
        nodes,
        import_warnings,
        skipped_nodes,
        ..Default::default()
    })
}
