//! V1 JSON-RPC 2.0 router for Wave 2 Slice A endpoints:
//! `ruleset.*`, `sub.upsert`, `mesh.{device_update,subnet_*,relay_*}`,
//! `backup.{export,import}`, `open_access.{status,set,acl_set}`, and `nodes.upsert`.

use std::future::Future;
use std::pin::Pin;

use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers_nearby::handle_nearby_rpc;
use crate::handlers_sub_upsert::handle_sub_upsert;
use crate::handlers_v1_backup::handle_backup_rpc;
use crate::handlers_v1_mesh::handle_v1_mesh_rpc;
use crate::handlers_v1_mesh_route::handle_mesh_route_plan;
use crate::handlers_v1_mesh_subnet::handle_mesh_subnet_rpc;
use crate::handlers_v1_nodes::handle_nodes_upsert;
use crate::handlers_v1_open_access::handle_open_access_rpc;
use crate::handlers_v1_rulesets::handle_ruleset_rpc;
use crate::handlers_zero_vps_mesh::handle_zero_vps_rpc;
use crate::runtime::DaemonRuntime;

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

pub(crate) fn try_route_v1_rpc<'a>(
    rt: &'a DaemonRuntime,
    cat: &'a LocaleCatalog,
    loc: &'a str,
    method: &str,
    p: &'a Value,
) -> Option<BoxRpcFuture<'a>> {
    match method {
        "ruleset.list" => Some(Box::pin(handle_ruleset_rpc(0, rt, cat, loc, p))),
        "ruleset.upsert" => Some(Box::pin(handle_ruleset_rpc(1, rt, cat, loc, p))),
        "ruleset.remove" => Some(Box::pin(handle_ruleset_rpc(2, rt, cat, loc, p))),
        "ruleset.refresh" => Some(Box::pin(handle_ruleset_rpc(3, rt, cat, loc, p))),
        "ruleset.set_geosite" => Some(Box::pin(handle_ruleset_rpc(4, rt, cat, loc, p))),
        "sub.upsert" => Some(Box::pin(handle_sub_upsert(rt, cat, loc, p))),
        "mesh.device_update" => Some(Box::pin(handle_v1_mesh_rpc(0, rt, cat, loc, p))),
        "mesh.subnet_list" => Some(Box::pin(handle_mesh_subnet_rpc(0, rt, cat, loc, p))),
        "mesh.subnet_set" => Some(Box::pin(handle_mesh_subnet_rpc(1, rt, cat, loc, p))),
        "mesh.subnet_approve" => Some(Box::pin(handle_mesh_subnet_rpc(2, rt, cat, loc, p))),
        "mesh.route_plan" => Some(Box::pin(handle_mesh_route_plan(rt, cat, loc, p))),
        "mesh.relay_list" => Some(Box::pin(handle_v1_mesh_rpc(1, rt, cat, loc, p))),
        "mesh.relay_set" => Some(Box::pin(handle_v1_mesh_rpc(2, rt, cat, loc, p))),
        "mesh.nearby_discover" => Some(Box::pin(handle_nearby_rpc(false, rt, cat, loc, p))),
        "mesh.sas_code" => Some(Box::pin(handle_nearby_rpc(true, rt, cat, loc, p))),
        "mesh.transport_status" => Some(Box::pin(handle_zero_vps_rpc(0, rt, cat, loc, p))),
        "mesh.zero_vps_start" => Some(Box::pin(handle_zero_vps_rpc(1, rt, cat, loc, p))),
        "mesh.zero_vps_stop" => Some(Box::pin(handle_zero_vps_rpc(2, rt, cat, loc, p))),
        "mesh.ping" => Some(Box::pin(handle_zero_vps_rpc(3, rt, cat, loc, p))),
        "backup.export" => Some(Box::pin(handle_backup_rpc(false, rt, cat, loc, p))),
        "backup.import" => Some(Box::pin(handle_backup_rpc(true, rt, cat, loc, p))),
        "open_access.status" => Some(Box::pin(handle_open_access_rpc(0, rt, cat, loc, p))),
        "open_access.set" => Some(Box::pin(handle_open_access_rpc(1, rt, cat, loc, p))),
        "open_access.acl_set" => Some(Box::pin(handle_open_access_rpc(2, rt, cat, loc, p))),
        "nodes.upsert" => Some(Box::pin(handle_nodes_upsert(rt, cat, loc, p))),
        _ => None,
    }
}
