//! Wave 46 `sovereign.brain.v1` L1 Daemon RPC router, shared `BrainRuntimeState`,
//! and compact unified read/write handlers for all 6 `brain.*` endpoints.

#[path = "handlers_wave46_brain_lease.rs"]
mod lease_rpc;

use std::future::Future;
use std::pin::Pin;
use std::time::Instant;

use flx_core::cjson as json;
use flx_core::{
    BrainLeaseManager, BrainModelRouter, BrainSyncStore, GuardrailError, JsonObj,
    is_valid_identifier_slug,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use flx_mesh::{OriSyncChannel, OriSyncKey};
use serde_json::Value;
use tokio::sync::RwLock;
use zeroize::Zeroize;

use crate::handlers::err_env;
use crate::handlers_util::ok_connected;
use crate::handlers_wave8::now_unix_ms;
use crate::handlers_wave18_pair::require_human_trusted;
use crate::handlers_wave31_circle_group::dto::{audit_and_ok, check_trusted_read};
use crate::runtime::DaemonRuntime;

use self::lease_rpc::{
    brain_err_env, parse_lease_issue_params, parse_lease_verify_params, parse_route_query,
};

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

const RPC_META_KEYS: &[&str] = &[
    "actor_kind",
    "actor_id",
    "client_plane",
    "qos_class",
    "trust",
    "locale",
];

#[inline(never)]
pub(crate) fn parse_brain_obj<'a>(
    p: &'a Value,
    allow_null: bool,
    allowed: &[&str],
) -> Result<JsonObj<'a>, GuardrailError> {
    let obj = JsonObj::from_value(p, allow_null)?;
    obj.deny_unknown(allowed, RPC_META_KEYS)?;
    Ok(obj)
}

#[derive(Debug)]
pub struct BrainRuntimeInner {
    pub sync: BrainSyncStore,
    pub leases: BrainLeaseManager,
    pub ori_channel: OriSyncChannel,
    pub ori_crdt_epoch: u64,
}

#[derive(Debug)]
pub struct BrainRuntimeState {
    pub inner: RwLock<BrainRuntimeInner>,
}

impl Default for BrainRuntimeState {
    fn default() -> Self {
        let mut master = [0u8; 32];
        if getrandom::fill(&mut master).is_err() {
            panic!("getrandom CSPRNG failed");
        }
        let Ok(sync) = BrainSyncStore::new("human:owner", "local-host", &master, now_unix_ms())
        else {
            panic!("valid default BrainSyncStore");
        };
        let ori_key = OriSyncKey::from_master_secret(&master);
        master.zeroize();
        let Ok(ori_channel) = OriSyncChannel::new("human:owner", ori_key, 1) else {
            panic!("valid default OriSyncChannel");
        };
        Self {
            inner: RwLock::new(BrainRuntimeInner {
                sync,
                leases: BrainLeaseManager::new(),
                ori_channel,
                ori_crdt_epoch: 1,
            }),
        }
    }
}

/// Dispatch all 6 Wave 46 `brain.*` RPC methods via just 2 compact async state machines
/// (one trusted-read, one human-only audited write).
pub(crate) fn try_route_wave46_rpc<'a>(
    rt: &'a DaemonRuntime,
    cat: &'a LocaleCatalog,
    loc: &'a str,
    method: &str,
    p: &'a Value,
) -> Option<BoxRpcFuture<'a>> {
    match method {
        "brain.route_model" | "brain.lease.verify" | "brain.sync.status" => {
            let (step, op) = match method {
                "brain.route_model" => ("brain.route_model", 0),
                "brain.lease.verify" => ("brain.lease.verify", 1),
                _ => ("brain.sync.status", 2),
            };
            Some(Box::pin(handle_brain_read(rt, cat, loc, step, op, p)))
        }
        "brain.lease.issue" | "brain.lease.revoke" | "brain.device.revoke" => {
            let (step, audit, op) = match method {
                "brain.lease.issue" => ("brain.lease.issue", "brain_lease_issue", 0),
                "brain.lease.revoke" => ("brain.lease.revoke", "brain_lease_revoke", 1),
                _ => ("brain.device.revoke", "brain_device_revoke", 2),
            };
            Some(Box::pin(handle_brain_write(
                rt, cat, loc, step, audit, op, p,
            )))
        }
        _ => None,
    }
}

async fn handle_brain_read(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    step: &'static str,
    op: u8,
    p: &Value,
) -> ResponseEnvelope {
    if let Some(env) = check_trusted_read(rt, cat, loc, step, p).await {
        return env;
    }
    let cp_status = rt.cp.status().await;
    let sv = cp_status.state_version;
    let facts = match op {
        0 => {
            let query = match parse_route_query(p) {
                Ok(q) => q,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let nodes = rt.cp.list_nodes().await;
            let groups = rt.wave31.groups.read().await;
            match BrainModelRouter::evaluate_at(
                &query,
                &groups,
                &rt.adaptive_scorer,
                &rt.protocol_ladder,
                &nodes,
                Some(cp_status.selected_outbound.as_str()),
                Instant::now(),
            ) {
                Ok(dec) => json!({ "state_version": sv, "decision": dec.to_json() }),
                Err(err) => return brain_err_env(cat, loc, step, err),
            }
        }
        1 => {
            let (token, req) = match parse_lease_verify_params(p) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let mut g = rt.brain.inner.write().await;
            let BrainRuntimeInner { sync, leases, .. } = &mut *g;
            match leases.verify_and_consume_at(&token, &req, sync, now_unix_ms()) {
                Ok(o) => json!({ "state_version": sv, "verification": o.to_json() }),
                Err(err) => return brain_err_env(cat, loc, step, err),
            }
        }
        _ => {
            if let Err(err) = parse_brain_obj(p, true, &[]) {
                return err_env(cat, loc, step, err);
            }
            let g = rt.brain.inner.read().await;
            let (active_leases, revoked_leases) = g.leases.counts();
            let st = g.ori_channel.stats();
            json!({
                "state_version": sv,
                "sync": g.sync.status_view().to_json(),
                "active_leases": active_leases,
                "revoked_leases": revoked_leases,
                "ori_crdt_epoch": g.ori_crdt_epoch,
                "ori_crdt_stats": json!({
                    "frames_sealed": st.frames_sealed,
                    "frames_opened": st.frames_opened,
                    "replays_rejected": st.replays_rejected,
                    "stale_epochs_rejected": st.stale_epochs_rejected,
                }),
            })
        }
    };
    ok_connected(cat, loc, step, sv, facts)
}

#[inline(never)]
fn kv_detail(prefix: &str, val: &str) -> String {
    let mut s = String::with_capacity(prefix.len() + val.len());
    s.push_str(prefix);
    s.push_str(val);
    s
}

#[inline(never)]
fn parse_lease_revoke_params(p: &Value) -> Result<(String, String), GuardrailError> {
    let o = parse_brain_obj(p, false, &["lease_id", "reason"])?;
    let lease_id = o.req_str("lease_id")?;
    let reason = o
        .opt_str("reason")?
        .unwrap_or_else(|| "manual_revoke".to_string());
    Ok((lease_id, reason))
}

#[inline(never)]
fn parse_device_revoke_params(
    p: &Value,
) -> Result<(String, String, Option<String>), GuardrailError> {
    let o = parse_brain_obj(p, false, &["device_id", "reason", "circle_id"])?;
    let cid = o.opt_str("circle_id")?;
    if let Some(ref c) = cid
        && !is_valid_identifier_slug(c)
    {
        return Err(GuardrailError::invalid_argument("circle_id", "invalid"));
    }
    let device_id = o.req_str("device_id")?;
    let reason = o
        .opt_str("reason")?
        .unwrap_or_else(|| "lost_device_revoke".to_string());
    Ok((device_id, reason, cid))
}

#[allow(clippy::too_many_arguments)]
async fn handle_brain_write(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    step: &'static str,
    audit_action: &'static str,
    op: u8,
    p: &Value,
) -> ResponseEnvelope {
    let (actor, ctx) = match require_human_trusted(rt, step, p).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let (detail, facts) = match op {
        0 => {
            let spec = match parse_lease_issue_params(p) {
                Ok(s) => s,
                Err(err) => return err_env(cat, loc, step, err),
            };
            if let Some(ref cid) = spec.circle_id
                && rt.wave31.circles.read().await.get_circle(cid).is_none()
            {
                return err_env(cat, loc, step, GuardrailError::not_found(cid));
            }
            let mut g = rt.brain.inner.write().await;
            let BrainRuntimeInner { sync, leases, .. } = &mut *g;
            let issued = match leases.issue_lease_at(spec, &actor, sync, now_unix_ms()) {
                Ok(out) => out,
                Err(err) => return brain_err_env(cat, loc, step, err),
            };
            (
                kv_detail("lease_id=", &issued.lease.lease_id),
                json!({ "lease": issued.lease.to_json(), "token": issued.token.as_str() }),
            )
        }
        1 => {
            let (lease_id, reason) = match parse_lease_revoke_params(p) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let mut g = rt.brain.inner.write().await;
            let view = match g
                .leases
                .revoke_lease(&lease_id, &reason, &actor, now_unix_ms())
            {
                Ok(v) => v,
                Err(err) => return brain_err_env(cat, loc, step, err),
            };
            (
                kv_detail("lease_id=", &view.lease_id),
                json!({ "lease": view.to_json() }),
            )
        }
        _ => {
            let (device_id, reason, circle_id) = match parse_device_revoke_params(p) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let (receipt, revoked_lease_ids, ori_crdt_epoch) = {
                let mut g = rt.brain.inner.write().await;
                let receipt = match g.sync.revoke_device(&device_id, &reason, &actor) {
                    Ok(r) => r,
                    Err(err) => return brain_err_env(cat, loc, step, err),
                };
                let mut all_revoked = Vec::with_capacity(1 + receipt.cascaded_wearables.len());
                all_revoked.push(receipt.device_id.clone());
                for w in &receipt.cascaded_wearables {
                    all_revoked.push(w.clone());
                }
                let revoked_leases =
                    g.leases
                        .revoke_leases_for_devices(&all_revoked, &reason, now_unix_ms());
                let new_ori_epoch = g.ori_channel.rotate_epoch();
                g.ori_crdt_epoch = new_ori_epoch;
                (receipt, revoked_leases, new_ori_epoch)
            };
            if let Some(ref cid) = circle_id {
                let _ = rt
                    .wave31
                    .circles
                    .write()
                    .await
                    .disconnect_peer(cid, &device_id, &actor);
            }
            let _ = rt.sync_pipe.revoke_peer(&receipt.device_id).await;
            let _ = rt.transfer_pipe.revoke_peer(&receipt.device_id).await;
            let _ = rt.stream_pipe.revoke_peer(&receipt.device_id).await;
            {
                let mut mp = rt.wave31.mesh_path.write().await;
                mp.revoke_peer(&receipt.device_id);
                for w in &receipt.cascaded_wearables {
                    mp.revoke_peer(w);
                }
            }
            for w in &receipt.cascaded_wearables {
                let _ = rt.sync_pipe.revoke_peer(w).await;
                let _ = rt.transfer_pipe.revoke_peer(w).await;
                let _ = rt.stream_pipe.revoke_peer(w).await;
            }
            {
                let circles = rt.wave31.circles.read().await;
                let mut fo = rt.wave31.exit_failover.write().await;
                for c in circles.list_circles() {
                    let _ = fo.revoke_exit_node(&c.circle_id, &receipt.device_id, &actor);
                    for w in &receipt.cascaded_wearables {
                        let _ = fo.revoke_exit_node(&c.circle_id, w, &actor);
                    }
                }
            }
            (
                kv_detail("device_id=", &receipt.device_id),
                json!({
                    "receipt": receipt.to_json(),
                    "revoked_lease_ids": revoked_lease_ids,
                    "ori_crdt_epoch": ori_crdt_epoch,
                }),
            )
        }
    };
    audit_and_ok(
        rt,
        cat,
        loc,
        &actor,
        &ctx,
        audit_action,
        step,
        detail,
        facts,
    )
    .await
}
