//! V1 Private Mesh Subnet Router RPC handlers (`mesh.subnet_list`, `mesh.subnet_set`, `mesh.subnet_approve`).

use std::net::IpAddr;

use flx_core::cjson as json;
use flx_core::{GuardrailError, JsonObj};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use flx_mesh::MeshDevicePatch;
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{RPC_META_KEYS, ok_connected};
use crate::handlers_v1_mesh::parse_str_array;
use crate::handlers_wave18_pair::{now_unix_secs, require_human_trusted};
use crate::runtime::DaemonRuntime;

pub(crate) async fn handle_mesh_subnet_rpc(
    op: u8,
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    match op {
        0 => Box::pin(handle_mesh_subnet_list(rt, cat, loc, p)).await,
        1 => Box::pin(handle_mesh_subnet_set(rt, cat, loc, p)).await,
        _ => Box::pin(handle_mesh_subnet_approve(rt, cat, loc, p)).await,
    }
}

async fn handle_mesh_subnet_list(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "mesh.subnet_list";
    if let Some(env) = rt.guard_trusted_read(cat, loc, STEP, p).await {
        return env;
    }
    if let Err(err) = JsonObj::from_value(p, true).and_then(|o| o.deny_unknown(&[], RPC_META_KEYS))
    {
        return err_env(cat, loc, STEP, err);
    }
    let sv = rt.state_version().await;
    let (routes, approved_routes, local_shared, local_cidrs) = {
        let mesh = rt.mesh.read().await;
        (
            mesh.subnet_guard.list_all(),
            mesh.subnet_guard.list_approved(),
            mesh.self_profile.share_local_subnet,
            mesh.self_profile.subnet_cidrs.clone(),
        )
    };
    ok_connected(
        cat,
        loc,
        STEP,
        sv,
        json!({
            "state_version": sv,
            "routes": routes,
            "approved_routes": approved_routes,
            "share_local_subnet": local_shared,
            "local_subnet_cidrs": local_cidrs,
        }),
    )
}

async fn handle_mesh_subnet_set(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "mesh.subnet_set";
    let (actor, ctx) = match require_human_trusted(rt, STEP, p).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let obj = match JsonObj::from_value(p, false) {
        Ok(o) => o,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    if let Err(err) = obj.deny_unknown(
        &[
            "gateway_peer_id",
            "peer_id",
            "gateway_virtual_ip",
            "cidr",
            "cidrs",
            "metric",
            "action",
            "share_local_subnet",
        ],
        RPC_META_KEYS,
    ) {
        return err_env(cat, loc, STEP, err);
    }

    let gateway_peer = obj
        .opt_str("gateway_peer_id")
        .ok()
        .flatten()
        .or_else(|| obj.opt_str("peer_id").ok().flatten());
    let cidr_opt = match obj.opt_str("cidr") {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let action = obj
        .opt_str("action")
        .ok()
        .flatten()
        .unwrap_or_else(|| "advertise".to_string())
        .to_ascii_lowercase();
    let now = now_unix_secs();

    if let (Some(gw), Some(cidr)) = (gateway_peer.as_deref(), cidr_opt.as_deref()) {
        let gw_vip: IpAddr = match obj.opt_str("gateway_virtual_ip") {
            Ok(Some(s)) => match s.trim().parse() {
                Ok(ip) => ip,
                Err(_) => {
                    return err_env(
                        cat,
                        loc,
                        STEP,
                        GuardrailError::invalid_argument("gateway_virtual_ip", "invalid IP"),
                    );
                }
            },
            Ok(None) => IpAddr::from([100, 64, 0, 2]),
            Err(err) => return err_env(cat, loc, STEP, err),
        };
        let metric = obj
            .opt_u64("metric")
            .ok()
            .flatten()
            .and_then(|v| u16::try_from(v).ok())
            .unwrap_or(100);

        let (route, all_routes) = {
            let mut mesh = rt.mesh.write().await;
            let res = match action.as_str() {
                "revoke" => mesh.subnet_guard.revoke_route(gw, cidr, now),
                "reject" => mesh.subnet_guard.reject_route(gw, cidr, now),
                _ => {
                    mesh.subnet_guard.set_peer_trusted(gw, true);
                    mesh.subnet_guard
                        .advertise_route(gw, gw_vip, cidr, metric, now)
                }
            };
            match res {
                Ok(r) => (r, mesh.subnet_guard.list_all()),
                Err(e) => {
                    return err_env(
                        cat,
                        loc,
                        STEP,
                        GuardrailError::invalid_argument("cidr", &e.to_string()),
                    );
                }
            }
        };
        let detail = format!(
            "gateway={},cidr={},action={action}",
            route.gateway_peer_id, route.cidr
        );
        return match rt
            .audit_mutation(&actor, "mesh_subnet_set", STEP, detail, &ctx)
            .await
        {
            Ok(sv) => ok_connected(
                cat,
                loc,
                STEP,
                sv,
                json!({ "state_version": sv, "route": route, "routes": all_routes }),
            ),
            Err(err) => err_env(cat, loc, STEP, err),
        };
    }

    let cidrs = match parse_str_array(&obj, "cidrs") {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let share_local = match obj.opt_bool("share_local_subnet") {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let updated = {
        let mut mesh = rt.mesh.write().await;
        let patch = MeshDevicePatch {
            share_local_subnet: share_local.or_else(|| cidrs.as_ref().map(|c| !c.is_empty())),
            subnet_cidrs: cidrs,
            ..Default::default()
        };
        match mesh.update_device_profile("self", patch) {
            Ok(p) => p,
            Err(e) => {
                return err_env(
                    cat,
                    loc,
                    STEP,
                    GuardrailError::invalid_argument("cidrs", &e.to_string()),
                );
            }
        }
    };
    let detail = format!(
        "self_share={},count={}",
        updated.share_local_subnet,
        updated.subnet_cidrs.len()
    );
    match rt
        .audit_mutation(&actor, "mesh_subnet_set", STEP, detail, &ctx)
        .await
    {
        Ok(sv) => ok_connected(
            cat,
            loc,
            STEP,
            sv,
            json!({
                "state_version": sv,
                "share_local_subnet": updated.share_local_subnet,
                "local_subnet_cidrs": updated.subnet_cidrs,
            }),
        ),
        Err(err) => err_env(cat, loc, STEP, err),
    }
}

async fn handle_mesh_subnet_approve(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "mesh.subnet_approve";
    let (actor, ctx) = match require_human_trusted(rt, STEP, p).await {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let obj = match JsonObj::from_value(p, false) {
        Ok(o) => o,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    if let Err(err) = obj.deny_unknown(
        &["gateway_peer_id", "peer_id", "cidr", "approve"],
        RPC_META_KEYS,
    ) {
        return err_env(cat, loc, STEP, err);
    }
    let gw = match obj
        .opt_str("gateway_peer_id")
        .ok()
        .flatten()
        .or_else(|| obj.opt_str("peer_id").ok().flatten())
    {
        Some(v) if !v.trim().is_empty() => v,
        _ => {
            return err_env(
                cat,
                loc,
                STEP,
                GuardrailError::invalid_argument("gateway_peer_id", "missing gateway_peer_id"),
            );
        }
    };
    let cidr = match obj.req_str("cidr") {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let approve = obj.opt_bool("approve").ok().flatten().unwrap_or(true);
    let now = now_unix_secs();

    let (route, all_routes) = {
        let mut mesh = rt.mesh.write().await;
        let res = if approve {
            mesh.subnet_guard.approve_route(&gw, &cidr, now)
        } else {
            mesh.subnet_guard.reject_route(&gw, &cidr, now)
        };
        match res {
            Ok(r) => (r, mesh.subnet_guard.list_all()),
            Err(e) => {
                return err_env(
                    cat,
                    loc,
                    STEP,
                    GuardrailError::invalid_argument("cidr", &e.to_string()),
                );
            }
        }
    };

    let detail = format!(
        "gateway={},cidr={},approve={approve}",
        route.gateway_peer_id, route.cidr
    );
    match rt
        .audit_mutation(&actor, "mesh_subnet_approve", STEP, detail, &ctx)
        .await
    {
        Ok(sv) => ok_connected(
            cat,
            loc,
            STEP,
            sv,
            json!({ "state_version": sv, "route": route, "routes": all_routes }),
        ),
        Err(err) => err_env(cat, loc, STEP, err),
    }
}
