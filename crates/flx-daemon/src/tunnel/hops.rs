//! Bounded multi-hop jump-chain validation (`MAX_TUNNEL_HOPS = 4`), long-lived keepalive/idle
//! policy validation, and `reuse_key` helpers for transparent TCP tunnels (`tunnel.*`).
//!
//! Every hop in `via_hops` is subjected to the exact same SSRF / non-canonical IPv4 / NAT64 /
//! `.local` / cross-circle `*.flx` / `peer.online` validation as the final tunnel target, with
//! loopback hops unconditionally blocked and cycles/duplicates rejected fail-closed.

use std::collections::BTreeSet;
use std::net::IpAddr;

use flx_core::{GuardrailError, QosClass, is_valid_identifier_slug};
use serde_json::Value;

use crate::runtime::DaemonRuntime;
use crate::tunnel::TunnelVia;
use crate::tunnel::guard::{
    ValidatedTunnelTarget, contains_control_or_invisible, parse_target_host_port,
    validate_tunnel_target,
};

/// Maximum intermediate jump hops permitted in `tunnel.open` (`via_hops`).
pub const MAX_TUNNEL_HOPS: usize = 4;
/// Minimum allowed TCP keepalive probe interval (seconds).
pub const MIN_TUNNEL_KEEPALIVE_SECS: u64 = 5;
/// Maximum allowed TCP keepalive probe interval (seconds).
pub const MAX_TUNNEL_KEEPALIVE_SECS: u64 = 300;
/// Default keepalive interval (seconds) for `QosClass::DatabaseLongLived` tunnels.
pub const DEFAULT_DB_KEEPALIVE_SECS: u64 = 30;
/// Minimum allowed idle recycle window (seconds).
pub const MIN_TUNNEL_MAX_IDLE_SECS: u64 = 30;
/// Maximum allowed idle recycle window (seconds).
pub const MAX_TUNNEL_MAX_IDLE_SECS: u64 = 86_400;
/// Default idle recycle window (seconds) for `QosClass::DatabaseLongLived` tunnels.
pub const DEFAULT_DB_MAX_IDLE_SECS: u64 = 3_600;

/// Validate optional `keepalive_secs` (`5..=300`; defaults to `Some(30)` for `database_long_lived`).
pub fn resolve_keepalive_secs(
    raw: Option<u64>,
    qos_class: QosClass,
) -> Result<Option<u64>, GuardrailError> {
    match raw {
        Some(secs) => {
            if !(MIN_TUNNEL_KEEPALIVE_SECS..=MAX_TUNNEL_KEEPALIVE_SECS).contains(&secs) {
                return Err(GuardrailError::invalid_argument(
                    "keepalive_secs",
                    &format!(
                        "keepalive_secs must be {MIN_TUNNEL_KEEPALIVE_SECS}..={MAX_TUNNEL_KEEPALIVE_SECS}"
                    ),
                ));
            }
            Ok(Some(secs))
        }
        None if qos_class.is_low_jitter_keepalive() => Ok(Some(DEFAULT_DB_KEEPALIVE_SECS)),
        None => Ok(None),
    }
}

/// Transport tunnel protocol spoken by an intermediate jump hop in `via_hops`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HopProtocol {
    /// Plain `host:port` hop: try HTTP CONNECT first, falling back to RFC 1928 SOCKS5 on mismatch.
    Auto,
    /// Explicit `socks5://host:port` RFC 1928 hop.
    Socks5,
    /// Explicit `http://host:port` HTTP CONNECT hop.
    HttpConnect,
}

/// Validated intermediate jump hop ready for chained outbound dialing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedHop {
    pub target: ValidatedTunnelTarget,
    pub protocol: HopProtocol,
}

/// Validate optional `max_idle_secs` (`30..=86400`; defaults to `Some(3600)` for `database_long_lived`).
pub fn resolve_max_idle_secs(
    raw: Option<u64>,
    qos_class: QosClass,
) -> Result<Option<u64>, GuardrailError> {
    resolve_max_idle_secs_with_min(raw, qos_class, MIN_TUNNEL_MAX_IDLE_SECS)
}

/// Validate optional `max_idle_secs` using an explicit lower bound (production always uses
/// `MIN_TUNNEL_MAX_IDLE_SECS`; test-only harnesses may lower the floor via `TunnelManager`).
pub(crate) fn resolve_max_idle_secs_with_min(
    raw: Option<u64>,
    qos_class: QosClass,
    min_secs: u64,
) -> Result<Option<u64>, GuardrailError> {
    let floor = min_secs.clamp(1, MIN_TUNNEL_MAX_IDLE_SECS);
    match raw {
        Some(secs) => {
            if !(floor..=MAX_TUNNEL_MAX_IDLE_SECS).contains(&secs) {
                return Err(GuardrailError::invalid_argument(
                    "max_idle_secs",
                    &format!("max_idle_secs must be {floor}..={MAX_TUNNEL_MAX_IDLE_SECS}"),
                ));
            }
            Ok(Some(secs))
        }
        None if qos_class.is_low_jitter_keepalive() => Ok(Some(DEFAULT_DB_MAX_IDLE_SECS)),
        None => Ok(None),
    }
}

/// Validate an optional tunnel `reuse_key` slug (`1..=64` safe identifier chars).
pub fn validate_reuse_key(raw: &str) -> Result<String, GuardrailError> {
    if contains_control_or_invisible(raw) {
        return Err(GuardrailError::invalid_argument(
            "reuse_key",
            "reuse_key contains forbidden control or invisible characters",
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 64 || !is_valid_identifier_slug(trimmed) {
        return Err(GuardrailError::invalid_argument(
            "reuse_key",
            "reuse_key must be a valid identifier slug (1..=64 chars)",
        ));
    }
    Ok(trimmed.to_string())
}

/// Parse optional JSON `via_hops` string array (`<= MAX_TUNNEL_HOPS`, non-empty, no control chars).
pub fn parse_via_hops_json(p: &Value) -> Result<Vec<String>, GuardrailError> {
    let Some(raw) = p.get("via_hops") else {
        return Ok(Vec::new());
    };
    if raw.is_null() {
        return Ok(Vec::new());
    }
    let Some(items) = raw.as_array() else {
        return Err(GuardrailError::invalid_argument(
            "via_hops",
            "via_hops must be an array of host:port strings",
        ));
    };
    if items.len() > MAX_TUNNEL_HOPS {
        return Err(GuardrailError::invalid_argument(
            "via_hops",
            &format!("via_hops exceeds MAX_TUNNEL_HOPS ({MAX_TUNNEL_HOPS})"),
        ));
    }
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(s) = item.as_str() else {
            return Err(GuardrailError::invalid_argument(
                "via_hops",
                "each via_hops entry must be a host:port string",
            ));
        };
        if contains_control_or_invisible(s) {
            return Err(GuardrailError::invalid_argument(
                "via_hops",
                "via_hops entry contains forbidden control or invisible characters",
            ));
        }
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return Err(GuardrailError::invalid_argument(
                "via_hops",
                "via_hops entries cannot be empty",
            ));
        }
        out.push(trimmed.to_string());
    }
    Ok(out)
}

/// Format a validated hop cleanly as `host:port` or `[ipv6]:port`.
pub fn format_hop_label(host: &str, port: u16) -> String {
    if matches!(host.parse::<IpAddr>(), Ok(IpAddr::V6(_))) {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

fn split_hop_scheme(raw: &str) -> (HopProtocol, &str) {
    if let Some(rest) = raw.strip_prefix("socks5://") {
        (HopProtocol::Socks5, rest)
    } else if let Some(rest) = raw.strip_prefix("http://") {
        (HopProtocol::HttpConnect, rest)
    } else {
        (HopProtocol::Auto, raw)
    }
}

fn format_validated_hop_label(protocol: HopProtocol, host: &str, port: u16) -> String {
    let base = format_hop_label(host, port);
    match protocol {
        HopProtocol::Auto => base,
        HopProtocol::Socks5 => format!("socks5://{base}"),
        HopProtocol::HttpConnect => format!("http://{base}"),
    }
}

/// Normalize an `IpAddr` for cycle/duplicate detection (collapsing IPv4-mapped IPv6 to IPv4).
pub(crate) fn canonical_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4),
        IpAddr::V4(v4) => IpAddr::V4(v4),
    }
}

/// Canonicalize a hostname or IPv4/IPv6 literal for cycle detection (`[::1]` == `[0:0::1]`).
fn canonical_host_key(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.');
    if let Ok(ip) = trimmed.parse::<IpAddr>() {
        return canonical_ip(ip).to_string();
    }
    trimmed.to_ascii_lowercase()
}

/// Validate every jump hop in `raw_hops` with full SSRF / non-canonical IPv4 / NAT64 / `.local` /
/// cross-circle `*.flx` / `peer.online` / canonical IPv6 + resolved IP alias loop checks.
/// Loopback jump hops are always rejected unless explicitly permitted by a test-only
/// `TunnelManager` toggle (`allow_loopback_hops`).
pub(crate) async fn validate_tunnel_hops(
    rt: &DaemonRuntime,
    raw_hops: &[String],
    target: &ValidatedTunnelTarget,
    via: &TunnelVia,
    allow_loopback_hops: bool,
) -> Result<(Vec<ValidatedHop>, Vec<String>), GuardrailError> {
    if raw_hops.len() > MAX_TUNNEL_HOPS {
        return Err(GuardrailError::invalid_argument(
            "via_hops",
            &format!("via_hops exceeds MAX_TUNNEL_HOPS ({MAX_TUNNEL_HOPS})"),
        ));
    }
    let mut validated = Vec::with_capacity(raw_hops.len());
    let mut labels = Vec::with_capacity(raw_hops.len());
    let mut seen_hosts = BTreeSet::new();
    let mut seen_ips = BTreeSet::new();
    let target_key = canonical_host_key(&target.host);
    let target_ip = target.dial_ip.map(canonical_ip);

    for raw in raw_hops {
        if contains_control_or_invisible(raw) || raw.trim().is_empty() {
            return Err(GuardrailError::invalid_argument(
                "via_hops",
                "via_hops entry must be a non-empty host:port without control characters",
            ));
        }
        let (protocol, host_port_part) = split_hop_scheme(raw.trim());
        let (hop_host, hop_port) = parse_target_host_port(host_port_part).map_err(|e| {
            GuardrailError::invalid_argument(
                "via_hops",
                &format!(
                    "invalid hop '{raw}': {}",
                    e.diagnostic.clone().unwrap_or_else(|| e.to_string())
                ),
            )
        })?;
        let hop_key = canonical_host_key(&hop_host);
        if !seen_hosts.insert(hop_key.clone()) {
            return Err(GuardrailError::invalid_argument(
                "via_hops",
                &format!("duplicate or cyclic hop '{hop_host}' in via_hops"),
            ));
        }
        if hop_key == target_key && hop_port == target.port {
            return Err(GuardrailError::invalid_argument(
                "via_hops",
                "via_hops cannot loop back to the final target endpoint",
            ));
        }
        // Fail-closed: production never permits loopback jump hops (`allow_loopback_hops == false`).
        let hop_target =
            validate_tunnel_target(rt, &hop_host, hop_port, via, allow_loopback_hops).await?;
        if let Some(hop_ip) = hop_target.dial_ip.map(canonical_ip) {
            if !seen_ips.insert(hop_ip) {
                return Err(GuardrailError::invalid_argument(
                    "via_hops",
                    &format!("duplicate or cyclic hop IP '{hop_ip}' in via_hops"),
                ));
            }
            if target_ip == Some(hop_ip) && hop_port == target.port {
                return Err(GuardrailError::invalid_argument(
                    "via_hops",
                    "via_hops cannot loop back to the final target IP endpoint",
                ));
            }
        }
        labels.push(format_validated_hop_label(
            protocol,
            &hop_target.host,
            hop_target.port,
        ));
        validated.push(ValidatedHop {
            target: hop_target,
            protocol,
        });
    }
    Ok((validated, labels))
}
