use std::collections::BTreeMap;

use serde_json::Value;

use crate::config::clash::parse_clash_yaml_report;
use crate::config::legacy::{
    ImportReport, MAX_IMPORT_PAYLOAD_BYTES, detect_legacy_warnings, is_legacy_vpn_descriptor,
    parse_legacy_vpn_descriptor,
};
use crate::config::surge::{is_surge_or_shadowrocket_conf, parse_surge_conf};
use crate::config::uri::{decode_base64_flexible, parse_share_uri};
use crate::config::wg_quick::{is_wg_quick_conf, parse_wg_quick_report};
use crate::config::{ConfigError, OutboundNode, OutboundProtocol};
use crate::subscription::singbox::parse_singbox_json_value;
use crate::subscription::sip008::{is_sip008_json_root, parse_sip008_json_value};

/// Lossless importer returning a full `ImportReport` (nodes, rules, proxy groups, wg-quick metadata,
/// and explicit `LegacyWeakCryptoWarning` warnings).
/// Supports:
/// - Single or multi-line share URIs (`vless://`, `hysteria2://`, `ss://`, `trojan://`, `socks5://`, `http://`, `snell://`, `l2tp://`, `pptp://`, `softether://`)
/// - Base64-encoded subscription bundles (URIs or structured JSON/YAML/INI)
/// - Sing-box JSON (`{"outbounds": [...], "route": {"rules": [...]}}`)
/// - SIP008 JSON (`{"version": 1, "servers": [...]}`)
/// - Clash YAML (`proxies:` list in block or inline flow syntax)
/// - Shadowrocket / Surge `.conf` (`[General]`, `[Proxy]`, `[Proxy Group]`, `[Rule]`)
/// - WireGuard `wg-quick .conf` (`[Interface]`, `[Peer]`)
/// - Legacy VPN descriptors (`[L2TP/IPsec]`, `[PPTP]`, `[SoftEther]`) with explicit weak-crypto warnings
pub fn import_with_report(raw: &str) -> Result<ImportReport, ConfigError> {
    if raw.len() > MAX_IMPORT_PAYLOAD_BYTES {
        return Err(ConfigError::ParseError(
            "import payload exceeds 1 MiB limit".to_string(),
        ));
    }
    let trimmed = raw.strip_prefix('\u{FEFF}').unwrap_or(raw).trim();
    if trimmed.is_empty() {
        return Err(ConfigError::ParseError("empty import payload".to_string()));
    }

    if let Some(report) = try_import_plain(trimmed)? {
        return Ok(report);
    }

    // Try base64-encoded subscription payload (bounded to 1 MiB decoded)
    if let Some(decoded) = decode_base64_flexible(trimmed) {
        if decoded.len() > MAX_IMPORT_PAYLOAD_BYTES {
            return Err(ConfigError::ParseError(
                "decoded base64 payload exceeds 1 MiB limit".to_string(),
            ));
        }
        let dec_trimmed = decoded.strip_prefix('\u{FEFF}').unwrap_or(&decoded).trim();
        if dec_trimmed.contains("://")
            && !is_wg_quick_conf(dec_trimmed)
            && !is_surge_or_shadowrocket_conf(dec_trimmed)
            && !dec_trimmed.starts_with('{')
            && !dec_trimmed.starts_with('[')
            && !dec_trimmed.contains("proxies:")
        {
            let nodes = parse_uri_lines(dec_trimmed)?;
            let legacy_warnings = detect_legacy_warnings(&nodes);
            return Ok(ImportReport {
                format: "base64_subscription".to_string(),
                nodes,
                legacy_warnings,
                ..Default::default()
            });
        }
        if let Some(report) = try_import_plain(dec_trimmed)? {
            return Ok(report);
        }
    }

    Err(ConfigError::ParseError(
        "unrecognized import format (expected share URI, Clash YAML, Sing-box JSON, SIP008 JSON, Surge/Shadowrocket .conf, wg-quick .conf, or legacy VPN descriptor)".to_string(),
    ))
}

fn try_import_plain(trimmed: &str) -> Result<Option<ImportReport>, ConfigError> {
    if is_wg_quick_conf(trimmed) {
        return parse_wg_quick_report(trimmed).map(Some);
    }

    if is_surge_or_shadowrocket_conf(trimmed) {
        return parse_surge_conf(trimmed).map(Some);
    }

    if is_legacy_vpn_descriptor(trimmed) {
        return parse_legacy_vpn_descriptor(trimmed).map(Some);
    }

    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        let root: Value = crate::parse_strict_json_str(trimmed)?;
        if is_sip008_json_root(&root) {
            let (report, _, _) = parse_sip008_json_value(&root)?;
            return Ok(Some(report));
        }
        return parse_singbox_json_value(&root).map(Some);
    }

    if trimmed.contains("proxies:") || trimmed.contains("proxy-providers:") {
        return parse_clash_yaml_report(trimmed).map(Some);
    }

    if trimmed.contains("://") {
        let nodes = parse_uri_lines(trimmed)?;
        let legacy_warnings = detect_legacy_warnings(&nodes);
        return Ok(Some(ImportReport {
            format: "share_uri".to_string(),
            nodes,
            legacy_warnings,
            ..Default::default()
        }));
    }

    Ok(None)
}

/// Lossless importer returning all parsed `OutboundNode`s across every supported ecosystem format.
pub fn import_nodes(raw: &str) -> Result<Vec<OutboundNode>, ConfigError> {
    Ok(import_with_report(raw)?.nodes)
}

fn parse_uri_lines(text: &str) -> Result<Vec<OutboundNode>, ConfigError> {
    let mut nodes = Vec::new();
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        nodes.push(parse_share_uri(l)?);
    }
    if nodes.is_empty() {
        return Err(ConfigError::ParseError("no share URIs found".to_string()));
    }
    Ok(nodes)
}

#[inline(never)]
pub(crate) fn set_opt(m: &mut BTreeMap<String, String>, k: &str, v: &str) {
    m.insert(k.to_string(), v.to_string());
}

pub(crate) fn map_protocol_name(kind: &str) -> Option<OutboundProtocol> {
    match kind.trim().to_ascii_lowercase().as_str() {
        "direct" => Some(OutboundProtocol::Direct),
        "reject" | "block" => Some(OutboundProtocol::Reject),
        "socks" | "socks5" => Some(OutboundProtocol::Socks5),
        "http" | "https" | "http_connect" => Some(OutboundProtocol::HttpConnect),
        "vless" => Some(OutboundProtocol::Vless),
        "hysteria2" | "hy2" => Some(OutboundProtocol::Hysteria2),
        "tuic" => Some(OutboundProtocol::Tuic),
        "ss" | "shadowsocks" => Some(OutboundProtocol::Shadowsocks),
        "shadowsocks2022" | "ss2022" => Some(OutboundProtocol::Shadowsocks2022),
        "trojan" => Some(OutboundProtocol::Trojan),
        "wireguard" | "wg" => Some(OutboundProtocol::WireGuard),
        "vmess" => Some(OutboundProtocol::Vmess),
        "anytls" | "any_tls" | "any-tls" => Some(OutboundProtocol::AnyTls),
        "masque" => Some(OutboundProtocol::Masque),
        "chain" => Some(OutboundProtocol::Chain),
        "snell" => Some(OutboundProtocol::Snell),
        "l2tp" | "l2tp_ipsec" | "l2tp-ipsec" => Some(OutboundProtocol::L2tpIpsec),
        "pptp" => Some(OutboundProtocol::Pptp),
        "softether" => Some(OutboundProtocol::SoftEther),
        _ => None,
    }
}
