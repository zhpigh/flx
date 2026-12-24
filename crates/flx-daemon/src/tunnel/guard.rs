//! Strict target parsing and SSRF / circle isolation guard for transparent TCP tunnels.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use flx_core::GuardrailError;
use flx_core::host::{
    contains_forbidden_host_char, extract_canonical_host, is_loopback_hostname, is_non_global_ipv6,
    parse_strict_port,
};
use flx_mesh::validate_circle_slug;

use crate::http_fetch::is_allowed_subscription_ip;
use crate::runtime::DaemonRuntime;
use crate::tunnel::TunnelVia;

const MAX_HOST_LEN: usize = 253;

/// Validated tunnel destination ready for upstream dialing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedTunnelTarget {
    pub host: String,
    pub port: u16,
    /// Pre-validated literal or paired-circle IP when known at `tunnel.open` time.
    pub dial_ip: Option<IpAddr>,
    /// Matched circle peer ID when targeting a paired peer under `via_circle`.
    pub circle_peer_id: Option<String>,
}

/// Returns `true` if `raw` contains any control or invisible/bidi character (excluding ASCII `' '`).
pub(crate) fn contains_control_or_invisible(raw: &str) -> bool {
    raw.chars().any(|c| {
        if c == ' ' {
            return false;
        }
        let cp = c as u32;
        cp <= 0x1F
            || cp == 0x7F
            || c.is_control()
            || c.is_whitespace()
            || matches!(
                c,
                '\u{0085}'
                    | '\u{2028}'
                    | '\u{2029}'
                    | '\u{FEFF}'
                    | '\u{200B}'..='\u{200F}'
                    | '\u{202A}'..='\u{202E}'
                    | '\u{2060}'..='\u{206F}'
            )
    })
}

/// Parse a `host:port` or `[ipv6]:port` string strictly (port in `1..=65535`, zero control chars).
pub fn parse_target_host_port(raw: &str) -> Result<(String, u16), GuardrailError> {
    let bad = |msg: &str| GuardrailError::invalid_argument("target", msg);
    if contains_control_or_invisible(raw) {
        return Err(bad(
            "target contains forbidden control or invisible characters",
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(bad("target cannot be empty"));
    }
    if trimmed.contains("://")
        || trimmed.contains('/')
        || trimmed.contains('?')
        || trimmed.contains('#')
        || trimmed.contains('@')
        || trimmed.contains('\\')
        || trimmed.contains('%')
        || contains_forbidden_host_char(trimmed)
    {
        return Err(bad("target must be a plain host:port or [ipv6]:port"));
    }

    let port = if let Some(rest) = trimmed.strip_prefix('[') {
        let (_v6, after) = rest
            .split_once(']')
            .ok_or_else(|| bad("unclosed IPv6 bracket"))?;
        let port_s = after
            .strip_prefix(':')
            .ok_or_else(|| bad("target must include :port"))?;
        parse_strict_port(port_s).ok_or_else(|| bad("target port must be 1..=65535"))?
    } else {
        let (h, port_s) = trimmed
            .rsplit_once(':')
            .ok_or_else(|| bad("target must be host:port"))?;
        if h.contains(':') {
            return Err(bad("IPv6 target must use [ipv6]:port format"));
        }
        parse_strict_port(port_s).ok_or_else(|| bad("target port must be 1..=65535"))?
    };

    let canonical = extract_canonical_host(trimmed)?;
    validate_canonical_host_syntax(&canonical)?;
    Ok((canonical, port))
}

/// Validate separate `target_host` and `target_port` fields strictly.
pub fn validate_separate_host_port(
    raw_host: &str,
    port: u16,
) -> Result<(String, u16), GuardrailError> {
    let bad_h = |msg: &str| GuardrailError::invalid_argument("target_host", msg);
    if port == 0 {
        return Err(GuardrailError::invalid_argument(
            "target_port",
            "target_port must be 1..=65535",
        ));
    }
    if contains_control_or_invisible(raw_host) {
        return Err(bad_h(
            "target_host contains forbidden control or invisible characters",
        ));
    }
    let trimmed = raw_host.trim();
    if trimmed.is_empty() {
        return Err(bad_h("target_host cannot be empty"));
    }
    if trimmed.contains("://")
        || trimmed.contains('/')
        || trimmed.contains('?')
        || trimmed.contains('#')
        || trimmed.contains('@')
        || trimmed.contains('\\')
        || trimmed.contains('%')
        || contains_forbidden_host_char(trimmed)
    {
        return Err(bad_h("target_host must be a plain hostname or IP literal"));
    }

    let input_for_extract = if let Some(inner) = trimmed.strip_prefix('[') {
        let Some(v6) = inner.strip_suffix(']') else {
            return Err(bad_h("target_host bracketed IPv6 must not include a port"));
        };
        if v6.parse::<Ipv6Addr>().is_err() {
            return Err(bad_h("invalid bracketed IPv6 literal"));
        }
        trimmed.to_string()
    } else if trimmed.parse::<IpAddr>().is_ok() {
        trimmed.to_string()
    } else if trimmed.contains(':') {
        return Err(bad_h("target_host must not include :port"));
    } else {
        trimmed.to_string()
    };

    let canonical = extract_canonical_host(&input_for_extract)?;
    validate_canonical_host_syntax(&canonical)?;
    Ok((canonical, port))
}

fn is_numeric_or_hex_ipv4_label(label: &str) -> bool {
    if label.is_empty() || label.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    if let Some(hex) = label
        .strip_prefix("0x")
        .or_else(|| label.strip_prefix("0X"))
    {
        return hex.bytes().all(|b| b.is_ascii_hexdigit());
    }
    false
}

fn validate_canonical_host_syntax(host: &str) -> Result<(), GuardrailError> {
    if host.is_empty() || host.len() > MAX_HOST_LEN || host.contains("..") {
        return Err(GuardrailError::invalid_argument(
            "target_host",
            "malformed target host length or empty label",
        ));
    }
    if host.parse::<IpAddr>().is_ok() {
        return Ok(());
    }
    if host.starts_with('-')
        || host.ends_with('-')
        || host.starts_with('.')
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
    {
        return Err(GuardrailError::invalid_argument(
            "target_host",
            "target host contains invalid hostname characters",
        ));
    }
    let last_label = host.trim_end_matches('.').rsplit('.').next().unwrap_or("");
    if is_numeric_or_hex_ipv4_label(last_label) {
        return Err(GuardrailError::invalid_argument(
            "target_host",
            "non-canonical numeric or hexadecimal IPv4 literal is forbidden",
        ));
    }
    Ok(())
}

/// Returns `true` for RFC 6598 CGNAT (`100.64.0.0/10`) used by `flx` sovereign circle peers.
pub(crate) const fn is_cgnat_v4(v4: Ipv4Addr) -> bool {
    let oct = v4.octets();
    oct[0] == 100 && (oct[1] & 0xc0) == 64
}

/// Shared SSRF IP check reusing `is_allowed_subscription_ip` and `is_non_global_ipv6`.
pub(crate) fn is_allowed_tunnel_ip(ip: IpAddr, allow_loopback: bool) -> bool {
    match ip {
        IpAddr::V6(v6) => {
            if v6.is_loopback() {
                return allow_loopback;
            }
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_allowed_subscription_ip(IpAddr::V4(v4), allow_loopback);
            }
            !is_non_global_ipv6(v6) && is_allowed_subscription_ip(ip, allow_loopback)
        }
        IpAddr::V4(_) => is_allowed_subscription_ip(ip, allow_loopback),
    }
}

/// Validate target host/port against SSRF policy and optional `via_circle` paired-peer membership.
pub(crate) async fn validate_tunnel_target(
    rt: &DaemonRuntime,
    host: &str,
    port: u16,
    via: &TunnelVia,
    allow_loopback: bool,
) -> Result<ValidatedTunnelTarget, GuardrailError> {
    if port == 0 {
        return Err(GuardrailError::invalid_argument(
            "target_port",
            "target_port must be 1..=65535",
        ));
    }

    if let TunnelVia::Circle(circle_id) = via {
        validate_circle_slug(circle_id)
            .map_err(|msg| GuardrailError::invalid_argument("via_circle", msg))?;
        let circle = rt
            .wave31
            .circles
            .read()
            .await
            .get_circle(circle_id)
            .ok_or_else(|| GuardrailError::not_found(circle_id))?;
        if !circle.enabled {
            return Err(GuardrailError::invalid_argument(
                "via_circle",
                &format!("circle '{circle_id}' is disabled"),
            ));
        }

        if let Ok(IpAddr::V4(v4)) = host.parse::<IpAddr>()
            && is_cgnat_v4(v4)
        {
            if let Some(peer) = circle.peers.iter().find(|p| p.virtual_ip == v4 && p.online) {
                return Ok(ValidatedTunnelTarget {
                    host: host.to_string(),
                    port,
                    dial_ip: Some(IpAddr::V4(v4)),
                    circle_peer_id: Some(peer.peer_id.clone()),
                });
            }
            return Err(GuardrailError::sub_ssrf_blocked(
                host,
                "100.64.x.y target is not an online paired peer in the requested circle",
            ));
        }

        let suffix = format!(".{}", circle.dns_suffix);
        if host.to_ascii_lowercase().ends_with(&suffix) {
            if let Some(peer) = circle
                .peers
                .iter()
                .find(|p| p.fqdn.eq_ignore_ascii_case(host) && p.online)
            {
                return Ok(ValidatedTunnelTarget {
                    host: host.to_string(),
                    port,
                    dial_ip: Some(IpAddr::V4(peer.virtual_ip)),
                    circle_peer_id: Some(peer.peer_id.clone()),
                });
            }
            return Err(GuardrailError::sub_ssrf_blocked(
                host,
                "circle peer FQDN not found or offline in requested circle (hard-isolated)",
            ));
        }
    }

    let lower = host.trim_end_matches('.').to_ascii_lowercase();
    if lower == "local" || lower.ends_with(".local") {
        return Err(GuardrailError::sub_ssrf_blocked(
            host,
            "SSRF guard blocked .local hostname",
        ));
    }
    if lower == "flx" || lower.ends_with(".flx") {
        return Err(GuardrailError::sub_ssrf_blocked(
            host,
            "unmatched or cross-circle .flx hostname is hard-isolated",
        ));
    }

    if let Ok(ip) = host.parse::<IpAddr>() {
        if !is_allowed_tunnel_ip(ip, allow_loopback) {
            return Err(GuardrailError::sub_ssrf_blocked(
                host,
                "SSRF guard blocked non-global tunnel target IP",
            ));
        }
        return Ok(ValidatedTunnelTarget {
            host: host.to_string(),
            port,
            dial_ip: Some(ip),
            circle_peer_id: None,
        });
    }

    if is_loopback_hostname(host) {
        if !allow_loopback {
            return Err(GuardrailError::sub_ssrf_blocked(
                host,
                "SSRF guard blocked loopback tunnel hostname",
            ));
        }
        return Ok(ValidatedTunnelTarget {
            host: host.to_string(),
            port,
            dial_ip: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)),
            circle_peer_id: None,
        });
    }

    Ok(ValidatedTunnelTarget {
        host: host.to_string(),
        port,
        dial_ip: None,
        circle_peer_id: None,
    })
}
