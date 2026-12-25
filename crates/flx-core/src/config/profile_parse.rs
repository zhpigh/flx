//! Compact `serde_json::Value` -> `Profile` parser used by `persistence.rs` so Fat-LTO
//! dead-strips duplicate `StrRead` `Deserialize` monomorphizations in `flxctl`.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::JsonObj;
use crate::config::{
    CaptureMode, ConfigError, OutboundNode, OutboundProtocol, Profile, RoutingMode, ThemeMode,
};
use crate::safety::GuardrailError;

fn parse_protocol_exact(s: &str) -> Option<OutboundProtocol> {
    match s {
        "direct" => Some(OutboundProtocol::Direct),
        "reject" => Some(OutboundProtocol::Reject),
        "socks5" => Some(OutboundProtocol::Socks5),
        "http_connect" => Some(OutboundProtocol::HttpConnect),
        "vless" => Some(OutboundProtocol::Vless),
        "hysteria2" => Some(OutboundProtocol::Hysteria2),
        "tuic" => Some(OutboundProtocol::Tuic),
        "shadowsocks" => Some(OutboundProtocol::Shadowsocks),
        "shadowsocks2022" => Some(OutboundProtocol::Shadowsocks2022),
        "trojan" => Some(OutboundProtocol::Trojan),
        "wire_guard" => Some(OutboundProtocol::WireGuard),
        "vmess" => Some(OutboundProtocol::Vmess),
        "any_tls" => Some(OutboundProtocol::AnyTls),
        "masque" => Some(OutboundProtocol::Masque),
        "chain" => Some(OutboundProtocol::Chain),
        "open_vpn" => Some(OutboundProtocol::OpenVpn),
        "open_connect" => Some(OutboundProtocol::OpenConnect),
        "ike_v2" => Some(OutboundProtocol::IkeV2),
        "ssh" => Some(OutboundProtocol::Ssh),
        "snell" => Some(OutboundProtocol::Snell),
        "naive_proxy" => Some(OutboundProtocol::NaiveProxy),
        "mieru" => Some(OutboundProtocol::Mieru),
        "trust_tunnel" => Some(OutboundProtocol::TrustTunnel),
        "tailscale" => Some(OutboundProtocol::Tailscale),
        "easy_tier" => Some(OutboundProtocol::EasyTier),
        "zero_tier" => Some(OutboundProtocol::ZeroTier),
        "net_bird" => Some(OutboundProtocol::NetBird),
        "nebula" => Some(OutboundProtocol::Nebula),
        "l2tp_ipsec" => Some(OutboundProtocol::L2tpIpsec),
        "pptp" => Some(OutboundProtocol::Pptp),
        "soft_ether" => Some(OutboundProtocol::SoftEther),
        _ => None,
    }
}

#[inline(never)]
pub(crate) fn parse_profile_from_bytes(raw: &[u8]) -> Result<Profile, ConfigError> {
    let val: Value = crate::parse_json_utf8(raw)?;
    parse_profile_from_value(&val)
}

#[inline(never)]
pub(crate) fn parse_profile_from_value(val: &Value) -> Result<Profile, ConfigError> {
    let me = |e: GuardrailError| ConfigError::ParseError(e.to_string());
    let o = JsonObj::from_value(val, false).map_err(me)?;
    let mode = match o.req_str("mode").map_err(me)?.as_str() {
        "rule" => RoutingMode::Rule,
        "global" => RoutingMode::Global,
        "direct" => RoutingMode::Direct,
        other => return Err(ConfigError::ParseError(format!("invalid mode '{other}'"))),
    };
    let capture = match o.req_str("capture").map_err(me)?.as_str() {
        "tun_auto" => CaptureMode::TunAuto,
        "system_proxy" => CaptureMode::SystemProxy,
        "mixed" => CaptureMode::Mixed,
        other => {
            return Err(ConfigError::ParseError(format!(
                "invalid capture '{other}'"
            )));
        }
    };
    let theme = match o.req_str("theme").map_err(me)?.as_str() {
        "system" => ThemeMode::System,
        "light" => ThemeMode::Light,
        "dark" => ThemeMode::Dark,
        "midnight" => ThemeMode::Midnight,
        "warm-paper" => ThemeMode::WarmPaper,
        "high-contrast" => ThemeMode::HighContrast,
        other => return Err(ConfigError::ParseError(format!("invalid theme '{other}'"))),
    };
    let Some(nodes_arr) = o.get("nodes").and_then(Value::as_array) else {
        return Err(ConfigError::ParseError("missing nodes array".to_string()));
    };
    let mut nodes = Vec::with_capacity(nodes_arr.len());
    for item in nodes_arr {
        let no = JsonObj::from_value(item, false).map_err(me)?;
        let proto_s = no.req_str("protocol").map_err(me)?;
        let protocol = parse_protocol_exact(&proto_s)
            .ok_or_else(|| ConfigError::ParseError(format!("invalid protocol '{proto_s}'")))?;
        let mut transport_options = BTreeMap::new();
        if let Some(m) = no.opt_object("transport_options").map_err(me)? {
            for (k, v) in m {
                let Some(vs) = v.as_str() else {
                    return Err(ConfigError::ParseError(
                        "transport_options values must be strings".to_string(),
                    ));
                };
                transport_options.insert(k.clone(), vs.to_string());
            }
        }
        nodes.push(OutboundNode {
            name: no.req_str("name").map_err(me)?,
            protocol,
            server: no.req_str("server").map_err(me)?,
            port: no.req_u16("port").map_err(me)?,
            credential_ref: no.opt_str("credential_ref").map_err(me)?,
            transport_options,
            group: no.opt_str("group").map_err(me)?,
            last_rtt_ms: no.opt_u64("last_rtt_ms").map_err(me)?,
        });
    }
    Ok(Profile {
        mode,
        capture,
        fake_ip: o.req_bool("fake_ip").map_err(me)?,
        sniffing: o.req_bool("sniffing").map_err(me)?,
        kill_switch: o.req_bool("kill_switch").map_err(me)?,
        theme,
        locale: o.req_str("locale").map_err(me)?,
        selected_outbound: o.req_str("selected_outbound").map_err(me)?,
        nodes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_protocol_exact_matches_serde_snake_case_for_all_variants() {
        const ALL: &[OutboundProtocol] = &[
            OutboundProtocol::Direct,
            OutboundProtocol::Reject,
            OutboundProtocol::Socks5,
            OutboundProtocol::HttpConnect,
            OutboundProtocol::Vless,
            OutboundProtocol::Hysteria2,
            OutboundProtocol::Tuic,
            OutboundProtocol::Shadowsocks,
            OutboundProtocol::Shadowsocks2022,
            OutboundProtocol::Trojan,
            OutboundProtocol::WireGuard,
            OutboundProtocol::Vmess,
            OutboundProtocol::AnyTls,
            OutboundProtocol::Masque,
            OutboundProtocol::Chain,
            OutboundProtocol::OpenVpn,
            OutboundProtocol::OpenConnect,
            OutboundProtocol::IkeV2,
            OutboundProtocol::Ssh,
            OutboundProtocol::Snell,
            OutboundProtocol::NaiveProxy,
            OutboundProtocol::Mieru,
            OutboundProtocol::TrustTunnel,
            OutboundProtocol::Tailscale,
            OutboundProtocol::EasyTier,
            OutboundProtocol::ZeroTier,
            OutboundProtocol::NetBird,
            OutboundProtocol::Nebula,
            OutboundProtocol::L2tpIpsec,
            OutboundProtocol::Pptp,
            OutboundProtocol::SoftEther,
        ];
        for &p in ALL {
            let encoded = serde_json::to_string(&p).unwrap();
            let raw = encoded.trim_matches('"');
            assert_eq!(parse_protocol_exact(raw), Some(p), "mismatch for {raw}");
        }
    }
}
