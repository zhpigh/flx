//! Wave 59 P2P opaque encrypted sync payload pipe RPC handlers:
//! `sync.send`, `sync.recv`, `sync.ack`, `sync.status`.
//!
//! Enforces strict `deny_unknown`, `trim`, strict slug whitelists, `untrusted_external`
//! hard-rejection, and zero ciphertext logging in both `Debug` and audit ledger entries.

use std::future::Future;
use std::pin::Pin;

use flx_core::cjson as json;
use flx_core::jval;
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{ok_connected, parse_trusted_ctx};
use crate::runtime::DaemonRuntime;
use crate::sync_pipe::SCHEMA_SOVEREIGN_SYNC_V1;
use crate::sync_pipe::rpc_parse::{
    parse_ack_input, parse_recv_query, parse_send_input, parse_status_filter, validate_actor_kind,
};

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

/// Dispatch Wave 59 `sync.*` RPC methods.
pub(crate) fn try_route_wave59_sync_rpc<'a>(
    rt: &'a DaemonRuntime,
    cat: &'a LocaleCatalog,
    loc: &'a str,
    method: &str,
    p: &'a Value,
) -> Option<BoxRpcFuture<'a>> {
    match method {
        "sync.send" => Some(Box::pin(handle_sync_send(rt, cat, loc, p))),
        "sync.recv" => Some(Box::pin(handle_sync_recv(rt, cat, loc, p))),
        "sync.ack" => Some(Box::pin(handle_sync_ack(rt, cat, loc, p))),
        "sync.status" => Some(Box::pin(handle_sync_status(rt, cat, loc, p))),
        _ => None,
    }
}

async fn guard_trusted_call(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    step: &'static str,
    p: &Value,
    deny_detail: &'static str,
) -> Result<(flx_core::Actor, flx_core::PlaneContext), Box<ResponseEnvelope>> {
    if let Err(err) = validate_actor_kind(p) {
        return Err(Box::new(err_env(cat, loc, step, err)));
    }
    parse_trusted_ctx(rt, cat, loc, p, (step, step), deny_detail)
        .await
        .map_err(Box::new)
}

async fn handle_sync_send(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "sync.send";
    let (actor, ctx) = match guard_trusted_call(
        rt,
        cat,
        loc,
        step,
        p,
        "untrusted_external cannot send encrypted sync payloads",
    )
    .await
    {
        Ok(v) => v,
        Err(env) => return *env,
    };

    let input = match parse_send_input(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let local_peer_id = rt.mesh.read().await.identity().node_id().to_string();
    let receipt = {
        let circles = rt.wave31.circles.read().await;
        match rt.sync_pipe.send(&circles, &local_peer_id, input).await {
            Ok(r) => r,
            Err(err) => return err_env(cat, loc, step, err),
        }
    };

    // Audit strictly metadata only — NEVER record ciphertext_b64 in audit logs.
    let detail = format!(
        "topic={},circle={},msg_id={},epoch={},peers={},bytes={},dedup={}",
        receipt.topic,
        receipt.circle_id,
        receipt.msg_id,
        receipt.epoch,
        receipt.queued_peers.len(),
        receipt.ciphertext_bytes,
        receipt.deduplicated
    );
    let sv = match rt
        .cp
        .record_audited_mutation(&actor, "sync_send", step, detail, &ctx)
        .await
    {
        Ok(sv) => sv,
        Err(err) => return err_env(cat, loc, step, err),
    };

    ok_connected(
        cat,
        loc,
        step,
        sv,
        json!({
            "state_version": sv,
            "schema_version": SCHEMA_SOVEREIGN_SYNC_V1,
            "topic": receipt.topic,
            "circle_id": receipt.circle_id,
            "msg_id": receipt.msg_id,
            "epoch": receipt.epoch,
            "queued_peers": receipt.queued_peers,
            "expires_at_ms": receipt.expires_at_ms,
            "deduplicated": receipt.deduplicated,
            "ciphertext_bytes": receipt.ciphertext_bytes,
        }),
    )
}

async fn handle_sync_recv(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "sync.recv";
    if let Err(env) = guard_trusted_call(
        rt,
        cat,
        loc,
        step,
        p,
        "untrusted_external cannot receive encrypted sync payloads",
    )
    .await
    {
        return *env;
    }

    let query = match parse_recv_query(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let page = {
        let circles = rt.wave31.circles.read().await;
        match rt.sync_pipe.recv(&circles, query).await {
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
            "schema_version": SCHEMA_SOVEREIGN_SYNC_V1,
            "topic": page.topic,
            "circle_id": page.circle_id,
            "count": page.envelopes.len(),
            "envelopes": jval(&page.envelopes),
            "next_cursor": page.next_cursor,
            "has_more": page.has_more,
        }),
    )
}

async fn handle_sync_ack(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "sync.ack";
    let (actor, ctx) = match guard_trusted_call(
        rt,
        cat,
        loc,
        step,
        p,
        "untrusted_external cannot acknowledge encrypted sync payloads",
    )
    .await
    {
        Ok(v) => v,
        Err(env) => return *env,
    };

    let input = match parse_ack_input(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let receipt = {
        let circles = rt.wave31.circles.read().await;
        match rt.sync_pipe.ack(&circles, input).await {
            Ok(v) => v,
            Err(err) => return err_env(cat, loc, step, err),
        }
    };

    let detail = format!(
        "topic={},circle={},acked={},remaining={}",
        receipt.topic, receipt.circle_id, receipt.acked_count, receipt.remaining_inbox
    );
    let sv = match rt
        .cp
        .record_audited_mutation(&actor, "sync_ack", step, detail, &ctx)
        .await
    {
        Ok(sv) => sv,
        Err(err) => return err_env(cat, loc, step, err),
    };

    ok_connected(
        cat,
        loc,
        step,
        sv,
        json!({
            "state_version": sv,
            "topic": receipt.topic,
            "circle_id": receipt.circle_id,
            "acked_count": receipt.acked_count,
            "remaining_inbox": receipt.remaining_inbox,
        }),
    )
}

async fn handle_sync_status(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "sync.status";
    if let Err(env) = guard_trusted_call(
        rt,
        cat,
        loc,
        step,
        p,
        "untrusted_external cannot inspect encrypted sync status",
    )
    .await
    {
        return *env;
    }

    let (topic_filter, circle_filter) = match parse_status_filter(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let snap = {
        let circles = rt.wave31.circles.read().await;
        rt.sync_pipe
            .status(&circles, topic_filter.as_deref(), circle_filter.as_deref())
            .await
    };
    let sv = rt.cp.status().await.state_version;
    ok_connected(
        cat,
        loc,
        step,
        sv,
        json!({
            "state_version": sv,
            "schema_version": SCHEMA_SOVEREIGN_SYNC_V1,
            "sync_epoch": snap.sync_epoch,
            "active_peers": snap.active_peers,
            "revoked_peers_count": snap.revoked_peers_count,
            "topic_count": snap.topic_count,
            "total_outbox": snap.total_outbox,
            "total_inbox": snap.total_inbox,
            "total_dropped": snap.total_dropped,
            "total_expired": snap.total_expired,
            "total_dedup": snap.total_dedup,
            "topics": jval(&snap.topics),
        }),
    )
}
