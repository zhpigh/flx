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
use crate::handlers_util::{ok_connected, parse_trusted_ctx};
use crate::runtime::DaemonRuntime;
use crate::tunnel::rpc_parse::{
    parse_close_request, parse_list_owner_app, parse_open_request, validate_actor_kind,
};

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

/// Dispatch Wave 55 / Wave 71 `tunnel.*` RPC methods.
pub(crate) fn try_route_wave55_tunnel_rpc<'a>(
    rt: &'a DaemonRuntime,
    cat: &'a LocaleCatalog,
    loc: &'a str,
    method: &str,
    p: &'a Value,
) -> Option<BoxRpcFuture<'a>> {
    match method {
        "tunnel.open" => Some(Box::pin(handle_tunnel_open(rt, cat, loc, p))),
        "tunnel.close" => Some(Box::pin(handle_tunnel_close(rt, cat, loc, p))),
        "tunnel.list" => Some(Box::pin(handle_tunnel_list(rt, cat, loc, p))),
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

async fn handle_tunnel_open(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "tunnel.open";
    let (actor, ctx) = match guard_trusted_call(
        rt,
        cat,
        loc,
        step,
        p,
        "untrusted_external cannot open transparent tunnels",
    )
    .await
    {
        Ok(v) => v,
        Err(env) => return *env,
    };

    let (req, reason) = match parse_open_request(
        p,
        ctx.client_plane.as_str(),
        ctx.qos_class,
        rt.tunnels.min_max_idle_secs(),
    ) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let info = match rt.tunnels.open(rt, req).await {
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
        .cp
        .record_audited_mutation(&actor, "tunnel_open", &reason, detail, &ctx)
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

    ok_connected(
        cat,
        loc,
        step,
        sv,
        json!({
            "state_version": sv,
            "tunnel_id": info.tunnel_id,
            "listen_addr": info.listen_addr,
            "target_host": info.target_host,
            "target_port": info.target_port,
            "owner_app": info.owner_app,
            "via": info.via,
            "qos_class": info.qos_class,
            "keepalive_secs": info.keepalive_secs,
            "max_idle_secs": info.max_idle_secs,
            "reuse_key": info.reuse_key,
            "via_hops": jval(&info.via_hops),
            "reused": info.reused,
            "last_activity_ms": info.last_activity_ms,
            "expires_at": info.expires_at,
            "tunnel": jval(&info),
        }),
    )
}

async fn handle_tunnel_close(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "tunnel.close";
    let (actor, ctx) = match guard_trusted_call(
        rt,
        cat,
        loc,
        step,
        p,
        "untrusted_external cannot close transparent tunnels",
    )
    .await
    {
        Ok(v) => v,
        Err(env) => return *env,
    };

    let (tunnel_id, reason) = match parse_close_request(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    if !rt.tunnels.close(&tunnel_id).await {
        return err_env(cat, loc, step, GuardrailError::not_found(&tunnel_id));
    }

    let detail = format!("tunnel_id={tunnel_id}");
    let sv = match rt
        .cp
        .record_audited_mutation(&actor, "tunnel_close", &reason, detail, &ctx)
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
        json!({ "state_version": sv, "tunnel_id": tunnel_id, "closed": true }),
    )
}

async fn handle_tunnel_list(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "tunnel.list";
    if let Err(env) = guard_trusted_call(
        rt,
        cat,
        loc,
        step,
        p,
        "untrusted_external cannot list transparent tunnels",
    )
    .await
    {
        return *env;
    }

    let owner_filter = match parse_list_owner_app(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };

    let mut tunnels = rt.tunnels.list().await;
    if let Some(ref owner) = owner_filter {
        tunnels.retain(|t| t.owner_app == *owner);
    }
    let idle_reaped = rt.tunnels.idle_reaped_count();
    let sv = rt.cp.status().await.state_version;
    ok_connected(
        cat,
        loc,
        step,
        sv,
        json!({
            "state_version": sv,
            "count": tunnels.len(),
            "idle_reaped": idle_reaped,
            "tunnels": jval(&tunnels),
        }),
    )
}
