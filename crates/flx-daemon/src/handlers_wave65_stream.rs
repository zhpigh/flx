//! Wave 65 pure L1 4-lane low-latency real-time stream pipe RPC handlers:
//! `stream.open`, `stream.send`, `stream.recv`, `stream.close`, and `stream.status`.
//!
//! Enforces strict `deny_unknown`, `trim`, `untrusted_external` fail-closed rejection,
//! real `local_peer_id` circle MAC signing/verification, and zero payload logging.

use std::future::Future;
use std::pin::Pin;

use flx_core::cjson as json;
use flx_core::{Actor, PlaneContext, jval};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{ok_connected, parse_trusted_ctx};
use crate::runtime::DaemonRuntime;
use crate::stream_pipe::rpc_parse::{
    parse_stream_close, parse_stream_feedback, parse_stream_open, parse_stream_recv,
    parse_stream_send, parse_stream_status,
};
use crate::stream_pipe::{
    SCHEMA_SOVEREIGN_STREAM_V1, StreamLane, StreamSessionView, StreamStatusResult,
};
use crate::sync_pipe::rpc_parse::validate_actor_kind;

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

/// Dispatch Wave 65 `stream.*` RPC methods.
pub(crate) fn try_route_wave65_stream_rpc<'a>(
    rt: &'a DaemonRuntime,
    cat: &'a LocaleCatalog,
    loc: &'a str,
    method: &str,
    p: &'a Value,
) -> Option<BoxRpcFuture<'a>> {
    match method {
        "stream.open" => Some(Box::pin(handle_stream_open(rt, cat, loc, p))),
        "stream.send" => Some(Box::pin(handle_stream_send(rt, cat, loc, p))),
        "stream.recv" => Some(Box::pin(handle_stream_recv(rt, cat, loc, p))),
        "stream.close" => Some(Box::pin(handle_stream_close(rt, cat, loc, p))),
        "stream.status" => Some(Box::pin(handle_stream_status(rt, cat, loc, p))),
        "stream.feedback" => Some(Box::pin(handle_stream_feedback(rt, cat, loc, p))),
        _ => crate::handlers_wave73_stream::try_route_wave73_stream_rpc(rt, cat, loc, method, p),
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
    let deny = "untrusted_external cannot access real-time stream pipe";
    parse_trusted_ctx(rt, cat, loc, p, (step, step), deny)
        .await
        .map_err(Box::new)
}

async fn handle_stream_open(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "stream.open";
    let (actor, ctx) = match guard_trusted(rt, cat, loc, step, p).await {
        Ok(v) => v,
        Err(env) => return *env,
    };
    let input = match parse_stream_open(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let local_peer_id = rt.mesh.read().await.identity().node_id().to_string();
    let owner_actor = actor.actor_id();
    let view = match rt
        .stream_pipe
        .open(&rt.wave31.circles, &local_peer_id, &owner_actor, input)
        .await
    {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let detail = format!(
        "stream_id={},circle={},peer={},owner_app={}",
        view.stream_id,
        view.circle_id,
        view.peer_id,
        view.owner_app.as_deref().unwrap_or("-")
    );
    match rt
        .cp
        .record_audited_mutation(&actor, "stream_open", step, detail, &ctx)
        .await
    {
        Ok(sv) => ok_connected(cat, loc, step, sv, session_view_facts(sv, &view)),
        Err(err) => err_env(cat, loc, step, err),
    }
}

async fn handle_stream_send(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "stream.send";
    let (actor, _) = match guard_trusted(rt, cat, loc, step, p).await {
        Ok(v) => v,
        Err(env) => return *env,
    };
    let input = match parse_stream_send(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let local_peer_id = rt.mesh.read().await.identity().node_id().to_string();
    let owner = owner_filter(&actor);
    let receipt = match rt
        .stream_pipe
        .send(&rt.wave31.circles, &local_peer_id, owner.as_deref(), input)
        .await
    {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let sv = rt.cp.status().await.state_version;
    ok_connected(
        cat,
        loc,
        step,
        sv,
        json!({
            "state_version": sv,
            "schema_version": SCHEMA_SOVEREIGN_STREAM_V1,
            "stream_id": receipt.stream_id,
            "circle_id": receipt.circle_id,
            "peer_id": receipt.peer_id,
            "sender_peer_id": receipt.sender_peer_id,
            "lane": receipt.lane,
            "seq": receipt.seq,
            "direction": receipt.direction,
            "payload_bytes": receipt.payload_bytes,
            "circle_mac": receipt.circle_mac,
            "expires_at_ms": receipt.expires_at_ms,
            "lane_depth": receipt.lane_depth,
            "lane_depths": jval(&receipt.lane_depths),
            "dropped_overflow": receipt.dropped_overflow,
            "dropped_stale": receipt.dropped_stale,
            "dropped_expired": receipt.dropped_expired,
        }),
    )
}

async fn handle_stream_recv(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "stream.recv";
    let (actor, _) = match guard_trusted(rt, cat, loc, step, p).await {
        Ok(v) => v,
        Err(env) => return *env,
    };
    let query = match parse_stream_recv(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let owner = owner_filter(&actor);
    let page = match rt.stream_pipe.recv(owner.as_deref(), query).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let sv = rt.cp.status().await.state_version;
    ok_connected(
        cat,
        loc,
        step,
        sv,
        json!({
            "state_version": sv,
            "schema_version": SCHEMA_SOVEREIGN_STREAM_V1,
            "stream_id": page.stream_id,
            "circle_id": page.circle_id,
            "count": page.frames.len(),
            "frames": jval(&page.frames),
            "lane_depths": jval(&page.lane_depths),
            "dropped_expired": page.dropped_expired,
            "dropped_overflow": page.dropped_overflow,
            "dropped_stale": page.dropped_stale,
            "anti_starvation_grants": page.anti_starvation_grants,
            "has_more": page.has_more,
        }),
    )
}

async fn handle_stream_close(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "stream.close";
    let (actor, ctx) = match guard_trusted(rt, cat, loc, step, p).await {
        Ok(v) => v,
        Err(env) => return *env,
    };
    let (stream_id, reason) = match parse_stream_close(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let owner = owner_filter(&actor);
    let receipt = match rt
        .stream_pipe
        .close(&stream_id, owner.as_deref(), reason)
        .await
    {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let detail = format!(
        "stream_id={},state={},already_closed={},cleared_frames={}",
        receipt.stream_id,
        receipt.state.as_str(),
        receipt.already_closed,
        receipt.cleared_frames
    );
    match rt
        .cp
        .record_audited_mutation(&actor, "stream_close", step, detail, &ctx)
        .await
    {
        Ok(sv) => ok_connected(
            cat,
            loc,
            step,
            sv,
            json!({
                "state_version": sv,
                "schema_version": SCHEMA_SOVEREIGN_STREAM_V1,
                "stream_id": receipt.stream_id,
                "state": receipt.state,
                "already_closed": receipt.already_closed,
                "cleared_frames": receipt.cleared_frames,
                "reason": receipt.reason,
            }),
        ),
        Err(err) => err_env(cat, loc, step, err),
    }
}

async fn handle_stream_status(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "stream.status";
    let (actor, _) = match guard_trusted(rt, cat, loc, step, p).await {
        Ok(v) => v,
        Err(env) => return *env,
    };
    let query = match parse_stream_status(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let owner = owner_filter(&actor);
    let result = match rt.stream_pipe.status(owner.as_deref(), query).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let sv = rt.cp.status().await.state_version;
    match result {
        StreamStatusResult::Single(view) => {
            ok_connected(cat, loc, step, sv, session_view_facts(sv, &view))
        }
        StreamStatusResult::Global(snap) => ok_connected(
            cat,
            loc,
            step,
            sv,
            json!({
                "state_version": sv,
                "schema_version": SCHEMA_SOVEREIGN_STREAM_V1,
                "active_streams": snap.active_streams,
                "history_streams": snap.history_streams,
                "revoked_peers_count": snap.revoked_peers_count,
                "lanes": jval(&StreamLane::NAMES),
                "lane_depths": jval(&snap.lane_depths),
                "total_sent_frames": snap.total_sent_frames,
                "total_received_frames": snap.total_received_frames,
                "total_dequeued_frames": snap.total_dequeued_frames,
                "total_dropped_expired": snap.total_dropped_expired,
                "total_dropped_overflow": snap.total_dropped_overflow,
                "total_dropped_stale": snap.total_dropped_stale,
                "count": snap.streams.len(),
                "has_more": snap.has_more,
                "streams": jval(&snap.streams),
            }),
        ),
    }
}

async fn handle_stream_feedback(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "stream.feedback";
    let (actor, _) = match guard_trusted(rt, cat, loc, step, p).await {
        Ok(v) => v,
        Err(env) => return *env,
    };
    let input = match parse_stream_feedback(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let owner = owner_filter(&actor);
    let receipt = match rt.stream_pipe.feedback(owner.as_deref(), input).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let sv = rt.cp.status().await.state_version;
    ok_connected(
        cat,
        loc,
        step,
        sv,
        json!({
            "state_version": sv,
            "schema_version": SCHEMA_SOVEREIGN_STREAM_V1,
            "stream_id": receipt.stream_id,
            "circle_id": receipt.circle_id,
            "transport_mode": receipt.transport_mode,
            "previous_path": receipt.previous_path,
            "active_path": receipt.active_path,
            "path_switched": receipt.path_switched,
            "path_switches": receipt.path_switches,
            "last_path_switch_ms": receipt.last_path_switch_ms,
            "abr": jval(&receipt.abr),
            "lane_depths": jval(&receipt.lane_depths),
        }),
    )
}

fn session_view_facts(sv: u64, v: &StreamSessionView) -> Value {
    json!({
        "state_version": sv,
        "schema_version": SCHEMA_SOVEREIGN_STREAM_V1,
        "stream_id": v.stream_id,
        "circle_id": v.circle_id,
        "peer_id": v.peer_id,
        "local_peer_id": v.local_peer_id,
        "owner_app": v.owner_app,
        "state": v.state,
        "transport_mode": v.transport_mode,
        "fec_enabled": v.fec_enabled,
        "lane_delivery": jval(&v.lane_delivery),
        "active_path": v.active_path,
        "path_switches": v.path_switches,
        "last_path_switch_ms": v.last_path_switch_ms,
        "abr": jval(&v.abr),
        "require_online": v.require_online,
        "created_at_ms": v.created_at_ms,
        "updated_at_ms": v.updated_at_ms,
        "expires_at_ms": v.expires_at_ms,
        "roam_epoch": v.roam_epoch,
        "lanes": jval(&StreamLane::NAMES),
        "lane_depths": jval(&v.lane_depths),
        "sent_frames": v.sent_frames,
        "received_frames": v.received_frames,
        "dequeued_frames": v.dequeued_frames,
        "dropped_expired": v.dropped_expired,
        "dropped_overflow": v.dropped_overflow,
        "dropped_stale": v.dropped_stale,
        "anti_starvation_grants": v.anti_starvation_grants,
        "fec_blocks_encoded": v.fec_blocks_encoded,
        "fec_blocks_recovered": v.fec_blocks_recovered,
        "fec_shards_recovered": v.fec_shards_recovered,
        "fec_inflight_blocks": v.fec_inflight_blocks,
        "close_reason": v.close_reason,
    })
}
