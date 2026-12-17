//! Security guards & provider info-banner metadata extraction for multi-format subscription import.
//!
//! Enforces:
//! - Hard payload, node, and rule caps (anti-OOM).
//! - Fail-closed rejection of control characters and malformed/non-global hosts
//!   reusing `crate::host::{contains_forbidden_host_char, extract_canonical_host, is_non_global_ipv6}`.
//! - Extraction of airport info pseudo-nodes (`Traffic Reset:`, `剩余流量`, `过期时间`, etc.) into
//!   structured `SubscriptionInfoMetadata` rather than routable proxy nodes.

use std::net::{IpAddr, Ipv4Addr};

use serde::Serialize;

use crate::config::legacy::MAX_IMPORT_PAYLOAD_BYTES;
use crate::config::{ConfigError, OutboundNode, strip_reserved_transport_options};
use crate::host::{
    contains_forbidden_host_char, extract_canonical_host, is_loopback_hostname, is_non_global_ipv6,
};

pub const MAX_SUBSCRIPTION_PAYLOAD_BYTES: usize = MAX_IMPORT_PAYLOAD_BYTES;
pub const MAX_SUBSCRIPTION_NODES: usize = 2048;
pub const MAX_SUBSCRIPTION_RULES: usize = 4096;
pub const MAX_INFO_BANNERS: usize = 32;

/// Structured metadata extracted from subscription provider info pseudo-nodes and SIP008 fields.
/// Strictly `Serialize`-only (RSI #06).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SubscriptionInfoMetadata {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub banners: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub traffic_hint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expire_hint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes_used: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes_remaining: Option<u64>,
}

impl SubscriptionInfoMetadata {
    pub fn is_empty(&self) -> bool {
        self.banners.is_empty()
            && self.traffic_hint.is_none()
            && self.expire_hint.is_none()
            && self.bytes_used.is_none()
            && self.bytes_remaining.is_none()
    }

    /// Record a validated (control-char-free) informational banner name into metadata.
    pub fn record_info_banner(&mut self, raw_name: &str) {
        let name = raw_name.trim();
        if name.is_empty() {
            return;
        }
        if self.banners.len() < MAX_INFO_BANNERS && !self.banners.iter().any(|b| b == name) {
            self.banners.push(name.to_string());
        }
        let lower = name.to_ascii_lowercase();
        if self.expire_hint.is_none()
            && (lower.contains("expire")
                || lower.contains("过期")
                || lower.contains("到期")
                || lower.contains("有效期"))
        {
            self.expire_hint = Some(name.to_string());
        }
        if self.traffic_hint.is_none()
            && (lower.contains("traffic")
                || lower.contains("reset")
                || lower.contains("remaining")
                || lower.contains("剩余流量")
                || lower.contains("流量")
                || lower.contains("重置")
                || lower.contains("gb")
                || lower.contains("tb")
                || lower.contains("mb"))
        {
            self.traffic_hint = Some(name.to_string());
        }
    }
}

/// Returns `true` if `raw` contains any ASCII or Unicode control scalar (including NUL, CR, LF, DEL, C1).
pub fn has_control_char(raw: &str) -> bool {
    raw.chars().any(|c| {
        let cp = c as u32;
        cp <= 0x1F || cp == 0x7F || c.is_control()
    })
}

/// Returns `true` ONLY for globally routable unicast IPs suitable as imported proxy servers.
/// Unconditionally rejects loopback, unspecified, RFC 1918 private, CGNAT, link-local,
/// Fake-IP (`198.18.0.0/15`), multicast, broadcast, reserved IPv4, and all `is_non_global_ipv6`
/// ranges (ULA, link-local, NAT64, IPv4-compat, IPv4-mapped non-global, SIIT, 6to4, Teredo, etc.).
pub fn is_globally_routable_node_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_globally_routable_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                is_globally_routable_v4(v4)
            } else {
                !is_non_global_ipv6(v6)
            }
        }
    }
}

const fn is_globally_routable_v4(v4: Ipv4Addr) -> bool {
    let oct = v4.octets();
    let is_this_net = oct[0] == 0;
    let is_cgnat = oct[0] == 100 && (oct[1] & 0xc0) == 64;
    let is_benchmark_fakeip = oct[0] == 198 && (oct[1] == 18 || oct[1] == 19);
    let is_reserved = oct[0] >= 240;
    !(is_this_net
        || v4.is_loopback()
        || v4.is_private()
        || is_cgnat
        || v4.is_link_local()
        || is_benchmark_fakeip
        || v4.is_multicast()
        || v4.is_broadcast()
        || is_reserved)
}

/// Returns `true` ONLY for literal native loopback IPs (`127.0.0.0/8` or `::1`),
/// excluding IPv4-mapped/NAT64/private/link-local/cloud-metadata/ULA addresses.
pub const fn is_strict_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => v6.is_loopback(),
    }
}

/// Validate and canonicalize an imported proxy node server host.
///
/// Rejects empty hosts, control/whitespace/invisible Unicode chars, URL/path smuggling,
/// non-canonical numeric IPv4 encodings (`0x7f000001`, decimal integers, octal), empty DNS labels,
/// and (when `reject_non_global == true`) loopback hostnames and non-global IPv4/IPv6 literals.
#[inline(never)]
pub fn validate_imported_node_host(
    raw_server: &str,
    reject_non_global: bool,
) -> Result<String, ConfigError> {
    validate_imported_node_host_with_loopback(raw_server, reject_non_global, false)
}

/// Validate and canonicalize an imported proxy node server host with optional test-only
/// strict native loopback exemption (`127.0.0.0/8` / `::1` only — never private, link-local,
/// cloud metadata, NAT64, ULA, IPv4-mapped, Fake-IP, or `localhost`).
#[inline(never)]
pub fn validate_imported_node_host_with_loopback(
    raw_server: &str,
    reject_non_global: bool,
    allow_strict_loopback: bool,
) -> Result<String, ConfigError> {
    if raw_server.is_empty() || contains_forbidden_host_char(raw_server) {
        return Err(ConfigError::ParseError(
            "node server contains forbidden control, whitespace, or invisible characters"
                .to_string(),
        ));
    }
    if raw_server.contains("://")
        || raw_server.contains('/')
        || raw_server.contains('?')
        || raw_server.contains('#')
        || raw_server.contains('@')
        || raw_server.contains('\\')
    {
        return Err(ConfigError::ParseError(
            "node server must be a bare hostname or IP literal without URL syntax".to_string(),
        ));
    }
    let canonical = extract_canonical_host(raw_server)
        .map_err(|e| ConfigError::ParseError(format!("invalid node server host: {e}")))?;
    let lower = canonical.to_ascii_lowercase();

    if let Ok(ip) = lower.parse::<IpAddr>() {
        if reject_non_global
            && !is_globally_routable_node_ip(ip)
            && !(allow_strict_loopback && is_strict_loopback_ip(ip))
        {
            return Err(ConfigError::ParseError(format!(
                "SSRF guard rejected non-global node IP '{canonical}'"
            )));
        }
        return Ok(canonical);
    }

    if !lower.contains(':') && is_obfuscated_numeric_ipv4(&lower) {
        return Err(ConfigError::ParseError(format!(
            "rejected non-canonical numeric IP host '{canonical}'"
        )));
    }
    if lower.contains("..") || lower.starts_with('.') {
        return Err(ConfigError::ParseError(format!(
            "invalid hostname with empty DNS label '{canonical}'"
        )));
    }
    if reject_non_global && is_loopback_hostname(&lower) {
        return Err(ConfigError::ParseError(format!(
            "SSRF guard rejected loopback hostname '{canonical}'"
        )));
    }
    Ok(canonical)
}

fn is_obfuscated_numeric_ipv4(host: &str) -> bool {
    if host.parse::<u128>().is_ok() || host.starts_with("0x") {
        return true;
    }
    host.split('.').all(|part| {
        !part.is_empty() && (part.starts_with("0x") || part.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// Fail-closed validation & option sanitization for a parsed proxy node.
#[inline(never)]
pub fn validate_and_sanitize_node(
    node: &mut OutboundNode,
    reject_non_global: bool,
) -> Result<(), ConfigError> {
    validate_and_sanitize_node_with_loopback(node, reject_non_global, false)
}

/// Fail-closed validation & option sanitization with optional test-only strict loopback exemption.
#[inline(never)]
pub fn validate_and_sanitize_node_with_loopback(
    node: &mut OutboundNode,
    reject_non_global: bool,
    allow_strict_loopback: bool,
) -> Result<(), ConfigError> {
    if node.name.trim().is_empty() || has_control_char(&node.name) {
        return Err(ConfigError::ParseError(
            "node name is empty or contains forbidden control characters".to_string(),
        ));
    }
    node.name = node.name.trim().to_string();
    if node.port == 0 {
        return Err(ConfigError::ParseError(format!(
            "node '{}' has invalid port 0",
            node.name
        )));
    }
    node.server = validate_imported_node_host_with_loopback(
        &node.server,
        reject_non_global,
        allow_strict_loopback,
    )?;
    for (k, v) in &node.transport_options {
        if has_control_char(k) || has_control_char(v) {
            return Err(ConfigError::ParseError(format!(
                "node '{}' transport option contains forbidden control characters",
                node.name
            )));
        }
    }
    if let Some(ref cred) = node.credential_ref
        && has_control_char(cred)
    {
        return Err(ConfigError::ParseError(format!(
            "node '{}' credential contains forbidden control characters",
            node.name
        )));
    }
    strip_reserved_transport_options(&mut node.transport_options);
    Ok(())
}
