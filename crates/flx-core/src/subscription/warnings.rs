//! Structured, sanitized subscription import warnings (zero raw URL/token leakage).

use serde::{Deserialize, Serialize};

use crate::config::ConfigError;
use crate::config::legacy::ImportReport;
use crate::config::uri::parse_share_uri;
use crate::subscription::guard::{MAX_SUBSCRIPTION_NODES, has_control_char};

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

/// Scrub node display names for warnings: strip control characters, refuse URI/secret patterns,
/// and bound length to `MAX_WARNING_NAME_CHARS`.
pub fn sanitize_warning_node_name(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_WARNING_NAME_CHARS)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty()
        || trimmed.contains("://")
        || trimmed.contains('?')
        || trimmed.contains('@')
    {
        return None;
    }
    Some(trimmed.to_string())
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
