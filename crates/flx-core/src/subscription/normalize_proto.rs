//! Protocol-specific safe parameter normalizers (VLESS, VMess, SS2022, Hysteria2, TUIC, AnyTLS, WireGuard).

use std::collections::BTreeMap;

use crate::config::{OutboundNode, OutboundProtocol};
use crate::subscription::normalize::{
    MAX_ANYTLS_MIN_IDLE, MAX_HY2_MBPS, MAX_IDLE_TIMEOUT_SECS, MAX_WG_MTU, MAX_WS_EARLY_DATA_LEN,
    MIN_IDLE_TIMEOUT_SECS, MIN_WG_MTU, first_non_empty, parse_bounded_timeout_ms,
};

pub(super) fn normalize_transport_layer(opts: &mut BTreeMap<String, String>) {
    if let Some(raw_net) = first_non_empty(opts, &["network", "type"]) {
        let norm = match raw_net.to_ascii_lowercase().as_str() {
            "websocket" | "ws" => "ws",
            "splithttp" | "xhttp" => "xhttp",
            "http_upgrade" | "http-upgrade" | "httpupgrade" => "httpupgrade",
            "grpc" => "grpc",
            "tcp" => "tcp",
            "h2" | "http" => "http",
            other => {
                opts.insert("network".to_string(), other.to_string());
                ""
            }
        };
        if !norm.is_empty() {
            opts.insert("network".to_string(), norm.to_string());
        }
    }

    if let Some(path) = first_non_empty(opts, &["ws_path", "ws-path"]) {
        opts.insert("ws_path".to_string(), path);
    }
    if let Some(host) = first_non_empty(opts, &["ws_host", "ws-host"]) {
        opts.insert("ws_host".to_string(), host);
    }
    if let Some(raw_ed) = first_non_empty(
        opts,
        &[
            "ws_max_early_data",
            "max_early_data",
            "max-early-data",
            "ed",
        ],
    ) && let Ok(ed) = raw_ed.parse::<usize>()
    {
        opts.insert(
            "ws_max_early_data".to_string(),
            ed.min(MAX_WS_EARLY_DATA_LEN).to_string(),
        );
    }
    if let Some(svc) = first_non_empty(
        opts,
        &[
            "serviceName",
            "service_name",
            "service-name",
            "grpc_service_name",
            "grpc-service-name",
        ],
    ) {
        opts.insert("serviceName".to_string(), svc);
    }
    if let Some(xp) = first_non_empty(opts, &["xhttp_path", "xhttp-path"]) {
        opts.insert("xhttp_path".to_string(), xp);
    }
    if let Some(xm) = first_non_empty(opts, &["xhttp_mode", "xhttp-mode"]) {
        opts.insert("xhttp_mode".to_string(), xm.to_ascii_lowercase());
    }
}

pub(super) fn normalize_vless(opts: &mut BTreeMap<String, String>) {
    if let Some(raw_flow) = opts.get("flow").cloned() {
        let lower = raw_flow.trim().to_ascii_lowercase();
        if lower.is_empty() || lower == "none" {
            opts.remove("flow");
        } else {
            opts.insert("flow".to_string(), lower);
        }
    }
    if let Some(pbk) = first_non_empty(opts, &["pbk", "reality_public_key", "public_key"]) {
        opts.insert("pbk".to_string(), pbk);
        opts.insert("reality".to_string(), "true".to_string());
        opts.insert("security".to_string(), "reality".to_string());
    }
    if let Some(sid) = first_non_empty(opts, &["sid", "reality_short_id", "short_id"]) {
        opts.insert("sid".to_string(), sid);
    }
}

pub(super) fn normalize_vmess(opts: &mut BTreeMap<String, String>) {
    if let Some(c) = first_non_empty(opts, &["cipher", "scy"]) {
        opts.insert("cipher".to_string(), c.to_ascii_lowercase());
    }
    if let Some(aid) = first_non_empty(opts, &["alter_id", "alterId", "aid"])
        && let Ok(v) = aid.parse::<u16>()
    {
        opts.insert("alter_id".to_string(), v.to_string());
    }
}

pub(super) fn normalize_shadowsocks(node: &mut OutboundNode) {
    if let Some(c) = first_non_empty(&node.transport_options, &["cipher", "method"]) {
        let lower = c.to_ascii_lowercase();
        if lower.starts_with("2022-") {
            node.protocol = OutboundProtocol::Shadowsocks2022;
        }
        node.transport_options.insert("cipher".to_string(), lower);
    }
}

fn parse_mbps_clamped(raw: &str) -> Option<u64> {
    let digits = raw
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_end_matches(|c: char| !c.is_ascii_digit());
    let val = digits.parse::<u64>().ok()?;
    (val > 0).then(|| val.clamp(1, MAX_HY2_MBPS))
}

pub(super) fn normalize_hysteria2(opts: &mut BTreeMap<String, String>) {
    if let Some(up) = first_non_empty(opts, &["up_mbps", "up"]).and_then(|s| parse_mbps_clamped(&s))
    {
        opts.insert("up_mbps".to_string(), up.to_string());
    }
    if let Some(dn) =
        first_non_empty(opts, &["down_mbps", "down"]).and_then(|s| parse_mbps_clamped(&s))
    {
        opts.insert("down_mbps".to_string(), dn.to_string());
    }
    if let Some(hop) = first_non_empty(opts, &["hop_interval", "hop-interval"])
        && let Some(ms) = parse_bounded_timeout_ms(
            &hop,
            MIN_IDLE_TIMEOUT_SECS * 1_000,
            MAX_IDLE_TIMEOUT_SECS * 1_000,
        )
    {
        opts.insert("hop_interval".to_string(), (ms / 1_000).to_string());
    }
    if let Some(obfs_pw) = first_non_empty(opts, &["obfs_password", "obfs-password"]) {
        opts.insert("obfs_password".to_string(), obfs_pw);
    }
}

pub(super) fn normalize_tuic(opts: &mut BTreeMap<String, String>) {
    if let Some(cc) = first_non_empty(
        opts,
        &[
            "congestion_control",
            "congestion-control",
            "congestion-controller",
        ],
    ) {
        opts.insert("congestion_control".to_string(), cc.to_ascii_lowercase());
    }
    if let Some(urm) = first_non_empty(opts, &["udp_relay_mode", "udp-relay-mode"]) {
        opts.insert("udp_relay_mode".to_string(), urm.to_ascii_lowercase());
    }
    if let Some(zrtt) = first_non_empty(opts, &["zero_rtt_handshake", "reduce-rtt", "reduce_rtt"])
        && matches!(zrtt.to_ascii_lowercase().as_str(), "true" | "1" | "yes")
    {
        opts.insert("zero_rtt_handshake".to_string(), "true".to_string());
    }
}

pub(super) fn normalize_anytls(opts: &mut BTreeMap<String, String>) {
    if let Some(raw) = first_non_empty(
        opts,
        &["idle_session_check_interval", "idle-session-check-interval"],
    ) && let Some(ms) = parse_bounded_timeout_ms(
        &raw,
        MIN_IDLE_TIMEOUT_SECS * 1_000,
        MAX_IDLE_TIMEOUT_SECS * 1_000,
    ) {
        opts.insert(
            "idle_session_check_interval".to_string(),
            format!("{}s", ms / 1_000),
        );
    }
    if let Some(raw) = first_non_empty(opts, &["min_idle_session", "min-idle-session"])
        && let Ok(v) = raw.parse::<u64>()
    {
        opts.insert(
            "min_idle_session".to_string(),
            v.min(MAX_ANYTLS_MIN_IDLE).to_string(),
        );
    }
}

pub(super) fn normalize_wireguard(opts: &mut BTreeMap<String, String>) {
    if let Some(pk) = first_non_empty(
        opts,
        &["peer_public_key", "public-key", "public_key", "publickey"],
    ) {
        opts.insert("peer_public_key".to_string(), pk);
    }
    if let Some(psk) = first_non_empty(
        opts,
        &[
            "preshared_key",
            "preshared-key",
            "pre_shared_key",
            "pre-shared-key",
            "presharedkey",
        ],
    ) {
        opts.insert("preshared_key".to_string(), psk);
    }
    if let Some(addr) = first_non_empty(opts, &["local_address", "address", "ip"]) {
        opts.insert("local_address".to_string(), addr);
    }
    if let Some(raw_mtu) = opts.get("mtu").cloned() {
        match raw_mtu.trim().parse::<u16>() {
            Ok(m) if m > 0 => {
                opts.insert(
                    "mtu".to_string(),
                    m.clamp(MIN_WG_MTU, MAX_WG_MTU).to_string(),
                );
            }
            _ => {
                opts.remove("mtu");
            }
        }
    }
    if let Some(raw_ka) = first_non_empty(opts, &["persistent_keepalive", "persistent-keepalive"])
        && let Ok(ka) = raw_ka.parse::<u64>()
    {
        opts.insert(
            "persistent_keepalive".to_string(),
            ka.min(MAX_IDLE_TIMEOUT_SECS).to_string(),
        );
    }
}
