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
use crate::config::{
    ConfigError, OutboundNode, OutboundProtocol, strip_reserved_transport_options,
};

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

    if trimmed.contains("proxies:") || trimmed.contains("proxy-providers:") {
        return parse_clash_yaml_report(trimmed);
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
    let root: Value = crate::parse_strict_json_str(text)?;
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
        if let Some(tls) = obj.get("tls") {
            if tls.get("enabled").and_then(Value::as_bool) == Some(true) {
                set_opt(&mut transport_options, "tls", "true");
            }
            if let Some(sni) = tls.get("server_name").and_then(Value::as_str) {
                set_opt(&mut transport_options, "sni", sni);
            }
            if tls.get("insecure").and_then(Value::as_bool) == Some(true) {
                set_opt(&mut transport_options, "skip_cert_verify", "true");
            }
            if let Some(alpn_arr) = tls.get("alpn").and_then(Value::as_array) {
                let joined: Vec<&str> = alpn_arr.iter().filter_map(Value::as_str).collect();
                if !joined.is_empty() {
                    set_opt(&mut transport_options, "alpn", &joined.join(","));
                }
            }
            if let Some(fp) = tls
                .get("utls")
                .and_then(|u| u.get("fingerprint"))
                .and_then(Value::as_str)
            {
                set_opt(&mut transport_options, "fp", fp);
            }
            if let Some(reality) = tls.get("reality")
                && reality.get("enabled").and_then(Value::as_bool) != Some(false)
            {
                set_opt(&mut transport_options, "security", "reality");
                set_opt(&mut transport_options, "reality", "true");
                if let Some(pbk) = reality.get("public_key").and_then(Value::as_str) {
                    set_opt(&mut transport_options, "pbk", pbk);
                }
                if let Some(sid) = reality.get("short_id").and_then(Value::as_str) {
                    set_opt(&mut transport_options, "sid", sid);
                }
            }
        }
        if let Some(tr) = obj.get("transport") {
            if let Some(t) = tr.get("type").and_then(Value::as_str) {
                set_opt(&mut transport_options, "network", t);
            }
            if let Some(p) = tr.get("path").and_then(Value::as_str) {
                set_opt(&mut transport_options, "path", p);
            }
            if let Some(svc) = tr.get("service_name").and_then(Value::as_str) {
                set_opt(&mut transport_options, "serviceName", svc);
            }
            if let Some(ed) = tr.get("max_early_data").and_then(Value::as_u64) {
                set_opt(&mut transport_options, "ws_max_early_data", &ed.to_string());
            }
            if let Some(hdrs) = tr.get("headers").and_then(Value::as_object) {
                for (hk, hv) in hdrs {
                    if let Some(vs) = hv.as_str() {
                        if hk.eq_ignore_ascii_case("host") {
                            set_opt(&mut transport_options, "ws_host", vs);
                        } else {
                            set_opt(&mut transport_options, &format!("ws_header_{hk}"), vs);
                        }
                    }
                }
            }
        }
        if let Some(method) = obj.get("method").and_then(Value::as_str) {
            set_opt(&mut transport_options, "cipher", method);
        }
        let credential = obj
            .get("password")
            .or_else(|| obj.get("uuid"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .or_else(|| Some("singbox_credential".to_string()));
        let protocol = if protocol == OutboundProtocol::Shadowsocks
            && transport_options
                .get("cipher")
                .is_some_and(|c| c.starts_with("2022-"))
        {
            OutboundProtocol::Shadowsocks2022
        } else {
            protocol
        };

        strip_reserved_transport_options(&mut transport_options);
        nodes.push(OutboundNode::new(
            name,
            protocol,
            server,
            port,
            credential,
            transport_options,
        ));
    }

    if nodes.is_empty() {
        return Err(ConfigError::ParseError(
            "no importable outbound nodes found in sing-box JSON".to_string(),
        ));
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
