//! Core constants, routing selectors, request DTOs, and public snapshots for transparent TCP tunnels.

use flx_core::{GuardrailError, QosClass};
use serde::{Deserialize, Serialize};

/// Maximum concurrent transparent TCP tunnels per daemon instance.
pub const MAX_TUNNELS: usize = 64;
/// Default tunnel TTL in seconds (1 hour).
pub const DEFAULT_TUNNEL_TTL_SECS: u64 = 3_600;
/// Hard upper bound for tunnel TTL in seconds (24 hours).
pub const MAX_TUNNEL_TTL_SECS: u64 = 86_400;
/// Maximum concurrent forwarded TCP connections per tunnel.
pub const MAX_CONNS_PER_TUNNEL: usize = 256;

/// Routing decision mode for a transparent TCP tunnel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TunnelVia {
    Direct,
    Auto,
    Outbound(String),
    Group(String),
    Circle(String),
}

impl TunnelVia {
    /// Canonical string representation surfaced in `tunnel.open` / `tunnel.list`.
    pub fn label(&self) -> String {
        match self {
            Self::Direct => "direct".to_string(),
            Self::Auto => "auto".to_string(),
            Self::Outbound(name) => name.clone(),
            Self::Group(gid) => format!("group:{gid}"),
            Self::Circle(cid) => format!("circle:{cid}"),
        }
    }

    /// Parse a trimmed `--via` / `via` selector string.
    pub fn parse_selector(raw: &str) -> Result<Self, GuardrailError> {
        let s = raw.trim();
        if s.is_empty() || s.len() > 128 || s.chars().any(char::is_control) {
            return Err(GuardrailError::invalid_argument(
                "via",
                "via must be a safe non-empty route selector",
            ));
        }
        if s.eq_ignore_ascii_case("direct") {
            return Ok(Self::Direct);
        }
        if s.eq_ignore_ascii_case("auto") {
            return Ok(Self::Auto);
        }
        if let Some(cid) = s.strip_prefix("circle:") {
            let cid = cid.trim();
            if cid.is_empty() {
                return Err(GuardrailError::invalid_argument(
                    "via",
                    "circle selector requires non-empty circle_id",
                ));
            }
            return Ok(Self::Circle(cid.to_string()));
        }
        if let Some(gid) = s.strip_prefix("group:") {
            let gid = gid.trim();
            if gid.is_empty() {
                return Err(GuardrailError::invalid_argument(
                    "via",
                    "group selector requires non-empty group_id",
                ));
            }
            return Ok(Self::Group(gid.to_string()));
        }
        if let Some(name) = s.strip_prefix("outbound:") {
            let name = name.trim();
            if name.is_empty() {
                return Err(GuardrailError::invalid_argument(
                    "via",
                    "outbound selector requires non-empty name",
                ));
            }
            return Ok(Self::Outbound(name.to_string()));
        }
        Ok(Self::Outbound(s.to_string()))
    }
}

/// Request specification to open a local transparent TCP forwarding tunnel.
#[derive(Debug, Clone)]
pub struct TunnelOpenRequest {
    pub target_host: String,
    pub target_port: u16,
    pub via: TunnelVia,
    pub ttl_secs: u64,
    pub owner_app: String,
    pub qos_class: QosClass,
    pub keepalive_secs: Option<u64>,
    pub max_idle_secs: Option<u64>,
    pub reuse_key: Option<String>,
    pub via_hops: Vec<String>,
}

/// Public snapshot of an active transparent TCP tunnel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TunnelInfo {
    pub tunnel_id: String,
    pub target_host: String,
    pub target_port: u16,
    pub listen_addr: String,
    pub owner_app: String,
    pub via: String,
    pub qos_class: QosClass,
    pub keepalive_secs: Option<u64>,
    pub max_idle_secs: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reuse_key: Option<String>,
    pub via_hops: Vec<String>,
    pub reused: bool,
    pub active_conns: u64,
    pub bytes_tx: u64,
    pub bytes_rx: u64,
    #[serde(default)]
    pub last_activity_ms: u64,
    pub expires_at: u64,
}
