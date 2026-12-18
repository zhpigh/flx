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
use crate::handlers_util::{ok_connected, parse_trusted_ctx};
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
    match method {
        "transfer.accept" => Some(Box::pin(handle_transfer_accept(rt, cat, loc, p))),
        "transfer.chunk" => Some(Box::pin(handle_transfer_chunk(rt, cat, loc, p))),
        "transfer.list" => Some(Box::pin(handle_transfer_list(rt, cat, loc, p))),
        "transfer.cancel" => Some(Box::pin(handle_transfer_cancel(rt, cat, loc, p))),
        _ => None,
    }
}

fn owner_filter(actor: &Actor) -> Option<String> {
    (!actor.is_human()).then(|| actor.actor_id())
}

async fn guard_trusted(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    step: &'static str,
    p: &Value,
) -> Result<(Actor, PlaneContext), Box<ResponseEnvelope>> {
    if let Err(err) = validate_actor_kind(p) {
        return Err(Box::new(err_env(cat, loc, step, err)));
    }
    let deny = "untrusted_external cannot access transfer pipe";
    parse_trusted_ctx(rt, cat, loc, p, (step, step), deny)
        .await
        .map_err(Box::new)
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
    let local_peer_id = rt.mesh.read().await.identity().node_id().to_string();
    let owner_actor = actor.actor_id();
    let view = {
        let circles = rt.wave31.circles.read().await;
        match rt
            .transfer_pipe
            .offer(&circles, &local_peer_id, &owner_actor, input)
            .await
        {
            Ok(v) => v,
            Err(err) => return err_env(cat, loc, step, err),
        }
    };
    let detail = format!(
        "transfer_id={},circle={},peer={},bytes={},chunks={}",
        view.transfer_id, view.circle_id, view.peer_id, view.total_bytes, view.total_chunks
    );
    match rt
        .cp
        .record_audited_mutation(actor, "transfer_pipe_offer", step, detail, ctx)
        .await
    {
        Ok(sv) => ok_connected(cat, loc, step, sv, session_view_facts(sv, &view)),
        Err(err) => err_env(cat, loc, step, err),
    }
}

async fn handle_transfer_accept(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "transfer.accept";
    let (actor, ctx) = match guard_trusted(rt, cat, loc, step, p).await {
        Ok(v) => v,
        Err(env) => return *env,
    };
    let input = match parse_pipe_accept(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let owner = owner_filter(&actor);
    let receipt = {
        let circles = rt.wave31.circles.read().await;
        match rt
            .transfer_pipe
            .accept(&circles, owner.as_deref(), input)
            .await
        {
            Ok(v) => v,
            Err(err) => return err_env(cat, loc, step, err),
        }
    };
    let detail = format!(
        "transfer_id={},circle={},resumed={},overwrite={}",
        receipt.view.transfer_id, receipt.view.circle_id, receipt.resumed, receipt.view.overwrite
    );
    match rt
        .cp
        .record_audited_mutation(&actor, "transfer_accept", step, detail, &ctx)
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

async fn handle_transfer_chunk(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "transfer.chunk";
    let (actor, _) = match guard_trusted(rt, cat, loc, step, p).await {
        Ok(v) => v,
        Err(env) => return *env,
    };
    let input = match parse_pipe_chunk(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let local_peer_id = rt.mesh.read().await.identity().node_id().to_string();
    let owner = owner_filter(&actor);
    let receipt = {
        let circles = rt.wave31.circles.read().await;
        match rt
            .transfer_pipe
            .put_chunk(&circles, &local_peer_id, owner.as_deref(), input)
            .await
        {
            Ok(v) => v,
            Err(err) => return err_env(cat, loc, step, err),
        }
    };
    let sv = rt.cp.status().await.state_version;
    ok_connected(
        cat,
        loc,
        step,
        sv,
        json!({
            "state_version": sv,
            "schema_version": SCHEMA_SOVEREIGN_TRANSFER_V1,
            "transfer_id": receipt.transfer_id,
            "chunk_index": receipt.chunk_index,
            "offset": receipt.offset,
            "chunk_bytes": receipt.chunk_bytes,
            "duplicate": receipt.duplicate,
            "received_chunks": receipt.received_chunks,
            "total_chunks": receipt.total_chunks,
            "received_bytes": receipt.received_bytes,
            "total_bytes": receipt.total_bytes,
            "state": receipt.state,
            "completed": receipt.completed,
            "chunk_bitmap": receipt.chunk_bitmap,
            "missing_ranges": jval(&receipt.missing_ranges),
            "final_file_name": receipt.final_file_name,
        }),
    )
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
        let sv = rt.cp.status().await.state_version;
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
            let sv = rt.cp.status().await.state_version;
            ok_connected(
                cat,
                loc,
                step,
                sv,
                json!({
                    "state_version": sv,
                    "schema_version": SCHEMA_SOVEREIGN_TRANSFER_V1,
                    "transfer": jval(&view),
                }),
            )
        }
        None => err_env(cat, loc, step, GuardrailError::not_found(transfer_id)),
    }
}

async fn handle_transfer_list(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "transfer.list";
    let (actor, _) = match guard_trusted(rt, cat, loc, step, p).await {
        Ok(v) => v,
        Err(env) => return *env,
    };
    let filter = match parse_pipe_list(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let owner_filter = (!actor.is_human()).then(|| actor.actor_id());
    let page = rt.transfer_pipe.list(owner_filter.as_deref(), filter).await;
    let sv = rt.cp.status().await.state_version;
    ok_connected(
        cat,
        loc,
        step,
        sv,
        json!({
            "state_version": sv,
            "schema_version": SCHEMA_SOVEREIGN_TRANSFER_V1,
            "state": page.state,
            "circle_id": page.circle_id,
            "count": page.transfers.len(),
            "has_more": page.has_more,
            "active_count": page.active_count,
            "history_count": page.history_count,
            "transfers": jval(&page.transfers),
        }),
    )
}

async fn handle_transfer_cancel(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "transfer.cancel";
    let (actor, ctx) = match guard_trusted(rt, cat, loc, step, p).await {
        Ok(v) => v,
        Err(env) => return *env,
    };
    let (transfer_id, reason) = match parse_pipe_cancel(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let owner = owner_filter(&actor);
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
        .cp
        .record_audited_mutation(&actor, "transfer_cancel", step, detail, &ctx)
        .await
    {
        Ok(sv) => ok_connected(
            cat,
            loc,
            step,
            sv,
            json!({
                "state_version": sv,
                "schema_version": SCHEMA_SOVEREIGN_TRANSFER_V1,
                "transfer_id": receipt.transfer_id,
                "state": receipt.state,
                "already_terminal": receipt.already_terminal,
                "part_removed": receipt.part_removed,
            }),
        ),
        Err(err) => err_env(cat, loc, step, err),
    }
}

fn session_view_facts(sv: u64, v: &TransferSessionView) -> Value {
    json!({
        "state_version": sv,
        "schema_version": SCHEMA_SOVEREIGN_TRANSFER_V1,
        "transfer_id": v.transfer_id,
        "circle_id": v.circle_id,
        "peer_id": v.peer_id,
        "sender_peer_id": v.sender_peer_id,
        "file_name": v.file_name,
        "total_bytes": v.total_bytes,
        "chunk_size": v.chunk_size,
        "total_chunks": v.total_chunks,
        "received_chunks": v.received_chunks,
        "received_bytes": v.received_bytes,
        "progress_bps": v.progress_bps,
        "file_sha256": v.file_sha256,
        "state": v.state,
        "overwrite": v.overwrite,
        "created_at_ms": v.created_at_ms,
        "updated_at_ms": v.updated_at_ms,
        "expires_at_ms": v.expires_at_ms,
        "circle_mac": v.circle_mac,
        "chunk_bitmap": v.chunk_bitmap,
        "missing_ranges": jval(&v.missing_ranges),
        "error_reason": v.error_reason,
    })
}
