//! Wave 81A real UDP Relay->Direct auto-upgrade RPC handlers:
//! `mesh.path_status` and `mesh.path_probe`.
//!
//! Enforces `0600` UDS auth, strict `deny_unknown`, fail-closed `untrusted_external` rejection,
//! per-circle hard isolation, peer revocation blocking, full SSRF protection (loopback permitted
//! ONLY under explicit `DaemonRuntime::allow_loopback_sub_fetch()` test mode), and zero locks
//! held across async UDP I/O.

use std::future::Future;
use std::pin::Pin;

use flx_core::cjson as json;
use flx_core::{GuardrailError, jval};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use flx_mesh::{CircleView, MeshLinkTruth, PERSONAL_CIRCLE_ID, PathTier};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::ok_connected;
use crate::handlers_wave8::now_unix_ms;
use crate::handlers_wave31_circle_group::dto::check_trusted_read;
use crate::handlers_wave81_mesh_path_state::{
    PeerPathRecord, ProbeStateUpdate, find_peer_circle, mesh_upgrade_session_id,
    parse_probe_params, parse_status_params, path_tier_label,
};
use crate::handlers_wave81_mesh_probe::{
    execute_udp_upgrade_probe, resolve_and_validate_udp_target,
};
use crate::runtime::DaemonRuntime;
use crate::sync_pipe::rpc_parse::validate_actor_kind;

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

/// Dispatch Wave 81A `mesh.path_status` and `mesh.path_probe` RPCs.
pub(crate) fn try_route_wave81_mesh_path_rpc<'a>(
    rt: &'a DaemonRuntime,
    cat: &'a LocaleCatalog,
    loc: &'a str,
    method: &str,
    p: &'a Value,
) -> Option<BoxRpcFuture<'a>> {
    match method {
        "mesh.path_status" => Some(Box::pin(handle_mesh_path_status(rt, cat, loc, p))),
        "mesh.path_probe" => Some(Box::pin(handle_mesh_path_probe(rt, cat, loc, p))),
        _ => crate::handlers_wave83_l1::try_route_wave83_l1_rpc(rt, cat, loc, method, p),
    }
}

async fn is_any_revoked(rt: &DaemonRuntime, peer_id: &str) -> bool {
    rt.wave31.mesh_path.read().await.is_peer_revoked(peer_id)
        || rt.sync_pipe.is_peer_revoked(peer_id).await
        || rt.stream_pipe.is_peer_revoked(peer_id).await
}

async fn exit_failover_summary(rt: &DaemonRuntime, circle: &CircleView) -> Value {
    let fo = rt.wave31.exit_failover.read().await;
    let selected = fo.active_exit_for(&circle.circle_id).map(String::from);
    let events: Vec<_> = fo
        .failover_events()
        .into_iter()
        .filter(|e| e.circle_id == circle.circle_id)
        .collect();
    let latest = events.last().cloned();
    json!({
        "circle_id": circle.circle_id,
        "circle_isolated": true,
        "vpn_share_mode": circle.vpn_share_policy.mode_str(),
        "selected_exit_peer_id": selected,
        "recent_failover_count": events.len(),
        "latest_failover_event": jval(&latest),
    })
}

async fn guard_mesh_read(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    step: &'static str,
    p: &Value,
) -> Option<ResponseEnvelope> {
    if let Err(err) = validate_actor_kind(p) {
        return Some(err_env(cat, loc, step, err));
    }
    check_trusted_read(rt, cat, loc, step, p).await
}

async fn handle_mesh_path_status(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "mesh.path_status";
    if let Some(env) = guard_mesh_read(rt, cat, loc, STEP, p).await {
        return env;
    }
    let params = match parse_status_params(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    if let Some(ref pid) = params.peer_id
        && is_any_revoked(rt, pid).await
    {
        return err_env(
            cat,
            loc,
            STEP,
            GuardrailError::unauthorized(STEP, "peer is revoked"),
        );
    }

    let circles_snap = rt.wave31.circles.read().await.list_circles();
    let sv = rt.cp.status().await.state_version;

    if let Some(pid) = params.peer_id {
        let target_circle = match find_peer_circle(&circles_snap, params.circle_id.as_deref(), &pid)
        {
            Ok(c) => c,
            Err(err) => return err_env(cat, loc, STEP, err),
        };
        let rec = rt
            .wave31
            .mesh_path
            .read()
            .await
            .get_or_default(&target_circle.circle_id, &pid);
        let exit_summary = exit_failover_summary(rt, &target_circle).await;
        return ok_connected(
            cat,
            loc,
            STEP,
            sv,
            json!({
                "state_version": sv,
                "circle_id": target_circle.circle_id,
                "circle_isolated": true,
                "peer_id": rec.peer_id,
                "active_path": rec.active_path,
                "path_tier": rec.path_tier,
                "rtt_ms": rec.rtt_ms,
                "p50_rtt_ms": rec.p50_rtt_ms,
                "p99_rtt_ms": rec.p99_rtt_ms,
                "upgrade_count": rec.upgrade_count,
                "fallback_count": rec.fallback_count,
                "control_frames_delivered": rec.control_frames_delivered,
                "zero_control_loss": rec.zero_control_loss,
                "last_switch_ms": rec.last_switch_ms,
                "count": 1,
                "peers": [jval(&rec)],
                "exit_failover": exit_summary,
            }),
        );
    }

    let selected_circles: Vec<CircleView> = match params.circle_id.as_deref() {
        Some(cid) => match circles_snap.into_iter().find(|c| c.circle_id == cid) {
            None => return err_env(cat, loc, STEP, GuardrailError::not_found(cid)),
            Some(c) if !c.enabled => {
                return err_env(
                    cat,
                    loc,
                    STEP,
                    GuardrailError::invalid_argument("circle_id", "circle is disabled"),
                );
            }
            Some(c) => vec![c],
        },
        None => circles_snap.into_iter().filter(|c| c.enabled).collect(),
    };

    let mut peers: Vec<PeerPathRecord> = Vec::new();
    let mut circle_exits = Vec::with_capacity(selected_circles.len());
    for circle in &selected_circles {
        circle_exits.push(exit_failover_summary(rt, circle).await);
        for cp in &circle.peers {
            if is_any_revoked(rt, &cp.peer_id).await {
                continue;
            }
            let rec = rt
                .wave31
                .mesh_path
                .read()
                .await
                .get_or_default(&circle.circle_id, &cp.peer_id);
            peers.push(rec);
        }
    }
    let primary_cid = params.circle_id.as_deref().unwrap_or(PERSONAL_CIRCLE_ID);
    let primary_exit = selected_circles
        .iter()
        .position(|c| c.circle_id == primary_cid)
        .and_then(|idx| circle_exits.get(idx).cloned())
        .or_else(|| circle_exits.first().cloned())
        .unwrap_or(Value::Null);

    ok_connected(
        cat,
        loc,
        STEP,
        sv,
        json!({
            "state_version": sv,
            "circle_id": params.circle_id,
            "circle_isolated": true,
            "count": peers.len(),
            "peers": jval(&peers),
            "exit_failover": primary_exit,
            "circle_exits": circle_exits,
        }),
    )
}

async fn resolve_direct_endpoint(
    rt: &DaemonRuntime,
    peer_id: &str,
    explicit: Option<String>,
) -> Result<String, GuardrailError> {
    if let Some(raw) = explicit {
        return Ok(raw);
    }
    rt.mesh
        .read()
        .await
        .list_peers()
        .into_iter()
        .find(|m| m.identity.node_id == peer_id)
        .and_then(|m| m.endpoints.first().copied())
        .map(|sa| sa.to_string())
        .ok_or_else(|| {
            GuardrailError::invalid_argument(
                "direct_addr",
                "direct_addr is required when peer has no registered endpoint",
            )
        })
}

async fn handle_mesh_path_probe(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "mesh.path_probe";
    if let Some(env) = guard_mesh_read(rt, cat, loc, STEP, p).await {
        return env;
    }
    let params = match parse_probe_params(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    if is_any_revoked(rt, &params.peer_id).await {
        return err_env(
            cat,
            loc,
            STEP,
            GuardrailError::unauthorized(STEP, "peer is revoked"),
        );
    }

    let circle = match rt.wave31.circles.read().await.get_circle(&params.circle_id) {
        None => return err_env(cat, loc, STEP, GuardrailError::not_found(&params.circle_id)),
        Some(c) if !c.enabled => {
            return err_env(
                cat,
                loc,
                STEP,
                GuardrailError::invalid_argument("circle_id", "circle is disabled"),
            );
        }
        Some(c) => match c.peers.iter().find(|cp| cp.peer_id == params.peer_id) {
            None => return err_env(cat, loc, STEP, GuardrailError::not_found(&params.peer_id)),
            Some(cp) if !cp.online => {
                return err_env(
                    cat,
                    loc,
                    STEP,
                    GuardrailError::conflict("target peer is offline"),
                );
            }
            Some(_) => c,
        },
    };

    let direct_str = match resolve_direct_endpoint(rt, &params.peer_id, params.direct_addr).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let direct_sa = match resolve_and_validate_udp_target(rt, "direct_addr", &direct_str).await {
        Ok(sa) => sa,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let relay_sa = match params.relay_addr {
        Some(raw) => match resolve_and_validate_udp_target(rt, "relay_addr", &raw).await {
            Ok(sa) => Some(sa),
            Err(err) => return err_env(cat, loc, STEP, err),
        },
        None => None,
    };

    let prev_path = rt.wave31.mesh_path.write().await.mark_probing(
        &params.circle_id,
        &params.peer_id,
        now_unix_ms(),
    );
    let prev_tier = if prev_path == "direct" {
        PathTier::LanDirect
    } else {
        PathTier::RelayFallback
    };

    let session_id = mesh_upgrade_session_id(&params.circle_id, &params.peer_id);
    let outcome = match execute_udp_upgrade_probe(
        session_id,
        direct_sa,
        relay_sa,
        params.probe_rounds,
        prev_tier,
    )
    .await
    {
        Ok(o) => o,
        Err(err) => return err_env(cat, loc, STEP, err),
    };

    let next_path = path_tier_label(outcome.active_tier);
    let upgraded = next_path == "direct" && (prev_path != "direct" || outcome.promotions > 0);
    let fallback_occurred =
        next_path == "relay" && (prev_path == "direct" || outcome.fallbacks > 0);
    let rec = rt
        .wave31
        .mesh_path
        .write()
        .await
        .apply_probe_update(ProbeStateUpdate {
            circle_id: params.circle_id.clone(),
            peer_id: params.peer_id.clone(),
            active_tier: outcome.active_tier,
            p50_rtt_ms: outcome.p50_rtt_ms,
            p99_rtt_ms: outcome.p99_rtt_ms,
            promotions_delta: outcome.promotions.max(u64::from(upgraded)),
            fallbacks_delta: outcome.fallbacks.max(u64::from(fallback_occurred)),
            control_delivered_delta: outcome.control_delivered,
            zero_control_loss: outcome.zero_control_loss,
            switched: upgraded || fallback_occurred,
            now_ms: now_unix_ms(),
        });
    let truth = if next_path == "direct" {
        MeshLinkTruth::DirectVerified
    } else if outcome.probes_succeeded > 0 {
        MeshLinkTruth::RelayedVerified
    } else {
        MeshLinkTruth::Degraded
    };
    rt.mesh
        .write()
        .await
        .set_peer_truth(&params.peer_id, truth, outcome.p50_rtt_ms);

    let exit_summary = exit_failover_summary(rt, &circle).await;
    let sv = rt.cp.status().await.state_version;
    ok_connected(
        cat,
        loc,
        STEP,
        sv,
        json!({
            "state_version": sv,
            "circle_id": params.circle_id,
            "circle_isolated": true,
            "peer_id": params.peer_id,
            "previous_path": prev_path,
            "active_path": rec.active_path,
            "path_tier": rec.path_tier,
            "direct_addr": direct_sa.to_string(),
            "relay_addr": relay_sa.map(|s| s.to_string()),
            "probe_rounds": params.probe_rounds,
            "probes_sent": outcome.probes_sent,
            "probes_succeeded": outcome.probes_succeeded,
            "probes_failed": outcome.probes_failed,
            "loss_rate_bps": outcome.loss_rate_bps,
            "rtt_ms": rec.rtt_ms,
            "p50_rtt_ms": outcome.p50_rtt_ms,
            "p99_rtt_ms": outcome.p99_rtt_ms,
            "p50_rtt_us": outcome.p50_rtt_us,
            "p99_rtt_us": outcome.p99_rtt_us,
            "upgraded": upgraded,
            "fallback_occurred": fallback_occurred,
            "upgrade_count": rec.upgrade_count,
            "fallback_count": rec.fallback_count,
            "control_frames_delivered": rec.control_frames_delivered,
            "zero_control_loss": outcome.zero_control_loss,
            "last_switch_ms": rec.last_switch_ms,
            "exit_failover": exit_summary,
        }),
    )
}
