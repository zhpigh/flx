//! Sing-box JSON outbound option & credential extractors (`tls`, `transport`, protocol options).

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::config::OutboundProtocol;
use crate::config::import::set_opt;

pub(super) fn extract_tls_options(obj: &Map<String, Value>, opts: &mut BTreeMap<String, String>) {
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

pub(super) fn extract_transport_options(
    obj: &Map<String, Value>,
    opts: &mut BTreeMap<String, String>,
) {
    let Some(tr) = obj.get("transport") else {
        return;
    };
    if let Some(t) = tr.get("type").and_then(Value::as_str) {
        set_opt(opts, "network", t);
    }
    if let Some(p) = tr.get("path").and_then(Value::as_str) {
        set_opt(opts, "path", p);
    }
    if let Some(m) = tr.get("mode").and_then(Value::as_str) {
        set_opt(opts, "xhttp_mode", m);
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

pub(super) fn extract_protocol_options(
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
    if let Some(detour) = obj
        .get("detour")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        set_opt(opts, "dialer_proxy", detour);
    }
    if let Some(timeout) = obj.get("connect_timeout").and_then(Value::as_str) {
        set_opt(opts, "connect_timeout", timeout);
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
            if let Some(ports) = obj.get("server_ports").and_then(Value::as_array) {
                let joined: Vec<&str> = ports.iter().filter_map(Value::as_str).collect();
                if !joined.is_empty() {
                    set_opt(opts, "ports", &joined.join(","));
                }
            } else if let Some(ports) = obj
                .get("server_ports")
                .or_else(|| obj.get("ports"))
                .and_then(Value::as_str)
            {
                set_opt(opts, "ports", ports);
            }
            if let Some(hop) = obj.get("hop_interval").and_then(Value::as_str) {
                set_opt(opts, "hop_interval", hop);
            }
            if let Some(obfs) = obj.get("obfs") {
                if let Some(obfs_type) = obfs.get("type").and_then(Value::as_str) {
                    set_opt(opts, "obfs", obfs_type);
                }
                if let Some(obfs_pw) = obfs
                    .get("password")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    set_opt(opts, "obfs_password", obfs_pw);
                }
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
            if let Some(psk) = obj
                .get("pre_shared_key")
                .or_else(|| obj.get("preshared_key"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                set_opt(opts, "preshared_key", psk);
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
            if let Some(v) = obj.get("idle_session_timeout").and_then(Value::as_str) {
                set_opt(opts, "idle_timeout", v);
            }
            if let Some(v) = obj.get("min_idle_session").and_then(Value::as_u64) {
                set_opt(opts, "min_idle_session", &v.to_string());
            }
        }
        _ => {}
    }
}

pub(super) fn extract_credential(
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
