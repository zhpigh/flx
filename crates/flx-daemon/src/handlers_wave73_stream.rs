//! Wave 73 `stream_pipe` FEC & real UDP probe RPC handlers:
//! `stream.fec_encode`, `stream.fec_recover`, and `stream.probe`.
//!
//! Enforces `0600` UDS auth, `deny_unknown`, strict `trim`, `untrusted_external` fail-closed
//! rejection, real `local_peer_id` circle MAC verification, SSRF/circle target guards, and
//! zero payload logging.

use std::future::Future;
use std::pin::Pin;

use flx_core::cjson as json;
use flx_core::{Actor, PlaneContext, jval};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{ok_connected, parse_trusted_ctx};
use crate::runtime::DaemonRuntime;
use crate::stream_pipe::rpc_parse_w73::{
    parse_stream_fec_encode, parse_stream_fec_recover, parse_stream_probe,
};
use crate::stream_pipe::{SCHEMA_SOVEREIGN_STREAM_V1, run_stream_udp_probe};
use crate::sync_pipe::rpc_parse::validate_actor_kind;

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

/// Dispatch Wave 73 `stream.fec_encode` / `stream.fec_recover` / `stream.probe` RPC methods.
pub(crate) fn try_route_wave73_stream_rpc<'a>(
    rt: &'a DaemonRuntime,
    cat: &'a LocaleCatalog,
    loc: &'a str,
    method: &str,
    p: &'a Value,
) -> Option<BoxRpcFuture<'a>> {
    match method {
        "stream.fec_encode" => Some(Box::pin(handle_stream_fec_encode(rt, cat, loc, p))),
        "stream.fec_recover" => Some(Box::pin(handle_stream_fec_recover(rt, cat, loc, p))),
        "stream.probe" => Some(Box::pin(handle_stream_probe(rt, cat, loc, p))),
        _ => crate::handlers_wave73_dns::try_route_wave73_dns_rpc(rt, cat, loc, method, p),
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

async fn handle_stream_fec_encode(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "stream.fec_encode";
    let (actor, _) = match guard_trusted(rt, cat, loc, step, p).await {
        Ok(v) => v,
        Err(env) => return *env,
    };
    let input = match parse_stream_fec_encode(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let local_peer_id = rt.mesh.read().await.identity().node_id().to_string();
    let owner = owner_filter(&actor);
    let receipt = match rt
        .stream_pipe
        .fec_encode(&rt.wave31.circles, &local_peer_id, owner.as_deref(), input)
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
            "block_id": receipt.block_id,
            "data_shards": receipt.data_shards,
            "parity_shards": receipt.parity_shards,
            "total_shards": receipt.total_shards,
            "shard_bytes": receipt.shard_bytes,
            "redundancy_bps": receipt.redundancy_bps,
            "expires_at_ms": receipt.expires_at_ms,
            "fec_blocks_encoded": receipt.fec_blocks_encoded,
            "shards": jval(&receipt.shards),
        }),
    )
}

async fn handle_stream_fec_recover(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "stream.fec_recover";
    let (actor, _) = match guard_trusted(rt, cat, loc, step, p).await {
        Ok(v) => v,
        Err(env) => return *env,
    };
    let input = match parse_stream_fec_recover(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let local_peer_id = rt.mesh.read().await.identity().node_id().to_string();
    let owner = owner_filter(&actor);
    let receipt = match rt
        .stream_pipe
        .fec_recover(&rt.wave31.circles, &local_peer_id, owner.as_deref(), input)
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
            "block_id": receipt.block_id,
            "data_shards": receipt.data_shards,
            "parity_shards": receipt.parity_shards,
            "recovered": receipt.recovered,
            "received_shards": receipt.received_shards,
            "needed_shards": receipt.needed_shards,
            "missing_data_shards": receipt.missing_data_shards,
            "frames_b64": jval(&receipt.frames_b64),
            "fec_blocks_recovered": receipt.fec_blocks_recovered,
            "fec_shards_recovered": receipt.fec_shards_recovered,
            "inflight_blocks": receipt.inflight_blocks,
        }),
    )
}

async fn handle_stream_probe(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "stream.probe";
    let (actor, _) = match guard_trusted(rt, cat, loc, step, p).await {
        Ok(v) => v,
        Err(env) => return *env,
    };
    let input = match parse_stream_probe(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let owner = owner_filter(&actor);
    let receipt = match run_stream_udp_probe(rt, owner.as_deref(), input).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let fb = &receipt.feedback;
    let sv = rt.cp.status().await.state_version;
    ok_connected(
        cat,
        loc,
        step,
        sv,
        json!({
            "state_version": sv,
            "schema_version": SCHEMA_SOVEREIGN_STREAM_V1,
            "stream_id": fb.stream_id,
            "circle_id": fb.circle_id,
            "target": receipt.target,
            "resolved_addr": receipt.resolved_addr,
            "probe": jval(&receipt.probe),
            "measured_rtt_ms": receipt.measured_rtt_ms,
            "measured_jitter_ms": receipt.measured_jitter_ms,
            "measured_loss_rate_bps": receipt.measured_loss_rate_bps,
            "transport_mode": fb.transport_mode,
            "previous_path": fb.previous_path,
            "active_path": fb.active_path,
            "path_switched": fb.path_switched,
            "path_switches": fb.path_switches,
            "last_path_switch_ms": fb.last_path_switch_ms,
            "recommended_bitrate_kbps": fb.abr.recommended_bitrate_kbps,
            "abr": jval(&fb.abr),
            "lane_depths": jval(&fb.lane_depths),
        }),
    )
}
