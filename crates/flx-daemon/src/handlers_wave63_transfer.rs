//! Wave 63 `sovereign.transfer.v1` chunked transfer pipe RPC handlers:
//! `transfer.offer` (pipe mode), `transfer.accept`, `transfer.chunk`,
//! `transfer.status` (single-session lookup), `transfer.list`, and `transfer.cancel`.
//!
//! Enforces strict `deny_unknown`, `trim`, `untrusted_external` fail-closed rejection,
//! real `local_peer_id` circle MAC signing/verification, and zero payload logging in audits.

use std::future::Future;
use std::pin::Pin;

use flx_core::cjson as json;
use flx_core::{Actor, GuardrailError, PlaneContext, jval};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{merge_facts, ok_connected};
use crate::runtime::DaemonRuntime;
use crate::sync_pipe::rpc_parse::validate_actor_kind;
use crate::transfer_pipe::rpc_parse::{
    parse_pipe_accept, parse_pipe_cancel, parse_pipe_chunk, parse_pipe_list, parse_pipe_offer,
};
use crate::transfer_pipe::{SCHEMA_SOVEREIGN_TRANSFER_V1, TransferSessionView};

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

/// Dispatch Wave 63 `transfer.accept`, `transfer.chunk`, `transfer.list`, and `transfer.cancel`.
pub(crate) fn try_route_wave63_transfer_rpc<'a>(
    rt: &'a DaemonRuntime,
    cat: &'a LocaleCatalog,
    loc: &'a str,
    method: &str,
    p: &'a Value,
) -> Option<BoxRpcFuture<'a>> {
    let op = match method {
        "transfer.accept" => 0,
        "transfer.chunk" => 1,
        "transfer.list" => 2,
        "transfer.cancel" => 3,
        _ => {
            return crate::handlers_wave65_stream::try_route_wave65_stream_rpc(
                rt, cat, loc, method, p,
            );
        }
    };
    Some(Box::pin(handle_transfer_pipe_rpc(op, rt, cat, loc, p)))
}

fn owner_filter(actor: &Actor) -> Option<String> {
    (!actor.is_human()).then(|| actor.actor_id())
}

pub(crate) async fn handle_transfer_pipe_offer(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    actor: &Actor,
    ctx: &PlaneContext,
    p: &Value,
) -> ResponseEnvelope {
    let step = "transfer.offer";
    if let Err(err) = validate_actor_kind(p) {
        return err_env(cat, loc, step, err);
    }
    let input = match parse_pipe_offer(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let local_peer_id = rt.local_peer_id().await;
    let owner_actor = actor.actor_id();
    let view = match rt
        .transfer_pipe
        .offer(&rt.wave31.circles, &local_peer_id, &owner_actor, input)
        .await
    {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let detail = format!(
        "transfer_id={},circle={},peer={},bytes={},chunks={}",
        view.transfer_id, view.circle_id, view.peer_id, view.total_bytes, view.total_chunks
    );
    match rt
        .audit_mutation(actor, "transfer_pipe_offer", step, detail, ctx)
        .await
    {
        Ok(sv) => ok_connected(cat, loc, step, sv, session_view_facts(sv, &view)),
        Err(err) => err_env(cat, loc, step, err),
    }
}

pub(crate) async fn handle_transfer_single_status(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    actor: &Actor,
    transfer_id: &str,
) -> ResponseEnvelope {
    let step = "transfer.status";
    let owner = owner_filter(actor);
    if let Ok(view) = rt.transfer_pipe.status(transfer_id, owner.as_deref()).await {
        let sv = rt.state_version().await;
        return ok_connected(cat, loc, step, sv, session_view_facts(sv, &view));
    }
    let legacy = {
        let sessions = rt.transfer.sessions.read().await;
        sessions
            .get(transfer_id)
            .filter(|t| owner.as_deref().is_none_or(|o| t.owner_actor == o))
            .map(|t| t.to_view())
    };
    match legacy {
        Some(view) => {
            let sv = rt.state_version().await;
            ok_connected(
                cat,
                loc,
                step,
                sv,
                json!({
                    "state_version": sv,
                    "schema_version": SCHEMA_SOVEREIGN_TRANSFER_V1,
                    "transfer": &view,
                }),
            )
        }
        None => err_env(cat, loc, step, GuardrailError::not_found(transfer_id)),
    }
}

async fn handle_transfer_pipe_rpc(
    op: u8,
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = match op {
        0 => "transfer.accept",
        1 => "transfer.chunk",
        2 => "transfer.list",
        _ => "transfer.cancel",
    };
    let (actor, ctx) = match rt
        .guard_trusted(
            cat,
            loc,
            step,
            p,
            "untrusted_external cannot access transfer pipe",
        )
        .await
    {
        Ok(v) => v,
        Err(env) => return *env,
    };
    let owner = owner_filter(&actor);
    match op {
        0 => {
            let input = match parse_pipe_accept(p) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let receipt = match rt
                .transfer_pipe
                .accept(&rt.wave31.circles, owner.as_deref(), input)
                .await
            {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let detail = format!(
                "transfer_id={},circle={},resumed={},overwrite={}",
                receipt.view.transfer_id,
                receipt.view.circle_id,
                receipt.resumed,
                receipt.view.overwrite
            );
            match rt
                .audit_mutation(&actor, "transfer_accept", step, detail, &ctx)
                .await
            {
                Ok(sv) => {
                    let mut facts = session_view_facts(sv, &receipt.view);
                    if let Value::Object(ref mut m) = facts {
                        m.insert("resumed".to_string(), Value::Bool(receipt.resumed));
                    }
                    ok_connected(cat, loc, step, sv, facts)
                }
                Err(err) => err_env(cat, loc, step, err),
            }
        }
        1 => {
            let input = match Box::pin(parse_pipe_chunk(p)).await {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let local_peer_id = rt.local_peer_id().await;
            let receipt = match Box::pin(rt.transfer_pipe.put_chunk(
                &rt.wave31.circles,
                &local_peer_id,
                owner.as_deref(),
                input,
            ))
            .await
            {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let sv = rt.state_version().await;
            ok_connected(
                cat,
                loc,
                step,
                sv,
                merge_facts(
                    sv,
                    Some(SCHEMA_SOVEREIGN_TRANSFER_V1),
                    jval(&receipt),
                    &[],
                    &[],
                ),
            )
        }
        2 => {
            let filter = match parse_pipe_list(p) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let page = Box::pin(rt.transfer_pipe.list(owner.as_deref(), filter)).await;
            let sv = rt.state_version().await;
            let count = page.transfers.len();
            ok_connected(
                cat,
                loc,
                step,
                sv,
                merge_facts(
                    sv,
                    Some(SCHEMA_SOVEREIGN_TRANSFER_V1),
                    jval(&page),
                    &[("count", json!(count))],
                    &[],
                ),
            )
        }
        _ => {
            let (transfer_id, reason) = match parse_pipe_cancel(p) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let receipt = match rt
                .transfer_pipe
                .cancel(&transfer_id, owner.as_deref(), reason)
                .await
            {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let detail = format!(
                "transfer_id={},state={},already_terminal={},part_removed={}",
                receipt.transfer_id,
                receipt.state.as_str(),
                receipt.already_terminal,
                receipt.part_removed
            );
            match rt
                .audit_mutation(&actor, "transfer_cancel", step, detail, &ctx)
                .await
            {
                Ok(sv) => ok_connected(
                    cat,
                    loc,
                    step,
                    sv,
                    merge_facts(
                        sv,
                        Some(SCHEMA_SOVEREIGN_TRANSFER_V1),
                        jval(&receipt),
                        &[],
                        &[],
                    ),
                ),
                Err(err) => err_env(cat, loc, step, err),
            }
        }
    }
}

fn session_view_facts(sv: u64, v: &TransferSessionView) -> Value {
    merge_facts(sv, Some(SCHEMA_SOVEREIGN_TRANSFER_V1), jval(v), &[], &[])
}
