//! Value types, bounds, and host sanitization helpers for `ConnTracker` (Wave 60).

use flx_core::routing::flow_diag::{FlowTimings, is_blocked_flow, is_timeout_or_rst, non_zero_ms};
use flx_core::{GuardrailError, VecMap};
use serde::Serialize;

/// Hard cap on simultaneously tracked active connections (anti-OOM).
pub const MAX_ACTIVE_CONNS: usize = 512;
/// Hard cap on closed connection history ring buffer entries (anti-OOM).
pub const MAX_HISTORY_CONNS: usize = 1024;
/// Maximum retained byte length for connection host strings (RFC 1035 FQDN ceiling).
pub const MAX_CONN_HOST_LEN: usize = 255;
/// Maximum retained byte length for rule/outbound metadata fields.
pub const MAX_CONN_META_LEN: usize = 128;
/// Default page size for `conn.list`.
pub const DEFAULT_CONN_LIST_LIMIT: usize = 100;
/// Maximum page size for `conn.list`.
pub const MAX_CONN_LIST_LIMIT: usize = 512;

/// Lifecycle state of a tracked connection (RSI #06 Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnState {
    Active,
    Closed,
}

/// Filter selector for `conn.list`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConnStateFilter {
    #[default]
    Active,
    Closed,
    All,
}

impl ConnStateFilter {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Closed => "closed",
            Self::All => "all",
        }
    }
}

/// Specification supplied when opening a tracked connection.
#[derive(Debug, Clone)]
pub struct ConnOpenSpec {
    pub network: String,
    pub host: String,
    pub port: u16,
    pub rule_type: String,
    pub rule_payload: String,
    pub group: Option<String>,
    pub outbound: String,
    pub circle_id: Option<String>,
}

/// Optional Surge-grade flow telemetry attached to a tracked connection (Wave 90A).
/// All timing fields are strictly positive milliseconds (`0` is normalized to `None`).
#[derive(Debug, Clone, Default)]
pub struct ConnFlowMeta {
    pub process_name: Option<String>,
    pub app_name: Option<String>,
    pub dns_ms: Option<u64>,
    pub connect_ms: Option<u64>,
    pub tls_ms: Option<u64>,
    pub ttfb_ms: Option<u64>,
    pub rtt_ms: Option<u64>,
    pub status: Option<String>,
    pub close_reason: Option<String>,
}

/// Public snapshot of an active or closed connection record (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConnRecord {
    pub id: String,
    pub network: String,
    pub host: String,
    pub port: u16,
    pub rule_type: String,
    pub rule_payload: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    pub outbound: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub circle_id: Option<String>,
    pub state: ConnState,
    pub upload_bytes: u64,
    pub download_bytes: u64,
    pub started_at_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub closed_at_ms: Option<u64>,
    pub duration_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub process_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flow_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub close_reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dns_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connect_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tls_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ttfb_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rtt_ms: Option<u64>,
}

impl ConnRecord {
    pub fn effective_status(&self) -> &str {
        if let Some(ref s) = self.flow_status {
            return s.as_str();
        }
        if is_blocked_flow(&self.outbound, None) {
            return "blocked";
        }
        if is_timeout_or_rst(None, self.close_reason.as_deref()) {
            return "timeout_or_rst";
        }
        match self.state {
            ConnState::Active => "active",
            ConnState::Closed => "closed",
        }
    }

    pub const fn timings(&self) -> FlowTimings {
        FlowTimings {
            dns_ms: non_zero_ms(self.dns_ms),
            connect_ms: non_zero_ms(self.connect_ms),
            tls_ms: non_zero_ms(self.tls_ms),
            ttfb_ms: non_zero_ms(self.ttfb_ms),
            rtt_ms: non_zero_ms(self.rtt_ms),
        }
    }
}

/// Filter parameters for `conn.list`.
#[derive(Debug, Clone)]
pub struct ConnListFilter {
    pub state: ConnStateFilter,
    pub outbound: Option<String>,
    pub circle_id: Option<String>,
    pub rule_type: Option<String>,
    pub query: Option<String>,
    pub limit: usize,
}

impl Default for ConnListFilter {
    fn default() -> Self {
        Self {
            state: ConnStateFilter::Active,
            outbound: None,
            circle_id: None,
            rule_type: None,
            query: None,
            limit: DEFAULT_CONN_LIST_LIMIT,
        }
    }
}

/// Paginated list result returned by [`super::ConnTracker::list`].
#[derive(Debug, Clone)]
pub struct ConnListPage {
    pub state: ConnStateFilter,
    pub connections: Vec<ConnRecord>,
    pub total_matched: usize,
    pub active_count: usize,
    pub closed_history_count: usize,
}

/// Per-outbound aggregated counters surfaced in `conn.stats`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct OutboundConnStats {
    pub active_count: usize,
    pub closed_count: usize,
    pub total_count: usize,
    pub upload_bytes: u64,
    pub download_bytes: u64,
}

/// Aggregate telemetry snapshot returned by `conn.stats`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConnStatsSnapshot {
    pub active_count: usize,
    pub closed_history_count: usize,
    pub max_active_conns: usize,
    pub max_history_conns: usize,
    pub total_opened: u64,
    pub total_closed: u64,
    pub total_upload_bytes: u64,
    pub total_download_bytes: u64,
    pub by_outbound: VecMap<String, OutboundConnStats>,
}

pub(crate) fn validate_network(raw: &str) -> Result<String, GuardrailError> {
    let trimmed = raw.trim().to_ascii_lowercase();
    match trimmed.as_str() {
        "tcp" | "udp" => Ok(trimmed),
        _ => Err(GuardrailError::invalid_argument(
            "network",
            "network must be tcp or udp",
        )),
    }
}

/// Strictly reject control characters / CRLF / invisible chars in connection hostnames,
/// and bound length to `MAX_CONN_HOST_LEN` (255 bytes) to prevent OOM.
pub fn validate_conn_host(raw: &str) -> Result<String, GuardrailError> {
    if raw.chars().any(is_forbidden_control_char) {
        return Err(GuardrailError::invalid_argument(
            "host",
            "host contains forbidden control or CRLF characters",
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(GuardrailError::invalid_argument(
            "host",
            "host must not be empty",
        ));
    }
    Ok(truncate_utf8(trimmed, MAX_CONN_HOST_LEN))
}

/// Strip control characters / CRLF and truncate to `MAX_CONN_HOST_LEN` for passive wire hooks.
pub fn sanitize_conn_host_lossy(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !is_forbidden_control_char(*c))
        .collect();
    truncate_utf8(cleaned.trim(), MAX_CONN_HOST_LEN)
}

pub(crate) fn sanitize_meta_field(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !is_forbidden_control_char(*c))
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        truncate_utf8(trimmed, MAX_CONN_META_LEN)
    }
}

pub(crate) fn is_forbidden_control_char(c: char) -> bool {
    c.is_control() || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{FEFF}')
}

fn truncate_utf8(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}
