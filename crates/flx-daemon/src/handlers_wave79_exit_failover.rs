//! Wave 79C per-circle hard-isolated Exit Node automatic failover RPC (`circle.exit_failover`).
//!
//! Backed by Wave 79B `flx_mesh::CircleExitFailover` and live `CircleManager` state:
//! - Enforces `0600` UDS capability token auth, strict `deny_unknown_fields`, and fail-closed
//!   `untrusted_external` rejection (`UNAUTHORIZED`).
//! - Enforces strict per-`circle_id` hard isolation (`circle_isolated: true`): an exit node in
//!   another circle (e.g. `work`) can NEVER be selected for `personal`, and revoked exit peers
//!   are permanently disqualified.

#[path = "handlers_wave79_exit_dto.rs"]
mod dto;

use flx_core::cjson as json;
use flx_core::jval;
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{invalid_arg_env, ok_connected, parse_trusted_ctx};
use crate::handlers_wave18_pair::require_human_trusted;
use crate::handlers_wave31_circle_group::dto::{audit_and_ok, check_trusted_read, map_circle_err};
use crate::runtime::DaemonRuntime;
use dto::{
    build_verdict_facts, parse_exit_failover_dto, parse_share_policy, validate_circle_arg,
    validate_peer_arg,
};

const STEP: &str = "circle.exit_failover";

pub(crate) async fn handle_circle_exit_failover(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    if let Some(env) = check_trusted_read(rt, cat, loc, STEP, p).await {
        return env;
    }
    let dto = match parse_exit_failover_dto(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    match dto.action.as_str() {
        "resolve" => {
            let circle_id = match validate_circle_arg(dto.circle_id.as_deref()) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, STEP, err),
            };
            let requester =
                match validate_peer_arg("requester_peer_id", dto.requester_peer_id.as_deref()) {
                    Ok(v) => v,
                    Err(err) => return err_env(cat, loc, STEP, err),
                };
            let (verdict, events) = {
                let circles = rt.wave31.circles.read().await;
                let mut fo = rt.wave31.exit_failover.write().await;
                let verdict = fo.resolve_or_failover(&circles, &circle_id, &requester);
                let events: Vec<_> = fo
                    .failover_events()
                    .into_iter()
                    .filter(|e| e.circle_id == circle_id)
                    .collect();
                (verdict, events)
            };
            let sv = rt.state_version().await;
            ok_connected(
                cat,
                loc,
                STEP,
                sv,
                build_verdict_facts(sv, "resolve", &verdict, &events),
            )
        }
        "register" => {
            let (actor, ctx) = match require_human_trusted(rt, STEP, p).await {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, STEP, err),
            };
            let circle_id = match validate_circle_arg(dto.circle_id.as_deref()) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, STEP, err),
            };
            let peer_id = match validate_peer_arg("peer_id", dto.peer_id.as_deref()) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, STEP, err),
            };
            let priority = dto.priority.unwrap_or(100);
            let cand = {
                let circles = rt.wave31.circles.read().await;
                let share_policy = match parse_share_policy(&dto, circles.get_circle(&circle_id)) {
                    Ok(pol) => pol,
                    Err(err) => return err_env(cat, loc, STEP, err),
                };
                let mut fo = rt.wave31.exit_failover.write().await;
                match fo.register_exit_node(
                    &circles,
                    &circle_id,
                    &peer_id,
                    share_policy,
                    priority,
                    &actor,
                ) {
                    Ok(c) => c,
                    Err(err) => return err_env(cat, loc, STEP, map_circle_err(err)),
                }
            };
            let detail = format!(
                "circle_id={},peer_id={},priority={}",
                cand.circle_id, cand.peer_id, cand.priority
            );
            audit_and_ok(
                rt,
                cat,
                loc,
                &actor,
                &ctx,
                "circle_exit_register",
                STEP,
                detail,
                json!({
                    "action": "register",
                    "circle_id": cand.circle_id,
                    "circle_isolated": true,
                    "candidate": &cand,
                }),
            )
            .await
        }
        "revoke" => {
            let (actor, ctx) = match require_human_trusted(rt, STEP, p).await {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, STEP, err),
            };
            let circle_id = match validate_circle_arg(dto.circle_id.as_deref()) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, STEP, err),
            };
            let peer_id = match validate_peer_arg("peer_id", dto.peer_id.as_deref()) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, STEP, err),
            };
            let req_peer = match dto.requester_peer_id.as_deref() {
                Some(raw) => match validate_peer_arg("requester_peer_id", Some(raw)) {
                    Ok(v) => Some(v),
                    Err(err) => return err_env(cat, loc, STEP, err),
                },
                None => None,
            };
            let (cand, verdict_opt, events) = {
                let circles = rt.wave31.circles.read().await;
                let mut fo = rt.wave31.exit_failover.write().await;
                let cand = match fo.revoke_exit_node(&circle_id, &peer_id, &actor) {
                    Ok(c) => c,
                    Err(err) => return err_env(cat, loc, STEP, map_circle_err(err)),
                };
                let verdict_opt = req_peer
                    .as_deref()
                    .map(|rq| fo.resolve_or_failover(&circles, &circle_id, rq));
                let events: Vec<_> = fo
                    .failover_events()
                    .into_iter()
                    .filter(|e| e.circle_id == circle_id)
                    .collect();
                (cand, verdict_opt, events)
            };
            let detail = format!("circle_id={},revoked_peer={}", cand.circle_id, cand.peer_id);
            let mut facts = match verdict_opt {
                Some(ref v) => build_verdict_facts(0, "revoke", v, &events),
                None => {
                    json!({ "action": "revoke", "circle_id": cand.circle_id, "circle_isolated": true })
                }
            };
            if let Some(obj) = facts.as_object_mut() {
                obj.insert("revoked_peer_id".into(), json!(cand.peer_id));
                obj.insert("candidate".into(), jval(&cand));
            }
            audit_and_ok(
                rt,
                cat,
                loc,
                &actor,
                &ctx,
                "circle_exit_revoke",
                STEP,
                detail,
                facts,
            )
            .await
        }
        "set_health" => {
            let (actor, ctx) = match parse_trusted_ctx(
                rt,
                cat,
                loc,
                p,
                (STEP, STEP),
                "untrusted_external cannot update circle exit health",
            )
            .await
            {
                Ok(v) => v,
                Err(env) => return env,
            };
            let circle_id = match validate_circle_arg(dto.circle_id.as_deref()) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, STEP, err),
            };
            let peer_id = match validate_peer_arg("peer_id", dto.peer_id.as_deref()) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, STEP, err),
            };
            let Some(healthy) = dto.healthy else {
                return invalid_arg_env(cat, loc, STEP, "healthy", "missing boolean 'healthy'");
            };
            let rtt_ms = dto.rtt_ms.unwrap_or(0);
            let req_peer = match dto.requester_peer_id.as_deref() {
                Some(raw) => match validate_peer_arg("requester_peer_id", Some(raw)) {
                    Ok(v) => Some(v),
                    Err(err) => return err_env(cat, loc, STEP, err),
                },
                None => None,
            };
            let (cand, verdict_opt, events) = {
                let circles = rt.wave31.circles.read().await;
                let mut fo = rt.wave31.exit_failover.write().await;
                let cand = match fo.set_exit_health(&circle_id, &peer_id, healthy, rtt_ms) {
                    Ok(c) => c,
                    Err(err) => return err_env(cat, loc, STEP, map_circle_err(err)),
                };
                let verdict_opt = req_peer
                    .as_deref()
                    .map(|rq| fo.resolve_or_failover(&circles, &circle_id, rq));
                let events: Vec<_> = fo
                    .failover_events()
                    .into_iter()
                    .filter(|e| e.circle_id == circle_id)
                    .collect();
                (cand, verdict_opt, events)
            };
            let detail = format!(
                "circle_id={},peer_id={},healthy={},rtt_ms={}",
                cand.circle_id, cand.peer_id, cand.healthy, cand.rtt_ms
            );
            let mut facts = match verdict_opt {
                Some(ref v) => build_verdict_facts(0, "set_health", v, &events),
                None => {
                    json!({ "action": "set_health", "circle_id": cand.circle_id, "circle_isolated": true })
                }
            };
            if let Some(obj) = facts.as_object_mut() {
                obj.insert("candidate".into(), jval(&cand));
            }
            audit_and_ok(
                rt,
                cat,
                loc,
                &actor,
                &ctx,
                "circle_exit_health",
                STEP,
                detail,
                facts,
            )
            .await
        }
        "status" => {
            let circle_filter = match dto.circle_id.as_deref() {
                Some(raw) => match validate_circle_arg(Some(raw)) {
                    Ok(v) => Some(v),
                    Err(err) => return err_env(cat, loc, STEP, err),
                },
                None => None,
            };
            let (active_exit, events) = {
                let fo = rt.wave31.exit_failover.read().await;
                let active = circle_filter
                    .as_deref()
                    .and_then(|cid| fo.active_exit_for(cid).map(String::from));
                let events: Vec<_> = fo
                    .failover_events()
                    .into_iter()
                    .filter(|e| {
                        circle_filter
                            .as_deref()
                            .is_none_or(|cid| e.circle_id == cid)
                    })
                    .collect();
                (active, events)
            };
            let sv = rt.state_version().await;
            ok_connected(
                cat,
                loc,
                STEP,
                sv,
                json!({
                    "state_version": sv,
                    "action": "status",
                    "circle_id": circle_filter,
                    "circle_isolated": true,
                    "selected_exit_peer_id": active_exit,
                    "events": &events,
                }),
            )
        }
        other => invalid_arg_env(
            cat,
            loc,
            STEP,
            "action",
            &format!(
                "unsupported action '{other}' (expected resolve, register, revoke, set_health, or status)"
            ),
        ),
    }
}
