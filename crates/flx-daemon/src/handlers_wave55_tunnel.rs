//! Wave 55 / Wave 71 `flx-link-core` transparent TCP tunnel RPC handlers (`tunnel.open`,
//! `tunnel.close`, `tunnel.list`).
//!
//! Enforces strict `deny_unknown`, `trim`, actor/taint guards (`untrusted_external` hard-rejected),
//! multi-hop SSRF/circle validation, keepalive/idle/`reuse_key` policies, and audit logging.
//! Never accepts `allow_loopback` over RPC.

use std::future::Future;
use std::pin::Pin;

use flx_core::cjson as json;
use flx_core::{GuardrailError, jval};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{merge_facts, ok_connected};
use crate::runtime::DaemonRuntime;
use crate::tunnel::rpc_parse::{parse_close_request, parse_list_owner_app, parse_open_request};

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

/// Dispatch Wave 55 / Wave 71 `tunnel.*` RPC methods.
pub(crate) fn try_route_wave55_tunnel_rpc<'a>(
    rt: &'a DaemonRuntime,
    cat: &'a LocaleCatalog,
    loc: &'a str,
    method: &str,
    p: &'a Value,
) -> Option<BoxRpcFuture<'a>> {
    let op = match method {
        "tunnel.open" => 0,
        "tunnel.close" => 1,
        "tunnel.list" => 2,
        _ => return None,
    };
    Some(Box::pin(handle_tunnel_rpc(op, rt, cat, loc, p)))
}

async fn handle_tunnel_rpc(
    op: u8,
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let (step, deny) = match op {
        0 => (
            "tunnel.open",
            "untrusted_external cannot open transparent tunnels",
        ),
        1 => (
            "tunnel.close",
            "untrusted_external cannot close transparent tunnels",
        ),
        _ => (
            "tunnel.list",
            "untrusted_external cannot list transparent tunnels",
        ),
    };
    let (actor, ctx) = match rt.guard_trusted(cat, loc, step, p, deny).await {
        Ok(v) => v,
        Err(env) => return *env,
    };
    match op {
        0 => {
            let (req, reason) = match parse_open_request(
                p,
                ctx.client_plane.as_str(),
                ctx.qos_class,
                rt.tunnels.min_max_idle_secs(),
            ) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let info = match Box::pin(rt.tunnels.open(rt, req)).await {
                Ok(info) => info,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let detail = format!(
                "tunnel_id={},listen={},target={}:{},via={},qos={},hops={},reused={},owner_app={}",
                info.tunnel_id,
                info.listen_addr,
                info.target_host,
                info.target_port,
                info.via,
                info.qos_class.as_str(),
                info.via_hops.len(),
                info.reused,
                info.owner_app
            );
            let sv = match rt
                .audit_mutation(&actor, "tunnel_open", &reason, detail, &ctx)
                .await
            {
                Ok(sv) => sv,
                Err(err) => {
                    if !info.reused {
                        let _ = rt.tunnels.close(&info.tunnel_id).await;
                    }
                    return err_env(cat, loc, step, err);
                }
            };
            let jv = jval(&info);
            ok_connected(
                cat,
                loc,
                step,
                sv,
                merge_facts(sv, None, jv.clone(), &[("tunnel", jv)], &["reuse_key"]),
            )
        }
        1 => {
            let (tunnel_id, reason) = match parse_close_request(p) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            if !rt.tunnels.close(&tunnel_id).await {
                return err_env(cat, loc, step, GuardrailError::not_found(&tunnel_id));
            }
            let detail = format!("tunnel_id={tunnel_id}");
            match rt
                .audit_mutation(&actor, "tunnel_close", &reason, detail, &ctx)
                .await
            {
                Ok(sv) => ok_connected(
                    cat,
                    loc,
                    step,
                    sv,
                    json!({ "state_version": sv, "tunnel_id": tunnel_id, "closed": true }),
                ),
                Err(err) => err_env(cat, loc, step, err),
            }
        }
        _ => {
            let owner_filter = match parse_list_owner_app(p) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let mut tunnels = rt.tunnels.list().await;
            if let Some(ref owner) = owner_filter {
                tunnels.retain(|t| t.owner_app == *owner);
            }
            let idle_reaped = rt.tunnels.idle_reaped_count();
            let sv = rt.state_version().await;
            ok_connected(
                cat,
                loc,
                step,
                sv,
                json!({
                    "state_version": sv,
                    "count": tunnels.len(),
                    "idle_reaped": idle_reaped,
                    "tunnels": &tunnels,
                }),
            )
        }
    }
}
