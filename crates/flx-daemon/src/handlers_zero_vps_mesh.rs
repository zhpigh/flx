//! JSON-RPC 2.0 handlers for Zero-VPS Mesh Transport & ICMP Reachability:
//! `mesh.transport_status`, `mesh.ping`, `mesh.zero_vps_start`, `mesh.zero_vps_stop`.

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use flx_core::cjson as json;
use flx_core::{GuardrailError, JsonObj};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use flx_mesh::{MeshLinkTruth, ZeroVpsTransportTier};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{RPC_META_KEYS, ok_connected};
use crate::handlers_wave18_pair::require_human_trusted;
use crate::runtime::DaemonRuntime;
use crate::zero_vps_mesh::{
    build_zero_vps_session_cfg, run_zero_vps_ping_batch, zero_vps_status_to_json,
};

pub(crate) async fn handle_zero_vps_rpc(
    op: u8,
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    match op {
        0 => handle_mesh_transport_status(rt, cat, loc, p).await,
        1 => handle_mesh_zero_vps_start(rt, cat, loc, p).await,
        2 => handle_mesh_zero_vps_stop(rt, cat, loc, p).await,
        _ => handle_mesh_ping(rt, cat, loc, p).await,
    }
}

async fn handle_mesh_transport_status(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "mesh.transport_status";
    if let Some(env) = rt.guard_trusted_read(cat, loc, STEP, p).await {
        return env;
    }
    if let Err(err) = JsonObj::from_value(p, true).and_then(|o| o.deny_unknown(&[], RPC_META_KEYS))
    {
        return err_env(cat, loc, STEP, err);
    }
    let sv = rt.state_version().await;
    let (node_id, local_v4, custom_relay) = {
        let mesh = rt.mesh.read().await;
        let snap = mesh.status_snapshot();
        let v4 = match snap.local_virtual_ip {
            IpAddr::V4(ip) => ip,
            IpAddr::V6(_) => Ipv4Addr::new(100, 64, 1, 1),
        };
        (snap.local_node_id, v4, snap.custom_relay_url)
    };
    let status = rt
        .zero_vps_mesh
        .status_json(&node_id, local_v4, custom_relay)
        .await;
    ok_connected(
        cat,
        loc,
        STEP,
        sv,
        json!({
            "state_version": sv,
            "transport": status,
        }),
    )
}

const ZERO_VPS_START_KEYS: &[&str] = &[
    "circle_secret",
    "node_id",
    "virtual_ip",
    "relay_url",
    "relay_urls",
    "stun_servers",
    "disable_stun",
    "failover_timeout_ms",
    "enable_ipv6",
];

const ZERO_VPS_PING_KEYS: &[&str] = &[
    "target",
    "count",
    "timeout_ms",
    "interval_ms",
    "wait_peer_ms",
    "circle_secret",
    "node_id",
    "virtual_ip",
    "relay_url",
    "relay_urls",
    "stun_servers",
    "disable_stun",
    "failover_timeout_ms",
    "enable_ipv6",
];

fn opt_clamped_u64(obj: &JsonObj<'_>, key: &str, default: u64, lo: u64, hi: u64) -> u64 {
    obj.opt_u64(key)
        .ok()
        .flatten()
        .unwrap_or(default)
        .clamp(lo, hi)
}

async fn handle_mesh_zero_vps_start(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "mesh.zero_vps_start";
    let (actor, ctx) = match require_human_trusted(rt, STEP, p).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let obj = match JsonObj::from_value(p, true) {
        Ok(o) => o,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    if let Err(err) = obj.deny_unknown(ZERO_VPS_START_KEYS, RPC_META_KEYS) {
        return err_env(cat, loc, STEP, err);
    }

    let cfg = match build_zero_vps_session_cfg(rt, &obj).await {
        Ok(c) => c,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let status = match rt.zero_vps_mesh.start_session(cfg).await {
        Ok(s) => s,
        Err(e) => {
            return err_env(
                cat,
                loc,
                STEP,
                GuardrailError::invalid_argument("zero_vps_start", &e.to_string()),
            );
        }
    };
    let detail = format!(
        "node={},relay={}",
        status.node_id, status.serverless_relay_provider
    );
    match rt
        .audit_mutation(&actor, "mesh_zero_vps_start", STEP, detail, &ctx)
        .await
    {
        Ok(sv) => ok_connected(
            cat,
            loc,
            STEP,
            sv,
            json!({ "state_version": sv, "transport": zero_vps_status_to_json(&status) }),
        ),
        Err(err) => err_env(cat, loc, STEP, err),
    }
}

async fn handle_mesh_zero_vps_stop(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "mesh.zero_vps_stop";
    let (actor, ctx) = match require_human_trusted(rt, STEP, p).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    if let Err(err) = JsonObj::from_value(p, true).and_then(|o| o.deny_unknown(&[], RPC_META_KEYS))
    {
        return err_env(cat, loc, STEP, err);
    }
    let stopped = rt.zero_vps_mesh.stop_session().await;
    match rt
        .audit_mutation(
            &actor,
            "mesh_zero_vps_stop",
            STEP,
            format!("stopped={stopped}"),
            &ctx,
        )
        .await
    {
        Ok(sv) => ok_connected(
            cat,
            loc,
            STEP,
            sv,
            json!({ "state_version": sv, "stopped": stopped }),
        ),
        Err(err) => err_env(cat, loc, STEP, err),
    }
}

async fn handle_mesh_ping(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "mesh.ping";
    if let Some(env) = rt.guard_trusted_read(cat, loc, STEP, p).await {
        return env;
    }
    let obj = match JsonObj::from_value(p, false) {
        Ok(o) => o,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    if let Err(err) = obj.deny_unknown(ZERO_VPS_PING_KEYS, RPC_META_KEYS) {
        return err_env(cat, loc, STEP, err);
    }
    let target = match obj.req_str("target") {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let count = opt_clamped_u64(&obj, "count", 4, 1, 20) as u16;
    let timeout_ms = opt_clamped_u64(&obj, "timeout_ms", 3000, 200, 15_000);
    let interval_ms = opt_clamped_u64(&obj, "interval_ms", 150, 0, 2000);
    let wait_peer_ms = opt_clamped_u64(&obj, "wait_peer_ms", 5000, 200, 15_000);

    let need_start = rt.zero_vps_mesh.active_session().await.is_none()
        || obj.opt_str("circle_secret").ok().flatten().is_some();
    if need_start {
        let cfg = match build_zero_vps_session_cfg(rt, &obj).await {
            Ok(c) => c,
            Err(err) => return err_env(cat, loc, STEP, err),
        };
        if let Err(e) = rt.zero_vps_mesh.start_session(cfg).await {
            return err_env(
                cat,
                loc,
                STEP,
                GuardrailError::invalid_argument("zero_vps", &e.to_string()),
            );
        }
    }
    let Some(session) = rt.zero_vps_mesh.active_session().await else {
        return err_env(
            cat,
            loc,
            STEP,
            GuardrailError::invalid_argument("zero_vps", "zero-vps mesh session not active"),
        );
    };

    if let Err(e) = session
        .wait_for_peer(&target, Duration::from_millis(wait_peer_ms))
        .await
    {
        return err_env(
            cat,
            loc,
            STEP,
            GuardrailError::not_found(&format!("{target}: {e}")),
        );
    }

    let mut batch =
        run_zero_vps_ping_batch(&session, &target, count, timeout_ms, interval_ms).await;
    if let Some(tier) = batch.last_tier {
        let truth = match tier {
            ZeroVpsTransportTier::ServerlessE2eRelay => MeshLinkTruth::RelayedVerified,
            _ => MeshLinkTruth::DirectVerified,
        };
        let _ = rt
            .mesh
            .write()
            .await
            .set_peer_truth(&batch.peer_node_id, truth, batch.avg_rtt_ms);
    }

    let sv = rt.state_version().await;
    if let Some(obj) = batch.facts.as_object_mut() {
        obj.insert("state_version".to_string(), Value::from(sv));
    }
    ok_connected(cat, loc, STEP, sv, batch.facts)
}
