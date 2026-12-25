//! Wave 73 `stream_pipe` FEC & real UDP probe RPC handlers:
//! `stream.fec_encode`, `stream.fec_recover`, and `stream.probe`.
//!
//! Enforces `0600` UDS auth, `deny_unknown`, strict `trim`, `untrusted_external` fail-closed
//! rejection, real `local_peer_id` circle MAC verification, SSRF/circle target guards, and
//! zero payload logging.

use std::future::Future;
use std::pin::Pin;

use flx_core::cjson as json;
use flx_core::jval;
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{merge_facts, ok_connected};
use crate::runtime::DaemonRuntime;
use crate::stream_pipe::rpc_parse_w73::{
    parse_stream_fec_encode, parse_stream_fec_recover, parse_stream_probe,
};
use crate::stream_pipe::{SCHEMA_SOVEREIGN_STREAM_V1, run_stream_udp_probe};

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

/// Dispatch Wave 73 `stream.fec_encode` / `stream.fec_recover` / `stream.probe` RPC methods.
pub(crate) fn try_route_wave73_stream_rpc<'a>(
    rt: &'a DaemonRuntime,
    cat: &'a LocaleCatalog,
    loc: &'a str,
    method: &str,
    p: &'a Value,
) -> Option<BoxRpcFuture<'a>> {
    let op = match method {
        "stream.fec_encode" => 0,
        "stream.fec_recover" => 1,
        "stream.probe" => 2,
        _ => {
            return crate::handlers_wave73_dns::try_route_wave73_dns_rpc(rt, cat, loc, method, p);
        }
    };
    Some(Box::pin(handle_stream_w73_rpc(op, rt, cat, loc, p)))
}

async fn handle_stream_w73_rpc(
    op: u8,
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = match op {
        0 => "stream.fec_encode",
        1 => "stream.fec_recover",
        _ => "stream.probe",
    };
    let (actor, _) = match rt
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
            let input = match parse_stream_fec_encode(p) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let local_peer_id = rt.local_peer_id().await;
            let receipt = match Box::pin(rt.stream_pipe.fec_encode(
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
                    Some(SCHEMA_SOVEREIGN_STREAM_V1),
                    jval(&receipt),
                    &[],
                    &[],
                ),
            )
        }
        1 => {
            let input = match parse_stream_fec_recover(p) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let local_peer_id = rt.local_peer_id().await;
            let receipt = match Box::pin(rt.stream_pipe.fec_recover(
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
                    Some(SCHEMA_SOVEREIGN_STREAM_V1),
                    jval(&receipt),
                    &[],
                    &[],
                ),
            )
        }
        _ => {
            let input = match parse_stream_probe(p) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let receipt = match Box::pin(run_stream_udp_probe(rt, owner.as_deref(), input)).await {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let fb = &receipt.feedback;
            let sv = rt.state_version().await;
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
                    "probe": &receipt.probe,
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
                    "abr": &fb.abr,
                    "lane_depths": &fb.lane_depths,
                }),
            )
        }
    }
}
