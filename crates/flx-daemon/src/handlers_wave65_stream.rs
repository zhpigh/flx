//! Wave 65 pure L1 4-lane low-latency real-time stream pipe RPC handlers:
//! `stream.open`, `stream.send`, `stream.recv`, `stream.close`, and `stream.status`.
//!
//! Enforces strict `deny_unknown`, `trim`, `untrusted_external` fail-closed rejection,
//! real `local_peer_id` circle MAC signing/verification, and zero payload logging.

use std::future::Future;
use std::pin::Pin;

use flx_core::cjson as json;
use flx_core::jval;
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{merge_facts, ok_connected};
use crate::runtime::DaemonRuntime;
use crate::stream_pipe::rpc_parse::{
    parse_stream_close, parse_stream_feedback, parse_stream_open, parse_stream_recv,
    parse_stream_send, parse_stream_status,
};
use crate::stream_pipe::{
    SCHEMA_SOVEREIGN_STREAM_V1, StreamLane, StreamSessionView, StreamStatusResult,
};

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

/// Dispatch Wave 65 `stream.*` RPC methods.
pub(crate) fn try_route_wave65_stream_rpc<'a>(
    rt: &'a DaemonRuntime,
    cat: &'a LocaleCatalog,
    loc: &'a str,
    method: &str,
    p: &'a Value,
) -> Option<BoxRpcFuture<'a>> {
    let op = match method {
        "stream.open" => 0,
        "stream.send" => 1,
        "stream.recv" => 2,
        "stream.close" => 3,
        "stream.status" => 4,
        "stream.feedback" => 5,
        _ => {
            return crate::handlers_wave74_ops::try_route_wave74_ops_rpc(rt, cat, loc, method, p);
        }
    };
    Some(Box::pin(handle_stream_rpc(op, rt, cat, loc, p)))
}

async fn handle_stream_rpc(
    op: u8,
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = match op {
        0 => "stream.open",
        1 => "stream.send",
        2 => "stream.recv",
        3 => "stream.close",
        4 => "stream.status",
        _ => "stream.feedback",
    };
    let (actor, ctx) = match rt
        .guard_trusted(
            cat,
            loc,
            step,
            p,
            "untrusted_external cannot access real-time stream pipe",
        )
        .await
    {
        Ok(v) => v,
        Err(env) => return *env,
    };
    let owner = (!actor.is_human()).then(|| actor.actor_id());
    match op {
        0 => {
            let input = match parse_stream_open(p) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let local_peer_id = rt.local_peer_id().await;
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
                .audit_mutation(&actor, "stream_open", step, detail, &ctx)
                .await
            {
                Ok(sv) => ok_connected(cat, loc, step, sv, session_view_facts(sv, &view)),
                Err(err) => err_env(cat, loc, step, err),
            }
        }
        1 => {
            let input = match parse_stream_send(p) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let local_peer_id = rt.local_peer_id().await;
            let receipt = match rt
                .stream_pipe
                .send(&rt.wave31.circles, &local_peer_id, owner.as_deref(), input)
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
                    Some(SCHEMA_SOVEREIGN_STREAM_V1),
                    jval(&receipt),
                    &[],
                    &[],
                ),
            )
        }
        2 => {
            let query = match parse_stream_recv(p) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let page = match Box::pin(rt.stream_pipe.recv(owner.as_deref(), query)).await {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let sv = rt.state_version().await;
            let count = page.frames.len();
            ok_connected(
                cat,
                loc,
                step,
                sv,
                merge_facts(
                    sv,
                    Some(SCHEMA_SOVEREIGN_STREAM_V1),
                    jval(&page),
                    &[("count", json!(count))],
                    &[],
                ),
            )
        }
        3 => {
            let (stream_id, reason) = match parse_stream_close(p) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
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
                .audit_mutation(&actor, "stream_close", step, detail, &ctx)
                .await
            {
                Ok(sv) => ok_connected(
                    cat,
                    loc,
                    step,
                    sv,
                    merge_facts(
                        sv,
                        Some(SCHEMA_SOVEREIGN_STREAM_V1),
                        jval(&receipt),
                        &[],
                        &["reason"],
                    ),
                ),
                Err(err) => err_env(cat, loc, step, err),
            }
        }
        4 => {
            let query = match parse_stream_status(p) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let result = match Box::pin(rt.stream_pipe.status(owner.as_deref(), query)).await {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let sv = rt.state_version().await;
            match result {
                StreamStatusResult::Single(view) => {
                    ok_connected(cat, loc, step, sv, session_view_facts(sv, &view))
                }
                StreamStatusResult::Global(snap) => {
                    let count = snap.streams.len();
                    ok_connected(
                        cat,
                        loc,
                        step,
                        sv,
                        merge_facts(
                            sv,
                            Some(SCHEMA_SOVEREIGN_STREAM_V1),
                            jval(&snap),
                            &[("lanes", jval(&StreamLane::NAMES)), ("count", json!(count))],
                            &[],
                        ),
                    )
                }
            }
        }
        _ => {
            let input = match parse_stream_feedback(p) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let receipt = match Box::pin(rt.stream_pipe.feedback(owner.as_deref(), input)).await {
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
                    Some(SCHEMA_SOVEREIGN_STREAM_V1),
                    jval(&receipt),
                    &[],
                    &["last_path_switch_ms"],
                ),
            )
        }
    }
}

fn session_view_facts(sv: u64, v: &StreamSessionView) -> Value {
    merge_facts(
        sv,
        Some(SCHEMA_SOVEREIGN_STREAM_V1),
        jval(v),
        &[("lanes", jval(&StreamLane::NAMES))],
        &["owner_app", "last_path_switch_ms", "close_reason"],
    )
}
