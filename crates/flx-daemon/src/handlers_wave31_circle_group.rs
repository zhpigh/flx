//! Wave 31A-Core Daemon RPC router, shared `Wave31State`, strict JSON param parser,
//! and sovereign multi-circle handlers (`circle.list/create/toggle/set_vpn_share/add_bridge`).

use std::future::Future;
use std::pin::Pin;

use flx_core::{
    Actor, GuardrailError, MultiExitPlanner, OutboundGroupStore, PlaneContext,
    parse_strict_json_str,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use flx_mesh::{BridgeRule, CircleError, CircleManager, VpnSharePolicy};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use tokio::sync::RwLock;

use crate::handlers::err_env;
use crate::handlers_ops::parse_plane_context;
use crate::handlers_util::{invalid_arg_env, ok_connected};
use crate::handlers_wave18_pair::require_human_trusted;
use crate::handlers_wave31_group::{
    handle_group_delete, handle_group_list, handle_group_select_pool, handle_group_toggle,
    handle_group_upsert, handle_route_active_exits,
};
use crate::runtime::DaemonRuntime;

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

const RPC_META_KEYS: &[&str] = &[
    "actor_kind",
    "actor_id",
    "client_plane",
    "qos_class",
    "trust",
    "locale",
];

/// Shared Wave 31A-Core kernel state attached to `DaemonRuntime`.
#[derive(Debug, Default)]
pub struct Wave31State {
    pub circles: RwLock<CircleManager>,
    pub groups: RwLock<OutboundGroupStore>,
    pub planner: RwLock<MultiExitPlanner>,
}

/// Dispatch Wave 31A-Core RPC methods; returns `None` for non-Wave-31 methods.
pub(crate) fn try_route_wave31_rpc<'a>(
    rt: &'a DaemonRuntime,
    cat: &'a LocaleCatalog,
    loc: &'a str,
    method: &str,
    p: &'a Value,
) -> Option<BoxRpcFuture<'a>> {
    match method {
        "circle.list" => Some(Box::pin(handle_circle_list(rt, cat, loc, p))),
        "circle.create" => Some(Box::pin(handle_circle_create(rt, cat, loc, p))),
        "circle.toggle" => Some(Box::pin(handle_circle_toggle(rt, cat, loc, p))),
        "circle.set_vpn_share" => Some(Box::pin(handle_circle_set_vpn_share(rt, cat, loc, p))),
        "circle.add_bridge" => Some(Box::pin(handle_circle_add_bridge(rt, cat, loc, p))),
        "group.list" => Some(Box::pin(handle_group_list(rt, cat, loc, p))),
        "group.upsert" => Some(Box::pin(handle_group_upsert(rt, cat, loc, p))),
        "group.toggle" => Some(Box::pin(handle_group_toggle(rt, cat, loc, p))),
        "group.delete" => Some(Box::pin(handle_group_delete(rt, cat, loc, p))),
        "group.select_pool" => Some(Box::pin(handle_group_select_pool(rt, cat, loc, p))),
        "route.active_exits" => Some(Box::pin(handle_route_active_exits(rt, cat, loc, p))),
        _ => None,
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EmptyDto {}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateCircleDto {
    circle_id: String,
    display_name: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ToggleCircleDto {
    circle_id: String,
    enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SetVpnShareDto {
    circle_id: String,
    mode: String,
    #[serde(default)]
    target_group_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AddBridgeDto {
    src_circle: String,
    src_peer: String,
    dst_circle: String,
    dst_peer: String,
    dst_port: u16,
}

pub(crate) fn parse_strict_params<T: DeserializeOwned>(
    p: &Value,
    allow_null: bool,
) -> Result<T, GuardrailError> {
    let mut cleaned = Map::new();
    match p {
        Value::Null if allow_null => {}
        Value::Object(map) => {
            for (k, v) in map {
                if !RPC_META_KEYS.contains(&k.as_str()) {
                    cleaned.insert(k.clone(), v.clone());
                }
            }
        }
        _ => {
            return Err(GuardrailError::invalid_argument(
                "params",
                "params must be a JSON object",
            ));
        }
    }
    let raw = serde_json::to_string(&Value::Object(cleaned))
        .map_err(|e| GuardrailError::invalid_argument("params", &e.to_string()))?;
    parse_strict_json_str::<T>(&raw)
        .map_err(|e| GuardrailError::invalid_argument("params", &e.to_string()))
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn audit_and_ok(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    actor: &Actor,
    ctx: &PlaneContext,
    action: &str,
    step_id: &str,
    detail: String,
    mut facts: Value,
) -> ResponseEnvelope {
    match rt
        .cp
        .record_audited_mutation(actor, action, step_id, detail, ctx)
        .await
    {
        Ok(sv) => {
            if let Some(obj) = facts.as_object_mut() {
                obj.insert("state_version".to_string(), json!(sv));
            }
            ok_connected(cat, loc, step_id, sv, facts)
        }
        Err(err) => err_env(cat, loc, step_id, err),
    }
}

fn map_circle_err(err: CircleError) -> GuardrailError {
    match err {
        CircleError::CircleNotFound(id) => GuardrailError::not_found(&id),
        CircleError::CircleAlreadyExists(id) => {
            GuardrailError::conflict(&format!("circle '{id}' already exists"))
        }
        CircleError::HumanActorRequired(op) => {
            GuardrailError::unauthorized(op, "human actor required")
        }
        other => GuardrailError::invalid_argument("circle", &other.to_string()),
    }
}

async fn handle_circle_list(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    if let Err(err) = parse_plane_context(p) {
        return err_env(cat, loc, "circle.list", err);
    }
    if let Err(err) = parse_strict_params::<EmptyDto>(p, true) {
        return err_env(cat, loc, "circle.list", err);
    }
    let sv = rt.cp.status().await.state_version;
    let mgr = rt.wave31.circles.read().await;
    ok_connected(
        cat,
        loc,
        "circle.list",
        sv,
        json!({ "state_version": sv, "circles": mgr.list_circles(), "bridges": mgr.list_bridges() }),
    )
}

async fn handle_circle_create(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let (actor, ctx) = match require_human_trusted(rt, "circle.create", p).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, "circle.create", err),
    };
    let dto: CreateCircleDto = match parse_strict_params(p, false) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, "circle.create", err),
    };
    let view = match rt.wave31.circles.write().await.create_circle(
        &dto.circle_id,
        &dto.display_name,
        &actor,
    ) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, "circle.create", map_circle_err(err)),
    };
    let detail = format!("circle_id={},subnet={}", view.circle_id, view.subnet_cidr);
    audit_and_ok(
        rt,
        cat,
        loc,
        &actor,
        &ctx,
        "circle_create",
        "circle.create",
        detail,
        json!({ "circle": view }),
    )
    .await
}

async fn handle_circle_toggle(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let (actor, ctx) = match require_human_trusted(rt, "circle.toggle", p).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, "circle.toggle", err),
    };
    let dto: ToggleCircleDto = match parse_strict_params(p, false) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, "circle.toggle", err),
    };
    let view =
        match rt
            .wave31
            .circles
            .write()
            .await
            .toggle_circle(&dto.circle_id, dto.enabled, &actor)
        {
            Ok(v) => v,
            Err(err) => return err_env(cat, loc, "circle.toggle", map_circle_err(err)),
        };
    let detail = format!("circle_id={},enabled={}", view.circle_id, view.enabled);
    audit_and_ok(
        rt,
        cat,
        loc,
        &actor,
        &ctx,
        "circle_toggle",
        "circle.toggle",
        detail,
        json!({ "circle": view }),
    )
    .await
}

async fn handle_circle_set_vpn_share(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let (actor, ctx) = match require_human_trusted(rt, "circle.set_vpn_share", p).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, "circle.set_vpn_share", err),
    };
    let dto: SetVpnShareDto = match parse_strict_params(p, false) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, "circle.set_vpn_share", err),
    };
    let policy = match (
        dto.mode.trim().to_ascii_lowercase().as_str(),
        dto.target_group_id,
    ) {
        ("disabled", _) => VpnSharePolicy::Disabled,
        ("exit_only", Some(gid)) => VpnSharePolicy::ExitOnly {
            target_group_id: gid,
        },
        ("full_sub_sync", Some(gid)) => VpnSharePolicy::FullSubSync {
            target_group_id: gid,
        },
        ("exit_only" | "full_sub_sync", None) => {
            return invalid_arg_env(
                cat,
                loc,
                "circle.set_vpn_share",
                "target_group_id",
                "target_group_id is required when VPN share is enabled",
            );
        }
        _ => {
            return invalid_arg_env(
                cat,
                loc,
                "circle.set_vpn_share",
                "mode",
                "mode must be disabled, exit_only, or full_sub_sync",
            );
        }
    };
    let view =
        match rt
            .wave31
            .circles
            .write()
            .await
            .set_vpn_share_policy(&dto.circle_id, policy, &actor)
        {
            Ok(v) => v,
            Err(err) => return err_env(cat, loc, "circle.set_vpn_share", map_circle_err(err)),
        };
    let detail = format!(
        "circle_id={},mode={}",
        view.circle_id,
        view.vpn_share_policy.mode_str()
    );
    audit_and_ok(
        rt,
        cat,
        loc,
        &actor,
        &ctx,
        "circle_set_vpn_share",
        "circle.set_vpn_share",
        detail,
        json!({ "circle": view }),
    )
    .await
}

async fn handle_circle_add_bridge(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let (actor, ctx) = match require_human_trusted(rt, "circle.add_bridge", p).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, "circle.add_bridge", err),
    };
    let dto: AddBridgeDto = match parse_strict_params(p, false) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, "circle.add_bridge", err),
    };
    let rule = BridgeRule {
        src_circle: dto.src_circle,
        src_peer: dto.src_peer,
        dst_circle: dto.dst_circle,
        dst_peer: dto.dst_peer,
        dst_port: dto.dst_port,
    };
    let added = match rt
        .wave31
        .circles
        .write()
        .await
        .add_bridge_rule(rule, &actor)
    {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, "circle.add_bridge", map_circle_err(err)),
    };
    let detail = format!(
        "{}->{} port={}",
        added.src_circle, added.dst_circle, added.dst_port
    );
    audit_and_ok(
        rt,
        cat,
        loc,
        &actor,
        &ctx,
        "circle_add_bridge",
        "circle.add_bridge",
        detail,
        json!({ "bridge": added }),
    )
    .await
}
