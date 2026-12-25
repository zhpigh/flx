//! Cross-subnet Mesh split-route planner & TUN subnet sync helpers for `flx-daemon`
//! (`mesh.route_plan` read-only trusted RPC + `sync_mesh_subnets_to_pipeline`).

use std::net::{IpAddr, Ipv4Addr};

use flx_capture::{
    DEFAULT_FAKE_IP_CIDR, DEFAULT_MESH_ROUTE_ROLLBACK_SECS, MeshRouteOs, MeshRoutePlan,
    MeshRoutePlanInput, TunPacketPipeline, build_mesh_route_plan,
};
use flx_core::cjson as json;
use flx_core::{GuardrailError, JsonObj};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{RPC_META_KEYS, ok_connected};
use crate::handlers_v1_mesh::parse_str_array;
use crate::runtime::DaemonRuntime;

/// Synchronize the runtime's local Mesh virtual IPv4 and all approved remote peer subnets
/// (`mesh.subnet_list`) into a live `TunPacketPipeline` so IPv4 ICMP and L3 traffic are
/// never dropped and self-VIP pings always succeed.
pub async fn sync_mesh_subnets_to_pipeline(rt: &DaemonRuntime, pipeline: &mut TunPacketPipeline) {
    let (local_v4, approved_cidrs) = {
        let mesh = rt.mesh.read().await;
        let snap = mesh.status_snapshot();
        let v4 = match snap.local_virtual_ip {
            IpAddr::V4(ip) => Some(ip),
            IpAddr::V6(_) => None,
        };
        let cidrs: Vec<String> = mesh
            .subnet_guard
            .list_approved()
            .into_iter()
            .map(|r| r.cidr)
            .collect();
        (v4, cidrs)
    };
    pipeline.set_local_mesh_ipv4(local_v4);
    pipeline.set_mesh_subnets(&approved_cidrs);
}

/// Build a coexistence-verified split-subnet `MeshRoutePlan` from live `DaemonRuntime` Mesh state
/// (`100.64.0.0/10` + approved remote peer subnets, never colliding with `198.18.0.0/15` Fake-IP).
#[allow(clippy::too_many_arguments)]
pub async fn build_runtime_mesh_route_plan(
    rt: &DaemonRuntime,
    os: Option<MeshRouteOs>,
    tun_interface: Option<&str>,
    local_lan_cidrs: Vec<String>,
    egress_lan_iface: Option<String>,
    clash_fake_ip_cidr: Option<String>,
    rollback_deadline_secs: Option<u64>,
) -> MeshRoutePlan {
    let target_os = os.unwrap_or_else(MeshRouteOs::current);
    let (local_mesh_ipv4, approved_remote_subnets, share_local_subnet) = {
        let mesh = rt.mesh.read().await;
        let snap = mesh.status_snapshot();
        let v4 = match snap.local_virtual_ip {
            IpAddr::V4(ip) => ip,
            IpAddr::V6(_) => Ipv4Addr::new(100, 64, 1, 1),
        };
        let approved = mesh
            .subnet_guard
            .list_approved()
            .into_iter()
            .map(|r| r.cidr)
            .collect();
        (v4, approved, mesh.self_profile.share_local_subnet)
    };
    let default_if = match target_os {
        MeshRouteOs::MacOs => "utun10",
        MeshRouteOs::Linux => "flx0",
        MeshRouteOs::Windows => "flx-mesh",
    };
    let input = MeshRoutePlanInput {
        os: target_os,
        tun_interface: tun_interface.unwrap_or(default_if).to_string(),
        local_mesh_ipv4,
        local_lan_cidrs,
        approved_remote_subnets,
        clash_fake_ip_cidr: clash_fake_ip_cidr.unwrap_or_else(|| DEFAULT_FAKE_IP_CIDR.to_string()),
        enable_subnet_router_snat: share_local_subnet,
        egress_lan_iface,
        rollback_deadline_secs: rollback_deadline_secs.unwrap_or(DEFAULT_MESH_ROUTE_ROLLBACK_SECS),
    };
    build_mesh_route_plan(&input)
}

/// Handle read-only trusted `mesh.route_plan` JSON-RPC 2.0 request.
pub(crate) async fn handle_mesh_route_plan(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "mesh.route_plan";
    if let Some(env) = rt.guard_trusted_read(cat, loc, STEP, p).await {
        return env;
    }
    let obj = match JsonObj::from_value(p, true) {
        Ok(o) => o,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    if let Err(err) = obj.deny_unknown(
        &[
            "os",
            "tun_interface",
            "local_lan_cidrs",
            "egress_lan_iface",
            "clash_fake_ip_cidr",
            "rollback_deadline_secs",
        ],
        RPC_META_KEYS,
    ) {
        return err_env(cat, loc, STEP, err);
    }
    let os = match obj.opt_str("os") {
        Ok(Some(raw)) => match MeshRouteOs::parse(&raw) {
            Some(v) => Some(v),
            None => {
                return err_env(
                    cat,
                    loc,
                    STEP,
                    GuardrailError::invalid_argument("os", "expected macos, linux, or windows"),
                );
            }
        },
        Ok(None) => None,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let tun_iface = match obj.opt_str("tun_interface") {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let local_lans = match parse_str_array(&obj, "local_lan_cidrs") {
        Ok(v) => v.unwrap_or_default(),
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let egress_iface = match obj.opt_str("egress_lan_iface") {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let fake_ip_cidr = match obj.opt_str("clash_fake_ip_cidr") {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let rollback_secs = match obj.opt_u64("rollback_deadline_secs") {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };

    let plan = build_runtime_mesh_route_plan(
        rt,
        os,
        tun_iface.as_deref(),
        local_lans,
        egress_iface,
        fake_ip_cidr,
        rollback_secs,
    )
    .await;
    let coexistence_verified = plan.verify_coexistence().is_ok();
    let approved_subnet_count = plan.routes.iter().filter(|r| !r.is_mesh_cgnat).count();
    let sv = rt.state_version().await;
    ok_connected(
        cat,
        loc,
        STEP,
        sv,
        json!({
            "state_version": sv,
            "coexistence_verified": coexistence_verified,
            "approved_subnet_count": approved_subnet_count,
            "plan": plan,
        }),
    )
}
