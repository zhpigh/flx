//! Wave 55 `flx-link-core` transparent TCP tunnel RPC handlers (`tunnel.open`, `tunnel.close`,
//! `tunnel.list`).
//!
//! Enforces strict `deny_unknown`, `trim`, actor/taint guards (`untrusted_external` hard-rejected),
//! and audit logging. Never accepts `allow_loopback` over RPC.

use std::future::Future;
use std::pin::Pin;

use flx_core::cjson as json;
use flx_core::{GuardrailError, JsonObj, is_valid_identifier_slug, jval};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{ok_connected, parse_trusted_ctx};
use crate::runtime::DaemonRuntime;
use crate::tunnel::guard::{
    contains_control_or_invisible, parse_target_host_port, validate_separate_host_port,
};
use crate::tunnel::{DEFAULT_TUNNEL_TTL_SECS, MAX_TUNNEL_TTL_SECS, TunnelOpenRequest, TunnelVia};

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

const RPC_META_KEYS: &[&str] = &[
    "actor_kind",
    "actor_id",
    "client_plane",
    "qos_class",
    "trust",
    "locale",
];
const OPEN_KEYS: &[&str] = &[
    "target",
    "target_host",
    "target_port",
    "via",
    "via_outbound",
    "via_circle",
    "ttl_secs",
    "owner_app",
    "reason",
];
const CLOSE_KEYS: &[&str] = &["tunnel_id", "id", "reason"];
const LIST_KEYS: &[&str] = &["owner_app"];

fn bad_arg(field: &str, detail: &str) -> GuardrailError {
    GuardrailError::invalid_argument(field, detail)
}

/// Dispatch Wave 55 `tunnel.*` RPC methods.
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

fn validate_actor_kind(p: &Value) -> Result<(), GuardrailError> {
    match p.get("actor_kind") {
        None | Some(Value::Null) => Ok(()),
        Some(Value::String(raw)) => {
            let trimmed = raw.trim();
            if trimmed.eq_ignore_ascii_case("human") || trimmed.eq_ignore_ascii_case("ai") {
                Ok(())
            } else {
                Err(GuardrailError::invalid_argument(
                    "actor_kind",
                    "actor_kind must be human or ai",
                ))
            }
        }
        Some(_) => Err(GuardrailError::invalid_argument(
            "actor_kind",
            "actor_kind must be a string",
        )),
    }
}

fn opt_trimmed_str(obj: &JsonObj<'_>, key: &str) -> Result<Option<String>, GuardrailError> {
    let Some(raw) = obj.opt_str(key)? else {
        return Ok(None);
    };
    if contains_control_or_invisible(&raw) {
        return Err(GuardrailError::invalid_argument(
            key,
            "contains forbidden control or invisible characters",
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(GuardrailError::invalid_argument(key, "cannot be empty"));
    }
    Ok(Some(trimmed.to_string()))
}

fn parse_opt_owner_app(obj: &JsonObj<'_>) -> Result<Option<String>, GuardrailError> {
    match opt_trimmed_str(obj, "owner_app")? {
        Some(app) if app.len() <= 64 && is_valid_identifier_slug(&app) => Ok(Some(app)),
        Some(_) => Err(GuardrailError::invalid_argument(
            "owner_app",
            "owner_app must be a valid identifier slug (<= 64 chars)",
        )),
        None => Ok(None),
    }
}

fn parse_opt_reason(obj: &JsonObj<'_>, default: &str) -> Result<String, GuardrailError> {
    match opt_trimmed_str(obj, "reason")? {
        Some(r) if r.len() <= 256 => Ok(r),
        Some(_) => Err(GuardrailError::invalid_argument(
            "reason",
            "reason must be <= 256 bytes",
        )),
        None => Ok(default.to_string()),
    }
}

fn parse_open_request(
    p: &Value,
    default_owner_app: &str,
) -> Result<(TunnelOpenRequest, String), GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(OPEN_KEYS, RPC_META_KEYS)?;

    let (target_host, target_port) = match (
        obj.opt_str("target")?,
        obj.opt_str("target_host")?,
        obj.opt_u16("target_port")?,
    ) {
        (Some(t), None, None) => parse_target_host_port(&t)?,
        (None, Some(h), Some(port)) => validate_separate_host_port(&h, port)?,
        (Some(_), _, _) => {
            return Err(bad_arg(
                "target",
                "specify target or target_host+target_port",
            ));
        }
        (None, None, _) => {
            return Err(bad_arg(
                "target_host",
                "target or target_host+target_port required",
            ));
        }
        (None, Some(_), None) => {
            return Err(bad_arg("target_port", "target_port (1..=65535) required"));
        }
    };

    let via_s = opt_trimmed_str(&obj, "via")?;
    let via_ob = opt_trimmed_str(&obj, "via_outbound")?;
    let via_circle = opt_trimmed_str(&obj, "via_circle")?;
    if usize::from(via_s.is_some())
        + usize::from(via_ob.is_some())
        + usize::from(via_circle.is_some())
        > 1
    {
        return Err(bad_arg(
            "via",
            "specify at most one of via, via_outbound, or via_circle",
        ));
    }
    let via = if let Some(cid) = via_circle {
        TunnelVia::Circle(cid)
    } else if let Some(ob) = via_ob {
        TunnelVia::parse_selector(&ob)?
    } else if let Some(v) = via_s {
        TunnelVia::parse_selector(&v)?
    } else {
        TunnelVia::Direct
    };

    let ttl_secs = obj.opt_u64("ttl_secs")?.unwrap_or(DEFAULT_TUNNEL_TTL_SECS);
    if ttl_secs == 0 || ttl_secs > MAX_TUNNEL_TTL_SECS {
        return Err(bad_arg(
            "ttl_secs",
            &format!("ttl_secs must be 1..={MAX_TUNNEL_TTL_SECS}"),
        ));
    }

    let owner_app = parse_opt_owner_app(&obj)?.unwrap_or_else(|| default_owner_app.to_string());
    let reason = parse_opt_reason(&obj, "tunnel.open")?;

    Ok((
        TunnelOpenRequest {
            target_host,
            target_port,
            via,
            ttl_secs,
            owner_app,
        },
        reason,
    ))
}

fn parse_close_request(p: &Value) -> Result<(String, String), GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(CLOSE_KEYS, RPC_META_KEYS)?;
    let tid = match (
        opt_trimmed_str(&obj, "tunnel_id")?,
        opt_trimmed_str(&obj, "id")?,
    ) {
        (Some(x), None) | (None, Some(x)) => x,
        (Some(_), Some(_)) => {
            return Err(bad_arg("tunnel_id", "specify tunnel_id or id, not both"));
        }
        (None, None) => return Err(bad_arg("tunnel_id", "tunnel_id is required")),
    };
    if !is_valid_identifier_slug(&tid) {
        return Err(bad_arg("tunnel_id", "invalid tunnel_id slug"));
    }
    Ok((tid, parse_opt_reason(&obj, "tunnel.close")?))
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

    let (req, reason) = match parse_open_request(p, ctx.client_plane.as_str()) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let info = match rt.tunnels.open(rt, req).await {
        Ok(info) => info,
        Err(err) => return err_env(cat, loc, step, err),
    };

    let detail = format!(
        "tunnel_id={},listen={},target={}:{},via={},owner_app={}",
        info.tunnel_id,
        info.listen_addr,
        info.target_host,
        info.target_port,
        info.via,
        info.owner_app
    );
    let sv = match rt
        .cp
        .record_audited_mutation(&actor, "tunnel_open", &reason, detail, &ctx)
        .await
    {
        Ok(sv) => sv,
        Err(err) => {
            let _ = rt.tunnels.close(&info.tunnel_id).await;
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

    let owner_filter = match (|| -> Result<Option<String>, GuardrailError> {
        let obj = JsonObj::from_value(p, true)?;
        obj.deny_unknown(LIST_KEYS, RPC_META_KEYS)?;
        parse_opt_owner_app(&obj)
    })() {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };

    let mut tunnels = rt.tunnels.list().await;
    if let Some(ref owner) = owner_filter {
        tunnels.retain(|t| t.owner_app == *owner);
    }
    let sv = rt.cp.status().await.state_version;
    ok_connected(
        cat,
        loc,
        step,
        sv,
        json!({ "state_version": sv, "count": tunnels.len(), "tunnels": jval(&tunnels) }),
    )
}
