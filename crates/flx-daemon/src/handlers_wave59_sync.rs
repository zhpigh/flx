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
use crate::handlers_util::{merge_facts, ok_connected};
use crate::runtime::DaemonRuntime;
use crate::sync_pipe::SCHEMA_SOVEREIGN_SYNC_V1;
use crate::sync_pipe::rpc_parse::{
    parse_ack_input, parse_recv_query, parse_send_input, parse_status_filter,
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
    let op = match method {
        "sync.send" => 0,
        "sync.recv" => 1,
        "sync.ack" => 2,
        "sync.status" => 3,
        _ => return None,
    };
    Some(Box::pin(handle_sync_rpc(op, rt, cat, loc, p)))
}

async fn handle_sync_rpc(
    op: u8,
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let (step, deny) = match op {
        0 => (
            "sync.send",
            "untrusted_external cannot send encrypted sync payloads",
        ),
        1 => (
            "sync.recv",
            "untrusted_external cannot receive encrypted sync payloads",
        ),
        2 => (
            "sync.ack",
            "untrusted_external cannot acknowledge encrypted sync payloads",
        ),
        _ => (
            "sync.status",
            "untrusted_external cannot inspect encrypted sync status",
        ),
    };
    let (actor, ctx) = match rt.guard_trusted(cat, loc, step, p, deny).await {
        Ok(v) => v,
        Err(env) => return *env,
    };
    match op {
        0 => {
            let input = match parse_send_input(p) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let local_peer_id = rt.local_peer_id().await;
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
                .audit_mutation(&actor, "sync_send", step, detail, &ctx)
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
                merge_facts(sv, Some(SCHEMA_SOVEREIGN_SYNC_V1), jval(&receipt), &[], &[]),
            )
        }
        1 => {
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
            let sv = rt.state_version().await;
            let count = page.envelopes.len();
            ok_connected(
                cat,
                loc,
                step,
                sv,
                merge_facts(
                    sv,
                    Some(SCHEMA_SOVEREIGN_SYNC_V1),
                    jval(&page),
                    &[("count", json!(count))],
                    &[],
                ),
            )
        }
        2 => {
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
                .audit_mutation(&actor, "sync_ack", step, detail, &ctx)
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
                merge_facts(sv, None, jval(&receipt), &[], &[]),
            )
        }
        _ => {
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
            let sv = rt.state_version().await;
            ok_connected(
                cat,
                loc,
                step,
                sv,
                merge_facts(sv, Some(SCHEMA_SOVEREIGN_SYNC_V1), jval(&snap), &[], &[]),
            )
        }
    }
}
