//! V1 Single-node upsert RPC (`nodes.upsert`) with `dialer_proxy` persistence & cycle detection.

use std::collections::BTreeMap;

use flx_core::cjson as json;
use flx_core::{GuardrailError, JsonObj, OutboundNode, OutboundProtocol};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{RPC_META_KEYS, ok_connected};
use crate::handlers_wave18_pair::require_human_trusted;
use crate::runtime::DaemonRuntime;

fn parse_outbound_protocol(raw: &str) -> Result<OutboundProtocol, GuardrailError> {
    let norm = raw.trim().to_ascii_lowercase().replace('-', "_");
    match norm.as_str() {
        "vless" => Ok(OutboundProtocol::Vless),
        "vmess" | "vmess_aead" => Ok(OutboundProtocol::Vmess),
        "trojan" => Ok(OutboundProtocol::Trojan),
        "shadowsocks" | "ss" => Ok(OutboundProtocol::Shadowsocks),
        "shadowsocks_2022" | "ss2022" | "shadowsocks2022" => Ok(OutboundProtocol::Shadowsocks2022),
        "hysteria2" | "hy2" => Ok(OutboundProtocol::Hysteria2),
        "tuic" => Ok(OutboundProtocol::Tuic),
        "wireguard" | "wg" | "amnezia_wg" | "awg" => Ok(OutboundProtocol::WireGuard),
        "anytls" | "any_tls" => Ok(OutboundProtocol::AnyTls),
        "socks5" | "socks" => Ok(OutboundProtocol::Socks5),
        "http" | "http_connect" => Ok(OutboundProtocol::HttpConnect),
        "ssh" => Ok(OutboundProtocol::Ssh),
        "snell" => Ok(OutboundProtocol::Snell),
        "naiveproxy" | "naive" => Ok(OutboundProtocol::NaiveProxy),
        "mieru" => Ok(OutboundProtocol::Mieru),
        "trusttunnel" => Ok(OutboundProtocol::TrustTunnel),
        "masque" => Ok(OutboundProtocol::Masque),
        "chain" => Ok(OutboundProtocol::Chain),
        _ => Err(GuardrailError::invalid_argument(
            "protocol",
            &format!("unsupported protocol '{raw}'"),
        )),
    }
}

pub(crate) async fn handle_nodes_upsert(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "nodes.upsert";
    let (actor, ctx) = match require_human_trusted(rt, STEP, p).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let obj = match JsonObj::from_value(p, false) {
        Ok(o) => o,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    if let Err(err) = obj.deny_unknown(
        &[
            "name",
            "protocol",
            "server",
            "port",
            "credential_ref",
            "transport_options",
            "group",
            "dialer_proxy",
            "dialer-proxy",
        ],
        RPC_META_KEYS,
    ) {
        return err_env(cat, loc, STEP, err);
    }

    let name = match obj.req_str("name") {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let proto_str = match obj.req_str("protocol") {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let protocol = match parse_outbound_protocol(&proto_str) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let server = match obj.req_str("server") {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let port_u64 = match obj.req_u64("port") {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let Ok(port) = u16::try_from(port_u64) else {
        return err_env(
            cat,
            loc,
            STEP,
            GuardrailError::invalid_argument("port", "port must be 1..=65535"),
        );
    };

    let credential_ref = match obj.opt_str("credential_ref") {
        Ok(Some(s)) if !s.trim().is_empty() && !s.contains('•') => Some(s),
        Ok(_) => None,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let group = match obj.opt_str("group") {
        Ok(v) => v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        Err(err) => return err_env(cat, loc, STEP, err),
    };

    let mut transport_options = BTreeMap::new();
    if let Some(val) = obj.get("transport_options")
        && !val.is_null()
    {
        let Some(map) = val.as_object() else {
            return err_env(
                cat,
                loc,
                STEP,
                GuardrailError::invalid_argument(
                    "transport_options",
                    "transport_options must be a string map",
                ),
            );
        };
        for (k, v) in map {
            let Some(s) = v.as_str() else {
                return err_env(
                    cat,
                    loc,
                    STEP,
                    GuardrailError::invalid_argument(
                        "transport_options",
                        "transport_options values must be strings",
                    ),
                );
            };
            transport_options.insert(k.clone(), s.to_string());
        }
    }

    let explicit_dp = obj
        .opt_str("dialer_proxy")
        .ok()
        .flatten()
        .or_else(|| obj.opt_str("dialer-proxy").ok().flatten());
    if obj.get("dialer_proxy").is_some() || obj.get("dialer-proxy").is_some() {
        transport_options.remove("dialer-proxy");
        match explicit_dp
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        {
            Some(dp) => {
                transport_options.insert("dialer_proxy".to_string(), dp);
            }
            None => {
                transport_options.remove("dialer_proxy");
            }
        }
    }

    let mut node = OutboundNode::new(
        name,
        protocol,
        server,
        port,
        credential_ref,
        transport_options,
    );
    node.group = group;

    let reason = crate::handlers_util::param_str(p, "reason").unwrap_or("nodes.upsert");
    match rt
        .cp
        .upsert_single_node_with_context(&actor, node, true, reason, &ctx)
        .await
    {
        Ok((sv, view, total_nodes)) => {
            let dialer_proxy = view.transport_options.get("dialer_proxy").cloned();
            ok_connected(
                cat,
                loc,
                STEP,
                sv,
                json!({
                    "state_version": sv,
                    "node": view,
                    "dialer_proxy": dialer_proxy,
                    "total_nodes": total_nodes,
                }),
            )
        }
        Err(err) => err_env(cat, loc, STEP, err),
    }
}
