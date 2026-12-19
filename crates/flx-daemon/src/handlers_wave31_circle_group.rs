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
use crate::handlers_util::ok_connected;
use crate::handlers_wave18_pair::require_human_trusted;
use crate::handlers_wave31_circle_group::dto::{
    AddBridgeDto, CreateCircleDto, EmptyDto, SetVpnShareDto, ToggleCircleDto, audit_and_ok,
    check_trusted_read, map_circle_err, parse_strict_params,
};
use crate::handlers_wave31_group::{
    handle_group_list, handle_group_write, handle_route_active_exits,
};
use crate::handlers_wave39_ladder::handle_route_ladder_status;
use crate::handlers_wave79_exit_failover::handle_circle_exit_failover;
use crate::handlers_wave81_mesh_path::try_route_wave81_mesh_path_rpc;
use crate::handlers_wave81_mesh_path_state::MeshPathTracker;
use crate::handlers_wave89b_auto_evolve::handle_route_evolve_rpc;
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
        "circle.create" => Some(Box::pin(handle_circle_write(rt, cat, loc, 0, p))),
        "circle.toggle" => Some(Box::pin(handle_circle_write(rt, cat, loc, 1, p))),
        "circle.set_vpn_share" => Some(Box::pin(handle_circle_write(rt, cat, loc, 2, p))),
        "circle.add_bridge" => Some(Box::pin(handle_circle_write(rt, cat, loc, 3, p))),
        "circle.exit_failover" => Some(Box::pin(handle_circle_exit_failover(rt, cat, loc, p))),
        "group.list" => Some(Box::pin(handle_group_list(rt, cat, loc, p))),
        "group.upsert" => Some(Box::pin(handle_group_write(rt, cat, loc, 0, p))),
        "group.toggle" => Some(Box::pin(handle_group_write(rt, cat, loc, 1, p))),
        "group.delete" => Some(Box::pin(handle_group_write(rt, cat, loc, 2, p))),
        "group.select_pool" => Some(Box::pin(handle_group_write(rt, cat, loc, 3, p))),
        "route.active_exits" => Some(Box::pin(handle_route_active_exits(rt, cat, loc, p))),
        "route.ladder_status" => Some(Box::pin(handle_route_ladder_status(rt, cat, loc, p))),
        "route.evolve_status" => Some(Box::pin(handle_route_evolve_rpc(rt, cat, loc, 0, p))),
        "route.evolve_observe" => Some(Box::pin(handle_route_evolve_rpc(rt, cat, loc, 1, p))),
        "route.evolve_reset" => Some(Box::pin(handle_route_evolve_rpc(rt, cat, loc, 2, p))),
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
    let sv = rt.state_version().await;
    let mgr = rt.wave31.circles.read().await;
    ok_connected(
        cat,
        loc,
        "circle.list",
        sv,
        json!({ "state_version": sv, "circles": mgr.list_circles(), "bridges": mgr.list_bridges() }),
    )
}

#[inline(never)]
fn parse_vpn_share_policy(dto: SetVpnShareDto) -> Result<(String, VpnSharePolicy), GuardrailError> {
    if dto.mode.is_empty() || dto.mode.trim() != dto.mode {
        return Err(GuardrailError::invalid_argument(
            "mode",
            "mode must not be empty or contain surrounding whitespace",
        ));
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
            return Err(GuardrailError::invalid_argument(
                "target_group_id",
                "target_group_id is required when VPN share is enabled",
            ));
        }
        _ => {
            return Err(GuardrailError::invalid_argument(
                "mode",
                "mode must be disabled, exit_only, or full_sub_sync",
            ));
        }
    };
    Ok((dto.circle_id, policy))
}

/// Unified single-state-machine human-only write handler for `circle.create` (0),
/// `circle.toggle` (1), `circle.set_vpn_share` (2), and `circle.add_bridge` (3).
async fn handle_circle_write(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    op: u8,
    p: &Value,
) -> ResponseEnvelope {
    let (step, action) = match op {
        0 => ("circle.create", "circle_create"),
        1 => ("circle.toggle", "circle_toggle"),
        2 => ("circle.set_vpn_share", "circle_set_vpn_share"),
        _ => ("circle.add_bridge", "circle_add_bridge"),
    };
    let (actor, ctx) = match require_human_trusted(rt, step, p).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let res: Result<(String, Value), GuardrailError> = match op {
        0 => match parse_strict_params::<CreateCircleDto>(p, false) {
            Ok(dto) => rt
                .wave31
                .circles
                .write()
                .await
                .create_circle(&dto.circle_id, &dto.display_name, &actor)
                .map_err(map_circle_err)
                .map(|v| {
                    let d = format!("circle_id={},subnet={}", v.circle_id, v.subnet_cidr);
                    (d, json!({ "circle": v }))
                }),
            Err(e) => Err(e),
        },
        1 => match parse_strict_params::<ToggleCircleDto>(p, false) {
            Ok(dto) => rt
                .wave31
                .circles
                .write()
                .await
                .toggle_circle(&dto.circle_id, dto.enabled, &actor)
                .map_err(map_circle_err)
                .map(|v| {
                    let d = format!("circle_id={},enabled={}", v.circle_id, v.enabled);
                    (d, json!({ "circle": v }))
                }),
            Err(e) => Err(e),
        },
        2 => match parse_strict_params::<SetVpnShareDto>(p, false).and_then(parse_vpn_share_policy)
        {
            Ok((cid, policy)) => {
                // Global lock order: circles -> groups (deadlock-free).
                let mut circles = rt.wave31.circles.write().await;
                let groups = rt.wave31.groups.read().await;
                let check = if let Some(gid) = policy.target_group_id() {
                    if !is_valid_identifier_slug(gid) {
                        Err(GuardrailError::invalid_argument(
                            "target_group_id",
                            "invalid target_group_id slug",
                        ))
                    } else if groups.get_group(gid).is_none() {
                        Err(GuardrailError::not_found(gid))
                    } else {
                        Ok(())
                    }
                } else {
                    Ok(())
                };
                check.and_then(|()| {
                    circles
                        .set_vpn_share_policy(&cid, policy, &actor)
                        .map_err(map_circle_err)
                        .map(|v| {
                            let d = format!(
                                "circle_id={},mode={}",
                                v.circle_id,
                                v.vpn_share_policy.mode_str()
                            );
                            (d, json!({ "circle": v }))
                        })
                })
            }
            Err(e) => Err(e),
        },
        _ => match parse_strict_params::<AddBridgeDto>(p, false) {
            Ok(dto) => {
                let rule = BridgeRule {
                    src_circle: dto.src_circle,
                    src_peer: dto.src_peer,
                    dst_circle: dto.dst_circle,
                    dst_peer: dto.dst_peer,
                    dst_port: dto.dst_port,
                };
                rt.wave31
                    .circles
                    .write()
                    .await
                    .add_bridge_rule(rule, &actor)
                    .map_err(map_circle_err)
                    .map(|a| {
                        let d = format!("{}->{} port={}", a.src_circle, a.dst_circle, a.dst_port);
                        (d, json!({ "bridge": a }))
                    })
            }
            Err(e) => Err(e),
        },
    };
    let (detail, facts) = match res {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    audit_and_ok(rt, cat, loc, &actor, &ctx, action, step, detail, facts).await
}
