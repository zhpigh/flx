//! Wave 31A-Core Daemon RPC router, shared `Wave31State`,
//! and sovereign multi-circle handlers (`circle.list/create/toggle/set_vpn_share/add_bridge`).

#[path = "handlers_wave31_dto.rs"]
pub(crate) mod dto;

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

use flx_core::cjson as json;
use flx_core::{GuardrailError, MultiExitPlanner, OutboundGroupStore, is_valid_identifier_slug};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use flx_mesh::{BridgeRule, CircleExitFailover, CircleManager, VpnSharePolicy};
use serde_json::Value;
use tokio::sync::RwLock;

use crate::handlers::err_env;
use crate::handlers_util::{invalid_arg_env, ok_connected};
use crate::handlers_wave18_pair::require_human_trusted;
use crate::handlers_wave31_circle_group::dto::{
    AddBridgeDto, CreateCircleDto, EmptyDto, SetVpnShareDto, ToggleCircleDto, audit_and_ok,
    check_trusted_read, map_circle_err, parse_strict_params,
};
use crate::handlers_wave31_group::{
    handle_group_delete, handle_group_list, handle_group_select_pool, handle_group_toggle,
    handle_group_upsert, handle_route_active_exits,
};
use crate::handlers_wave39_ladder::handle_route_ladder_status;
use crate::handlers_wave79_exit_failover::handle_circle_exit_failover;
use crate::handlers_wave81_mesh_path::try_route_wave81_mesh_path_rpc;
use crate::handlers_wave81_mesh_path_state::MeshPathTracker;
use crate::runtime::DaemonRuntime;

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

/// Shared Wave 31A-Core kernel state attached to `DaemonRuntime`.
#[derive(Debug, Default)]
pub struct Wave31State {
    pub circles: RwLock<CircleManager>,
    pub exit_failover: RwLock<CircleExitFailover>,
    pub mesh_path: RwLock<MeshPathTracker>,
    pub app_rule_executables: RwLock<BTreeMap<String, String>>,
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
        "circle.exit_failover" => Some(Box::pin(handle_circle_exit_failover(rt, cat, loc, p))),
        "group.list" => Some(Box::pin(handle_group_list(rt, cat, loc, p))),
        "group.upsert" => Some(Box::pin(handle_group_upsert(rt, cat, loc, p))),
        "group.toggle" => Some(Box::pin(handle_group_toggle(rt, cat, loc, p))),
        "group.delete" => Some(Box::pin(handle_group_delete(rt, cat, loc, p))),
        "group.select_pool" => Some(Box::pin(handle_group_select_pool(rt, cat, loc, p))),
        "route.active_exits" => Some(Box::pin(handle_route_active_exits(rt, cat, loc, p))),
        "route.ladder_status" => Some(Box::pin(handle_route_ladder_status(rt, cat, loc, p))),
        _ => try_route_wave81_mesh_path_rpc(rt, cat, loc, method, p),
    }
}

async fn handle_circle_list(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    if let Some(env) = check_trusted_read(rt, cat, loc, "circle.list", p).await {
        return env;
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
    if dto.mode.is_empty() || dto.mode.trim() != dto.mode {
        return invalid_arg_env(
            cat,
            loc,
            "circle.set_vpn_share",
            "mode",
            "mode must not be empty or contain surrounding whitespace",
        );
    }
    let policy = match (dto.mode.to_ascii_lowercase().as_str(), dto.target_group_id) {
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
    // Global lock order: circles -> groups (deadlock-free).
    let view = {
        let mut circles = rt.wave31.circles.write().await;
        let groups = rt.wave31.groups.read().await;
        if let Some(gid) = policy.target_group_id() {
            if !is_valid_identifier_slug(gid) {
                return invalid_arg_env(
                    cat,
                    loc,
                    "circle.set_vpn_share",
                    "target_group_id",
                    "invalid target_group_id slug",
                );
            }
            if groups.get_group(gid).is_none() {
                return err_env(
                    cat,
                    loc,
                    "circle.set_vpn_share",
                    GuardrailError::not_found(gid),
                );
            }
        }
        match circles.set_vpn_share_policy(&dto.circle_id, policy, &actor) {
            Ok(v) => v,
            Err(err) => return err_env(cat, loc, "circle.set_vpn_share", map_circle_err(err)),
        }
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
