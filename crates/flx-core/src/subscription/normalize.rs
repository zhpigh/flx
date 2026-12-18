//! Safe protocol parameter normalization for all mainstream Clash / Sing-box / Surge / URI protocols.
//!
//! Normalizes `alpn`, `sni`, `fingerprint` (`fp`), `flow`, `dialer_proxy` chain metadata,
//! bounded timeouts, and validated port ranges across Trojan, VLESS (Reality/XHTTP/WS/gRPC),
//! VMess, SS2022, Hysteria2, TUIC, AnyTLS, and WireGuard without breaking existing keys.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::config::{OutboundNode, OutboundProtocol, strip_reserved_transport_options};
use crate::subscription::normalize_proto::{
    normalize_anytls, normalize_hysteria2, normalize_shadowsocks, normalize_transport_layer,
    normalize_tuic, normalize_vless, normalize_vmess, normalize_wireguard,
};

pub const MIN_CONNECT_TIMEOUT_MS: u64 = 100;
pub const MAX_CONNECT_TIMEOUT_MS: u64 = 60_000;
pub const MIN_IDLE_TIMEOUT_SECS: u64 = 5;
pub const MAX_IDLE_TIMEOUT_SECS: u64 = 3_600;
pub const MAX_PORT_RANGE_SEGMENTS: usize = 16;
pub const MIN_WG_MTU: u16 = 1280;
pub const MAX_WG_MTU: u16 = 1500;
pub const MAX_WS_EARLY_DATA_LEN: usize = 65_535;
pub const MAX_ANYTLS_MIN_IDLE: u64 = 64;
pub const MAX_HY2_MBPS: u64 = 100_000;

/// Validated inclusive TCP/UDP port range (`1 <= start <= end <= 65535`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PortRange {
    pub start: u16,
    pub end: u16,
}

impl PortRange {
    pub const fn new(start: u16, end: u16) -> Option<Self> {
        if start == 0 || end == 0 || start > end {
            None
        } else {
            Some(Self { start, end })
        }
    }

    pub fn format_compact(self) -> String {
        if self.start == self.end {
            self.start.to_string()
        } else {
            format!("{}-{}", self.start, self.end)
        }
    }
}

/// Parse a comma/semicolon-separated port range spec (e.g. `"20000-30000,443,50000-50100"`).
/// Invalid segments (`0`, `>65535`, reversed `500-100`, non-numeric) are safely dropped.
pub fn parse_port_ranges(raw: &str) -> Vec<PortRange> {
    let mut out = Vec::new();
    for seg in raw.split([',', ';', ' ']) {
        if out.len() >= MAX_PORT_RANGE_SEGMENTS {
            break;
        }
        let t = seg.trim();
        if t.is_empty() {
            continue;
        }
        let parsed = if let Some((a, b)) = t.split_once('-').or_else(|| t.split_once(':')) {
            match (a.trim().parse::<u16>(), b.trim().parse::<u16>()) {
                (Ok(s), Ok(e)) => PortRange::new(s, e),
                _ => None,
            }
        } else {
            t.parse::<u16>().ok().and_then(|p| PortRange::new(p, p))
        };
        if let Some(pr) = parsed
            && !out.contains(&pr)
        {
            out.push(pr);
        }
    }
    out
}

/// Normalize ALPN list (`" h2 , http/1.1 , h2 "` -> `"h2,http/1.1"`).
pub fn normalize_alpn_str(raw: &str) -> Option<String> {
    let mut seen: Vec<String> = Vec::new();
    for token in raw.split([',', ';']) {
        let t = token.trim();
        if t.is_empty() || t.len() > 64 {
            continue;
        }
        if !seen.iter().any(|s| s == t) {
            seen.push(t.to_string());
        }
        if seen.len() >= 8 {
            break;
        }
    }
    (!seen.is_empty()).then(|| seen.join(","))
}

/// Parse a duration string (`"5s"`, `"1500ms"`, `"2m"`, or bare integer seconds) into bounded milliseconds.
pub fn parse_bounded_timeout_ms(raw: &str, min_ms: u64, max_ms: u64) -> Option<u64> {
    let t = raw.trim().to_ascii_lowercase();
    if t.is_empty() {
        return None;
    }
    let ms = if let Some(v) = t.strip_suffix("ms") {
        v.trim().parse::<u64>().ok()?
    } else if let Some(v) = t.strip_suffix('s') {
        v.trim().parse::<u64>().ok()?.saturating_mul(1_000)
    } else if let Some(v) = t.strip_suffix('m') {
        v.trim().parse::<u64>().ok()?.saturating_mul(60_000)
    } else {
        t.parse::<u64>().ok()?.saturating_mul(1_000)
    };
    if ms == 0 {
        return None;
    }
    Some(ms.clamp(min_ms, max_ms))
}

fn is_known_utls_fingerprint(val: &str) -> bool {
    matches!(
        val.trim().to_ascii_lowercase().as_str(),
        "chrome"
            | "firefox"
            | "safari"
            | "ios"
            | "android"
            | "edge"
            | "360"
            | "qq"
            | "random"
            | "randomized"
    )
}

pub(super) fn first_non_empty(opts: &BTreeMap<String, String>, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|k| opts.get(*k))
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
        .map(String::from)
}

/// Normalize all mainstream protocol parameters on an `OutboundNode` in place while preserving
/// backward compatibility with existing keys and stripping reserved dialer-override keys.
pub fn normalize_protocol_node(node: &mut OutboundNode) {
    strip_reserved_transport_options(&mut node.transport_options);
    normalize_common_tls_and_chain(&mut node.transport_options);
    normalize_timeouts_and_ports(&mut node.transport_options);
    normalize_transport_layer(&mut node.transport_options);

    match node.protocol {
        OutboundProtocol::Trojan => {
            if !node.transport_options.contains_key("tls") {
                node.transport_options
                    .insert("tls".to_string(), "true".to_string());
            }
        }
        OutboundProtocol::Vless => normalize_vless(&mut node.transport_options),
        OutboundProtocol::Vmess => normalize_vmess(&mut node.transport_options),
        OutboundProtocol::Shadowsocks | OutboundProtocol::Shadowsocks2022 => {
            normalize_shadowsocks(node);
        }
        OutboundProtocol::Hysteria2 => normalize_hysteria2(&mut node.transport_options),
        OutboundProtocol::Tuic => normalize_tuic(&mut node.transport_options),
        OutboundProtocol::AnyTls => normalize_anytls(&mut node.transport_options),
        OutboundProtocol::WireGuard => normalize_wireguard(&mut node.transport_options),
        _ => {}
    }
}

fn normalize_common_tls_and_chain(opts: &mut BTreeMap<String, String>) {
    if let Some(sni) = first_non_empty(opts, &["sni", "servername", "server_name", "peer"]) {
        opts.insert("sni".to_string(), sni);
    }
    if let Some(raw) = opts.get("alpn").cloned() {
        match normalize_alpn_str(&raw) {
            Some(clean) => {
                opts.insert("alpn".to_string(), clean);
            }
            None => {
                opts.remove("alpn");
            }
        }
    }
    let utls_fp = first_non_empty(opts, &["fp", "client-fingerprint", "client_fingerprint"])
        .or_else(|| {
            opts.get("fingerprint")
                .filter(|v| is_known_utls_fingerprint(v))
                .map(|v| v.trim().to_string())
        });
    if let Some(fp) = utls_fp {
        opts.insert("fp".to_string(), fp.to_ascii_lowercase());
    }
    if let Some(pin) = first_non_empty(
        opts,
        &[
            "cert_sha256_pin",
            "pin_sha256",
            "pin-sha256",
            "pinSHA256",
            "tls_fingerprint",
        ],
    ) {
        opts.insert("cert_sha256_pin".to_string(), pin);
    }
    if let Some(dp) = first_non_empty(
        opts,
        &[
            "dialer_proxy",
            "dialer-proxy",
            "detour",
            "underlying-proxy",
            "underlying_proxy",
        ],
    ) {
        opts.insert("dialer_proxy".to_string(), dp);
    }
    if let Some(skip) = first_non_empty(
        opts,
        &[
            "skip_cert_verify",
            "skip-cert-verify",
            "allow_insecure",
            "allow-insecure",
            "insecure",
        ],
    ) && matches!(
        skip.to_ascii_lowercase().as_str(),
        "true" | "1" | "yes" | "on"
    ) {
        opts.insert("skip_cert_verify".to_string(), "true".to_string());
    }
}

fn normalize_timeouts_and_ports(opts: &mut BTreeMap<String, String>) {
    if let Some(raw_ms) = opts.get("connect_timeout_ms").cloned() {
        if let Ok(v) = raw_ms.trim().parse::<u64>()
            && v > 0
        {
            let clamped = v.clamp(MIN_CONNECT_TIMEOUT_MS, MAX_CONNECT_TIMEOUT_MS);
            opts.insert("connect_timeout_ms".to_string(), clamped.to_string());
        } else {
            opts.remove("connect_timeout_ms");
        }
    } else if let Some(raw) =
        first_non_empty(opts, &["connect_timeout", "connect-timeout", "timeout"])
        && let Some(ms) =
            parse_bounded_timeout_ms(&raw, MIN_CONNECT_TIMEOUT_MS, MAX_CONNECT_TIMEOUT_MS)
    {
        opts.insert("connect_timeout_ms".to_string(), ms.to_string());
    }

    if let Some(raw) = first_non_empty(opts, &["idle_timeout", "idle-timeout"])
        && let Some(ms) = parse_bounded_timeout_ms(
            &raw,
            MIN_IDLE_TIMEOUT_SECS * 1_000,
            MAX_IDLE_TIMEOUT_SECS * 1_000,
        )
    {
        opts.insert("idle_timeout_secs".to_string(), (ms / 1_000).to_string());
    }

    if let Some(raw_ports) = first_non_empty(opts, &["port_ranges", "ports", "mport"]) {
        let ranges = parse_port_ranges(&raw_ports);
        if ranges.is_empty() {
            opts.remove("port_ranges");
            opts.remove("ports");
            opts.remove("mport");
        } else {
            let formatted = ranges
                .into_iter()
                .map(PortRange::format_compact)
                .collect::<Vec<_>>()
                .join(",");
            opts.insert("port_ranges".to_string(), formatted.clone());
            opts.insert("ports".to_string(), formatted);
        }
    }
}
