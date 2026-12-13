use std::collections::BTreeMap;

use serde_json::Value;

use crate::config::legacy::{
    ImportReport, MAX_IMPORT_PAYLOAD_BYTES, detect_legacy_warnings, is_legacy_vpn_descriptor,
    parse_legacy_vpn_descriptor,
};
use crate::config::surge::{is_surge_or_shadowrocket_conf, parse_surge_conf};
use crate::config::uri::{decode_base64_flexible, parse_share_uri};
use crate::config::wg_quick::{is_wg_quick_conf, parse_wg_quick_report};
use crate::config::{ConfigError, OutboundNode, OutboundProtocol};

/// Lossless importer returning a full `ImportReport` (nodes, rules, proxy groups, wg-quick metadata,
/// and explicit `LegacyWeakCryptoWarning` warnings).
/// Supports:
/// - Single or multi-line share URIs (`vless://`, `hysteria2://`, `ss://`, `trojan://`, `socks5://`, `http://`, `snell://`, `l2tp://`, `pptp://`, `softether://`)
/// - Base64-encoded subscription bundles
/// - Sing-box JSON (`{"outbounds": [...]}`)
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
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ConfigError::ParseError("empty import payload".to_string()));
    }

    if is_wg_quick_conf(trimmed) {
        return parse_wg_quick_report(trimmed);
    }

    if is_surge_or_shadowrocket_conf(trimmed) {
        return parse_surge_conf(trimmed);
    }

    if is_legacy_vpn_descriptor(trimmed) {
        return parse_legacy_vpn_descriptor(trimmed);
    }

    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        let nodes = parse_singbox_json(trimmed)?;
        let legacy_warnings = detect_legacy_warnings(&nodes);
        return Ok(ImportReport {
            format: "singbox_json".to_string(),
            nodes,
            legacy_warnings,
            ..Default::default()
        });
    }

    if trimmed.contains("proxies:") {
        let nodes = parse_clash_yaml(trimmed)?;
        let legacy_warnings = detect_legacy_warnings(&nodes);
        return Ok(ImportReport {
            format: "clash_yaml".to_string(),
            nodes,
            legacy_warnings,
            ..Default::default()
        });
    }

    // Try direct share URIs line-by-line
    if trimmed.contains("://") {
        let nodes = parse_uri_lines(trimmed)?;
        let legacy_warnings = detect_legacy_warnings(&nodes);
        return Ok(ImportReport {
            format: "share_uri".to_string(),
            nodes,
            legacy_warnings,
            ..Default::default()
        });
    }

    // Try base64-encoded subscription payload
    if let Some(decoded) = decode_base64_flexible(trimmed)
        && decoded.contains("://")
    {
        let nodes = parse_uri_lines(&decoded)?;
        let legacy_warnings = detect_legacy_warnings(&nodes);
        return Ok(ImportReport {
            format: "base64_subscription".to_string(),
            nodes,
            legacy_warnings,
            ..Default::default()
        });
    }

    Err(ConfigError::ParseError(
        "unrecognized import format (expected share URI, Clash YAML, Sing-box JSON, Surge/Shadowrocket .conf, wg-quick .conf, or legacy VPN descriptor)".to_string(),
    ))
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

fn parse_singbox_json(text: &str) -> Result<Vec<OutboundNode>, ConfigError> {
    let root: Value = serde_json::from_str(text)?;
    let arr = if let Some(outbounds) = root.get("outbounds").and_then(Value::as_array) {
        outbounds
    } else if let Some(arr) = root.as_array() {
        arr
    } else {
        return Err(ConfigError::ParseError(
            "sing-box JSON missing 'outbounds' array".to_string(),
        ));
    };

    let mut nodes = Vec::new();
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let kind = obj.get("type").and_then(Value::as_str).unwrap_or("");
        let Some(protocol) = map_protocol_name(kind) else {
            continue;
        };
        if matches!(
            protocol,
            OutboundProtocol::Direct | OutboundProtocol::Reject
        ) {
            continue;
        }
        let name = obj
            .get("tag")
            .or_else(|| obj.get("name"))
            .and_then(Value::as_str)
            .unwrap_or("imported-node")
            .to_string();
        let server = obj
            .get("server")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let port = obj
            .get("server_port")
            .or_else(|| obj.get("port"))
            .and_then(Value::as_u64)
            .and_then(|p| u16::try_from(p).ok())
            .ok_or_else(|| {
                ConfigError::ParseError(format!("missing valid server_port for '{name}'"))
            })?;

        let mut transport_options = BTreeMap::new();
        if let Some(sni) = obj
            .get("tls")
            .and_then(|t| t.get("server_name"))
            .and_then(Value::as_str)
        {
            transport_options.insert("sni".to_string(), sni.to_string());
        }
        if let Some(method) = obj.get("method").and_then(Value::as_str) {
            transport_options.insert("cipher".to_string(), method.to_string());
        }
        let protocol = if protocol == OutboundProtocol::Shadowsocks
            && transport_options
                .get("cipher")
                .is_some_and(|c| c.starts_with("2022-"))
        {
            OutboundProtocol::Shadowsocks2022
        } else {
            protocol
        };

        nodes.push(OutboundNode {
            name,
            protocol,
            server,
            port,
            credential_ref: Some("singbox_credential".to_string()),
            transport_options,
        });
    }

    if nodes.is_empty() {
        return Err(ConfigError::ParseError(
            "no importable outbound nodes found in sing-box JSON".to_string(),
        ));
    }
    Ok(nodes)
}

fn parse_clash_yaml(text: &str) -> Result<Vec<OutboundNode>, ConfigError> {
    let mut in_proxies = false;
    let mut current: Option<BTreeMap<String, String>> = None;
    let mut raw_maps: Vec<BTreeMap<String, String>> = Vec::new();

    for line in text.lines() {
        let stripped = line.split('#').next().unwrap_or("").trim_end();
        let trimmed = stripped.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !stripped.starts_with(' ') && !stripped.starts_with('\t') && !stripped.starts_with('-') {
            if trimmed == "proxies:" {
                in_proxies = true;
                continue;
            } else if in_proxies {
                break;
            }
        }
        if !in_proxies {
            continue;
        }

        if let Some(after_dash) = trimmed.strip_prefix('-') {
            if let Some(map) = current.take() {
                raw_maps.push(map);
            }
            let body = after_dash.trim();
            if body.starts_with('{') && body.ends_with('}') {
                raw_maps.push(parse_inline_yaml_map(&body[1..body.len() - 1]));
            } else {
                let mut map = BTreeMap::new();
                if let Some((k, v)) = parse_yaml_kv(body) {
                    map.insert(k, v);
                }
                current = Some(map);
            }
        } else if let Some(ref mut map) = current
            && let Some((k, v)) = parse_yaml_kv(trimmed)
        {
            map.insert(k, v);
        }
    }
    if let Some(map) = current.take() {
        raw_maps.push(map);
    }

    let mut nodes = Vec::new();
    for mut map in raw_maps {
        let kind = map.remove("type").unwrap_or_default();
        let Some(mut protocol) = map_protocol_name(&kind) else {
            continue;
        };
        let name = map
            .remove("name")
            .unwrap_or_else(|| "clash-node".to_string());
        let server = map.remove("server").unwrap_or_default();
        let port = map
            .remove("port")
            .and_then(|p| p.parse::<u16>().ok())
            .ok_or_else(|| {
                ConfigError::ParseError(format!("missing valid port in Clash proxy '{name}'"))
            })?;
        // Strip plaintext secrets from options map
        map.remove("password");
        map.remove("uuid");
        if protocol == OutboundProtocol::Shadowsocks
            && map.get("cipher").is_some_and(|c| c.starts_with("2022-"))
        {
            protocol = OutboundProtocol::Shadowsocks2022;
        }
        nodes.push(OutboundNode {
            name,
            protocol,
            server,
            port,
            credential_ref: Some("clash_credential".to_string()),
            transport_options: map,
        });
    }

    if nodes.is_empty() {
        return Err(ConfigError::ParseError(
            "no importable proxies found in Clash YAML".to_string(),
        ));
    }
    Ok(nodes)
}

fn parse_inline_yaml_map(inner: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for pair in inner.split(',') {
        if let Some((k, v)) = parse_yaml_kv(pair.trim()) {
            map.insert(k, v);
        }
    }
    map
}

fn parse_yaml_kv(input: &str) -> Option<(String, String)> {
    let (k, v) = input.split_once(':')?;
    let key = k.trim().trim_matches(['"', '\'']).to_string();
    let val = v.trim().trim_matches(['"', '\'']).to_string();
    if key.is_empty() {
        None
    } else {
        Some((key, val))
    }
}

fn map_protocol_name(kind: &str) -> Option<OutboundProtocol> {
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
        "anytls" => Some(OutboundProtocol::AnyTls),
        "masque" => Some(OutboundProtocol::Masque),
        "chain" => Some(OutboundProtocol::Chain),
        "snell" => Some(OutboundProtocol::Snell),
        "l2tp" | "l2tp_ipsec" | "l2tp-ipsec" => Some(OutboundProtocol::L2tpIpsec),
        "pptp" => Some(OutboundProtocol::Pptp),
        "softether" => Some(OutboundProtocol::SoftEther),
        _ => None,
    }
}
