//! JSON-RPC 2.0 handlers for real UDP LAN nearby device discovery & deterministic 6-digit SAS:
//! - `mesh.nearby_discover`: starts/reuses `NearbyDiscoveryService`, emits encrypted LAN beacon
//!   (multicast `239.255.70.76:41642` + broadcast fallback + optional explicit targets), filters
//!   self, enriches each discovered peer with `trusted` + deterministic 6-digit `sas_code`.
//! - `mesh.sas_code`: derives deterministic 6-digit SAS (`NNN NNN`) from local + peer public keys
//!   and returns current pairing confirmation state (`trusted` | `pending_approval` | `awaiting_confirm`).

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use flx_core::cjson as json;
use flx_core::{GuardrailError, JsonObj};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use flx_mesh::{
    LocalNearbyIdentity, NEARBY_DISCOVERY_UDP_PORT, NEARBY_MULTICAST_GROUP_V4,
    NearbyDiscoveryService, compute_pubkey_fingerprint, current_nearby_os_type, decode_hex,
    derive_sas_code_hex,
};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{RPC_META_KEYS, ok_connected};
use crate::runtime::DaemonRuntime;

const NEARBY_DISCOVER_KEYS: &[&str] = &["scan_ms", "bind_addr", "targets", "include_trusted"];
const SAS_CODE_KEYS: &[&str] = &["peer_pubkey_hex", "peer_id", "local_pubkey_hex"];

pub(crate) async fn handle_nearby_rpc(
    is_sas: bool,
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = if is_sas {
        "mesh.sas_code"
    } else {
        "mesh.nearby_discover"
    };
    if let Some(env) = rt.guard_trusted_read(cat, loc, step, p).await {
        return env;
    }
    let res = if is_sas {
        run_mesh_sas_code(rt, p).await
    } else {
        run_mesh_nearby_discover(rt, p).await
    };
    match res {
        Ok((sv, facts)) => ok_connected(cat, loc, step, sv, facts),
        Err(err) => err_env(cat, loc, step, err),
    }
}

fn parse_targets(obj: &JsonObj<'_>) -> Result<Vec<SocketAddr>, GuardrailError> {
    let Some(raw_list) = obj.opt_str_vec("targets")? else {
        return Ok(Vec::new());
    };
    let mut out = Vec::with_capacity(raw_list.len().min(16));
    for raw in raw_list.into_iter().take(16) {
        out.push(
            raw.parse::<SocketAddr>()
                .map_err(|_| GuardrailError::invalid_argument("targets", "ip:port required"))?,
        );
    }
    Ok(out)
}

async fn ensure_nearby_service(
    rt: &DaemonRuntime,
    requested_bind: Option<SocketAddr>,
    local_ident: LocalNearbyIdentity,
) -> Result<SocketAddr, GuardrailError> {
    let mut guard = rt.nearby.lock().await;
    if let Some(svc) = guard.as_ref() {
        svc.update_device_name(&local_ident.device_name);
        return Ok(svc.local_udp_addr);
    }
    let binds: [Option<SocketAddr>; 2] = match requested_bind {
        Some(bind) => [Some(bind), None],
        None => [
            Some(SocketAddr::new(
                IpAddr::V4(Ipv4Addr::UNSPECIFIED),
                NEARBY_DISCOVERY_UDP_PORT,
            )),
            Some(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)),
        ],
    };
    let mut last_err = String::new();
    for bind in binds.into_iter().flatten() {
        let mcast = (!bind.ip().is_loopback()).then_some(NEARBY_MULTICAST_GROUP_V4);
        match NearbyDiscoveryService::start(bind, mcast, local_ident.clone()).await {
            Ok(svc) => {
                let addr = svc.local_udp_addr;
                *guard = Some(svc);
                return Ok(addr);
            }
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(GuardrailError::invalid_argument("bind_addr", &last_err))
}

async fn run_mesh_nearby_discover(
    rt: &DaemonRuntime,
    p: &Value,
) -> Result<(u64, Value), GuardrailError> {
    let obj = JsonObj::from_value(p, true)?;
    obj.deny_unknown(NEARBY_DISCOVER_KEYS, RPC_META_KEYS)?;
    let scan_ms = obj
        .opt_u64("scan_ms")
        .ok()
        .flatten()
        .unwrap_or(280)
        .clamp(20, 3_000);
    let include_trusted = obj
        .opt_bool("include_trusted")
        .ok()
        .flatten()
        .unwrap_or(true);
    let bind_addr = match obj.opt_str("bind_addr")? {
        Some(raw) => Some(
            raw.parse::<SocketAddr>()
                .map_err(|_| GuardrailError::invalid_argument("bind_addr", "must be ip:port"))?,
        ),
        None => None,
    };
    let targets = parse_targets(&obj)?;

    let (local_ident, trusted_keys) = {
        let mesh = rt.mesh.read().await;
        let ident = mesh.identity();
        let snap = mesh.status_snapshot();
        let dev_name = if snap.self_device_name.trim().is_empty() {
            snap.local_node_id.clone()
        } else {
            snap.self_device_name.clone()
        };
        let mut keys = Vec::new();
        for peer in mesh.sovereign.list_trusted() {
            keys.push(peer.peer_id);
            keys.push(peer.pubkey_fingerprint);
        }
        for peer in mesh.list_peers() {
            keys.push(peer.identity.node_id);
            keys.push(peer.identity.pubkey_fingerprint);
        }
        (
            LocalNearbyIdentity {
                node_id: ident.node_id().to_string(),
                device_name: dev_name,
                os_type: current_nearby_os_type().to_string(),
                pubkey_hex: ident.pubkey_hex().to_string(),
                pubkey_fingerprint: ident.pubkey_fingerprint().to_string(),
                listen_port: 0,
            },
            keys,
        )
    };

    let listen_addr = ensure_nearby_service(rt, bind_addr, local_ident.clone()).await?;
    let discovered = {
        let guard = rt.nearby.lock().await;
        let svc = guard
            .as_ref()
            .ok_or_else(|| GuardrailError::invalid_argument("nearby", "unavailable"))?;
        svc.discover_once(Duration::from_millis(scan_ms), &targets, &trusted_keys)
            .await
            .map_err(|e| GuardrailError::invalid_argument("nearby", &e.to_string()))?
    };

    let devices: Vec<Value> = discovered
        .into_iter()
        .filter(|d| include_trusted || !d.trusted)
        .map(|d| {
            json!({
                "node_id": d.node_id,
                "device_name": d.device_name,
                "os_type": d.os_type,
                "pubkey_hex": d.pubkey_hex,
                "pubkey_fingerprint": d.pubkey_fingerprint,
                "source_ip": d.source_ip.to_string(),
                "listen_port": d.listen_port,
                "trusted": d.trusted,
                "discovery_source": d.discovery_source,
                "sas_code": d.sas_code,
                "last_seen_unix_ms": d.last_seen_unix_ms,
            })
        })
        .collect();
    let sv = rt.state_version().await;
    Ok((
        sv,
        json!({
            "state_version": sv,
            "local_node_id": local_ident.node_id,
            "local_device_name": local_ident.device_name,
            "local_os": local_ident.os_type,
            "local_pubkey_hex": local_ident.pubkey_hex,
            "local_pubkey_fingerprint": local_ident.pubkey_fingerprint,
            "listen_addr": listen_addr.to_string(),
            "multicast_group": format!("{}:{}", NEARBY_MULTICAST_GROUP_V4, NEARBY_DISCOVERY_UDP_PORT),
            "scan_ms": scan_ms,
            "count": devices.len(),
            "devices": devices,
        }),
    ))
}

async fn run_mesh_sas_code(rt: &DaemonRuntime, p: &Value) -> Result<(u64, Value), GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(SAS_CODE_KEYS, RPC_META_KEYS)?;
    let explicit_local = obj.opt_str("local_pubkey_hex")?;
    let peer_pub_opt = obj.opt_str("peer_pubkey_hex")?;
    let peer_id_opt = obj.opt_str("peer_id")?;

    let (local_pub_hex, resolved_peer_pub, peer_trusted, pending_match) = {
        let mesh = rt.mesh.read().await;
        let local_hex = explicit_local.unwrap_or_else(|| mesh.identity().pubkey_hex().to_string());
        let trusted = mesh.sovereign.list_trusted();
        let pending = mesh.sovereign.list_pending();
        let resolved_peer = peer_pub_opt.or_else(|| {
            let pid = peer_id_opt.as_deref()?;
            trusted
                .iter()
                .find(|t| t.peer_id == pid)
                .map(|t| t.pubkey_hex.clone())
                .or_else(|| {
                    pending
                        .iter()
                        .find(|r| r.peer_id == pid || r.request_id == pid)
                        .map(|r| r.pubkey_hex.clone())
                })
                .or_else(|| pid.strip_prefix("flx://peer/").map(str::to_string))
        });
        let is_trusted = resolved_peer.as_deref().is_some_and(|pk| {
            trusted
                .iter()
                .any(|t| t.pubkey_hex.eq_ignore_ascii_case(pk))
        });
        let is_pending = resolved_peer.as_deref().is_some_and(|pk| {
            pending
                .iter()
                .any(|r| r.pubkey_hex.eq_ignore_ascii_case(pk))
        });
        (local_hex, resolved_peer, is_trusted, is_pending)
    };

    let peer_pub_hex = resolved_peer_pub
        .ok_or_else(|| GuardrailError::invalid_argument("peer_pubkey_hex", "missing peer"))?;
    let sas_code = derive_sas_code_hex(&local_pub_hex, &peer_pub_hex)
        .map_err(|e| GuardrailError::invalid_argument("peer_pubkey_hex", &e.to_string()))?;
    let local_fp = decode_hex(local_pub_hex.trim())
        .map(|b| compute_pubkey_fingerprint(&b))
        .unwrap_or_default();
    let peer_fp = decode_hex(peer_pub_hex.trim())
        .map(|b| compute_pubkey_fingerprint(&b))
        .unwrap_or_default();
    let confirmation_state = if peer_trusted {
        "trusted"
    } else if pending_match {
        "pending_approval"
    } else {
        "awaiting_confirm"
    };

    let sv = rt.state_version().await;
    Ok((
        sv,
        json!({
            "state_version": sv,
            "sas_code": sas_code,
            "local_pubkey_fingerprint": local_fp,
            "peer_pubkey_fingerprint": peer_fp,
            "peer_trusted": peer_trusted,
            "confirmation_state": confirmation_state,
        }),
    ))
}
