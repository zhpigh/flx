//! Sing-box JSON subscription & config importer (`outbounds` + `route.rules` + `route.final`).
//!
//! Supports `vless`, `vmess`, `trojan`, `shadowsocks`/`ss2022`, `hysteria2`, `tuic`,
//! `wireguard`, `anytls`, `socks`, `http`, `masque`, `snell`, plus `selector`/`urltest`
//! proxy groups and `route.rules` mapped into `SurgeRule` / `RouteRule`.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::config::import::{map_protocol_name, set_opt};
use crate::config::legacy::{ImportReport, detect_legacy_warnings};
use crate::config::surge::SurgeProxyGroup;
use crate::config::{
    ConfigError, OutboundNode, OutboundProtocol, strip_reserved_transport_options,
};
use crate::subscription::guard::{MAX_SUBSCRIPTION_NODES, has_control_char};
use crate::subscription::singbox_rules::parse_singbox_route_rules;

/// Parse a Sing-box JSON document (`{"outbounds": [...], "route": {"rules": [...]}}` or bare array).
#[inline(never)]
pub fn parse_singbox_json_report(text: &str) -> Result<ImportReport, ConfigError> {
    let root: Value = crate::parse_strict_json_str(text)?;
    parse_singbox_json_value(&root)
}

/// Parse an already-parsed strict JSON `Value` as Sing-box JSON.
#[inline(never)]
pub fn parse_singbox_json_value(root: &Value) -> Result<ImportReport, ConfigError> {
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
    let mut proxy_groups = Vec::new();
    for item in arr {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let kind = obj
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if matches!(kind.as_str(), "selector" | "urltest") {
            if let Some(grp) = parse_singbox_group(obj, &kind)? {
                proxy_groups.push(grp);
            }
            continue;
        }
        if matches!(kind.as_str(), "direct" | "block" | "reject" | "dns") {
            continue;
        }
        let Some(protocol) = map_protocol_name(&kind) else {
            continue;
        };
        if nodes.len() >= MAX_SUBSCRIPTION_NODES {
            return Err(ConfigError::ParseError(format!(
                "sing-box JSON exceeds maximum {MAX_SUBSCRIPTION_NODES} outbounds"
            )));
        }
        nodes.push(parse_singbox_outbound(obj, protocol)?);
    }

    let rules = parse_singbox_route_rules(root)?;
    if nodes.is_empty() {
        return Err(ConfigError::ParseError(
            "no importable outbound nodes found in sing-box JSON".to_string(),
        ));
    }

    let legacy_warnings = detect_legacy_warnings(&nodes);
    Ok(ImportReport {
        format: "singbox_json".to_string(),
        nodes,
        proxy_groups,
        rules,
        legacy_warnings,
        ..Default::default()
    })
}

fn parse_singbox_group(
    obj: &Map<String, Value>,
    strategy: &str,
) -> Result<Option<SurgeProxyGroup>, ConfigError> {
    let Some(name_raw) = obj.get("tag").and_then(Value::as_str) else {
        return Ok(None);
    };
    let name = name_raw.trim();
    if name.is_empty() {
        return Ok(None);
    }
    if has_control_char(name) {
        return Err(ConfigError::ParseError(
            "sing-box group tag contains forbidden control characters".to_string(),
        ));
    }
    let mut members = Vec::new();
    if let Some(arr) = obj.get("outbounds").and_then(Value::as_array) {
        for raw_m in arr.iter().filter_map(Value::as_str) {
            let m = raw_m.trim();
            if m.is_empty() {
                continue;
            }
            if has_control_char(m) {
                return Err(ConfigError::ParseError(
                    "sing-box group outbound member contains forbidden control characters"
                        .to_string(),
                ));
            }
            members.push(m.to_string());
        }
    }
    let mut options = BTreeMap::new();
    for key in ["url", "interval", "default"] {
        if let Some(val) = obj.get(key).and_then(Value::as_str) {
            if has_control_char(val) {
                return Err(ConfigError::ParseError(format!(
                    "sing-box group option '{key}' contains forbidden control characters"
                )));
            }
            set_opt(&mut options, key, val);
        }
    }
    Ok(Some(SurgeProxyGroup {
        name: name.to_string(),
        strategy: strategy.to_string(),
        members,
        options,
    }))
}

fn parse_singbox_outbound(
    obj: &Map<String, Value>,
    base_protocol: OutboundProtocol,
) -> Result<OutboundNode, ConfigError> {
    let name = obj
        .get("tag")
        .or_else(|| obj.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("imported-node")
        .to_string();
    if has_control_char(&name) {
        return Err(ConfigError::ParseError(
            "sing-box outbound tag contains forbidden control characters".to_string(),
        ));
    }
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
        .filter(|&p| p > 0)
        .ok_or_else(|| {
            ConfigError::ParseError(format!("missing valid server_port for '{name}'"))
        })?;

    let mut opts = BTreeMap::new();
    extract_tls_options(obj, &mut opts);
    extract_transport_options(obj, &mut opts);
    extract_protocol_options(obj, base_protocol, &mut opts);

    let credential = extract_credential(obj, base_protocol, &mut opts);
    let protocol = if base_protocol == OutboundProtocol::Shadowsocks
        && opts.get("cipher").is_some_and(|c| c.starts_with("2022-"))
    {
        OutboundProtocol::Shadowsocks2022
    } else {
        base_protocol
    };

    strip_reserved_transport_options(&mut opts);
    Ok(OutboundNode::new(
        name, protocol, server, port, credential, opts,
    ))
}

fn extract_tls_options(obj: &Map<String, Value>, opts: &mut BTreeMap<String, String>) {
    let Some(tls) = obj.get("tls") else {
        return;
    };
    if tls.get("enabled").and_then(Value::as_bool) == Some(true) {
        set_opt(opts, "tls", "true");
    }
    if let Some(sni) = tls.get("server_name").and_then(Value::as_str) {
        set_opt(opts, "sni", sni);
    }
    if tls.get("insecure").and_then(Value::as_bool) == Some(true) {
        set_opt(opts, "skip_cert_verify", "true");
    }
    if let Some(alpn_arr) = tls.get("alpn").and_then(Value::as_array) {
        let joined: Vec<&str> = alpn_arr.iter().filter_map(Value::as_str).collect();
        if !joined.is_empty() {
            set_opt(opts, "alpn", &joined.join(","));
        }
    }
    if let Some(fp) = tls
        .get("utls")
        .and_then(|u| u.get("fingerprint"))
        .and_then(Value::as_str)
    {
        set_opt(opts, "fp", fp);
    }
    if let Some(reality) = tls.get("reality")
        && reality.get("enabled").and_then(Value::as_bool) != Some(false)
    {
        set_opt(opts, "security", "reality");
        set_opt(opts, "reality", "true");
        if let Some(pbk) = reality.get("public_key").and_then(Value::as_str) {
            set_opt(opts, "pbk", pbk);
        }
        if let Some(sid) = reality.get("short_id").and_then(Value::as_str) {
            set_opt(opts, "sid", sid);
        }
    }
}

fn extract_transport_options(obj: &Map<String, Value>, opts: &mut BTreeMap<String, String>) {
    let Some(tr) = obj.get("transport") else {
        return;
    };
    if let Some(t) = tr.get("type").and_then(Value::as_str) {
        set_opt(opts, "network", t);
    }
    if let Some(p) = tr.get("path").and_then(Value::as_str) {
        set_opt(opts, "path", p);
    }
    if let Some(svc) = tr.get("service_name").and_then(Value::as_str) {
        set_opt(opts, "serviceName", svc);
    }
    if let Some(ed) = tr.get("max_early_data").and_then(Value::as_u64) {
        set_opt(opts, "ws_max_early_data", &ed.to_string());
    }
    if let Some(hdrs) = tr.get("headers").and_then(Value::as_object) {
        for (hk, hv) in hdrs {
            if let Some(vs) = hv.as_str() {
                if hk.eq_ignore_ascii_case("host") {
                    set_opt(opts, "ws_host", vs);
                } else {
                    set_opt(opts, &format!("ws_header_{hk}"), vs);
                }
            }
        }
    }
}

fn extract_protocol_options(
    obj: &Map<String, Value>,
    proto: OutboundProtocol,
    opts: &mut BTreeMap<String, String>,
) {
    if let Some(method) = obj.get("method").and_then(Value::as_str) {
        set_opt(opts, "cipher", method);
    }
    if let Some(flow) = obj.get("flow").and_then(Value::as_str) {
        set_opt(opts, "flow", flow);
    }
    if let Some(plugin) = obj.get("plugin").and_then(Value::as_str) {
        set_opt(opts, "plugin", plugin);
    }
    if let Some(plugin_opts) = obj.get("plugin_opts").and_then(Value::as_str) {
        set_opt(opts, "plugin_opts", plugin_opts);
    }
    match proto {
        OutboundProtocol::Vmess => {
            if let Some(sec) = obj.get("security").and_then(Value::as_str) {
                set_opt(opts, "cipher", sec);
            }
            if let Some(aid) = obj.get("alter_id").and_then(Value::as_u64) {
                set_opt(opts, "alter_id", &aid.to_string());
            }
        }
        OutboundProtocol::Hysteria2 => {
            for k in ["up_mbps", "down_mbps"] {
                if let Some(v) = obj.get(k).and_then(Value::as_u64) {
                    set_opt(opts, k, &v.to_string());
                }
            }
            if let Some(obfs_type) = obj
                .get("obfs")
                .and_then(|o| o.get("type"))
                .and_then(Value::as_str)
            {
                set_opt(opts, "obfs", obfs_type);
            }
        }
        OutboundProtocol::Tuic => {
            for k in ["congestion_control", "udp_relay_mode"] {
                if let Some(v) = obj.get(k).and_then(Value::as_str) {
                    set_opt(opts, k, v);
                }
            }
            if obj.get("zero_rtt_handshake").and_then(Value::as_bool) == Some(true) {
                set_opt(opts, "zero_rtt_handshake", "true");
            }
        }
        OutboundProtocol::WireGuard => {
            if let Some(pk) = obj.get("peer_public_key").and_then(Value::as_str) {
                set_opt(opts, "peer_public_key", pk);
            }
            if let Some(mtu) = obj.get("mtu").and_then(Value::as_u64) {
                set_opt(opts, "mtu", &mtu.to_string());
            }
            if let Some(addrs) = obj.get("local_address").and_then(Value::as_array) {
                let joined: Vec<&str> = addrs.iter().filter_map(Value::as_str).collect();
                if !joined.is_empty() {
                    set_opt(opts, "local_address", &joined.join(","));
                }
            }
            if let Some(res) = obj.get("reserved").and_then(Value::as_array) {
                let nums: Vec<String> = res
                    .iter()
                    .filter_map(Value::as_u64)
                    .map(|n| n.to_string())
                    .collect();
                if !nums.is_empty() {
                    set_opt(opts, "reserved", &nums.join(","));
                }
            }
        }
        OutboundProtocol::AnyTls => {
            if let Some(v) = obj
                .get("idle_session_check_interval")
                .and_then(Value::as_str)
            {
                set_opt(opts, "idle_session_check_interval", v);
            }
            if let Some(v) = obj.get("min_idle_session").and_then(Value::as_u64) {
                set_opt(opts, "min_idle_session", &v.to_string());
            }
        }
        _ => {}
    }
}

fn extract_credential(
    obj: &Map<String, Value>,
    proto: OutboundProtocol,
    opts: &mut BTreeMap<String, String>,
) -> Option<String> {
    let pw = obj
        .get("password")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let uuid = obj
        .get("uuid")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let priv_key = obj
        .get("private_key")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());

    match (proto, pw, uuid, priv_key) {
        (OutboundProtocol::Tuic, Some(p), Some(u), _) => {
            set_opt(opts, "uuid", u);
            Some(p.to_string())
        }
        (OutboundProtocol::WireGuard, _, _, Some(pk)) => Some(pk.to_string()),
        (_, Some(p), _, _) => Some(p.to_string()),
        (_, _, Some(u), _) => Some(u.to_string()),
        (_, _, _, Some(pk)) => Some(pk.to_string()),
        _ => Some("singbox_credential".to_string()),
    }
}
