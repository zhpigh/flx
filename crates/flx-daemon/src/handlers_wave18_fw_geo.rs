//! Wave 18A read-only cross-OS firewall diagnosis (`firewall.diagnose`, `firewall.recheck`)
//! and GeoIP/GeoSite status (`rules.geosite_status`) RPC handlers.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::Ordering;

use flx_core::{GuardrailError, cjson as json};
use flx_heal::{FirewallOs, diagnose_firewall};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_ops::parse_plane_context;
use crate::handlers_rules_draft::handle_rules_aux_rpc;
use crate::handlers_util::ok_connected;
use crate::handlers_wave18_mesh::handle_mesh_peer_lifecycle;
use crate::handlers_wave18_pair::handle_pair_rpc;
use crate::handlers_wave18_sub_share::handle_sub_share_rpc;
use crate::handlers_wave22_diag::handle_diagnostics_conflicts;
use crate::runtime::DaemonRuntime;

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

/// Dispatch Wave 18A RPC methods; returns `None` for non-Wave-18A methods.
pub(crate) fn try_route_wave18_rpc<'a>(
    rt: &'a DaemonRuntime,
    catalog: &'a LocaleCatalog,
    locale_pref: &'a str,
    method: &str,
    p: &'a Value,
) -> Option<BoxRpcFuture<'a>> {
    match method {
        "pair.regenerate" => Some(Box::pin(handle_pair_rpc(0, rt, catalog, locale_pref, p))),
        "pair.request" => Some(Box::pin(handle_pair_rpc(1, rt, catalog, locale_pref, p))),
        "pair.pending" => Some(Box::pin(handle_pair_rpc(2, rt, catalog, locale_pref, p))),
        "pair.approve" => Some(Box::pin(handle_pair_rpc(3, rt, catalog, locale_pref, p))),
        "pair.reject" => Some(Box::pin(handle_pair_rpc(4, rt, catalog, locale_pref, p))),
        "mesh.disconnect" => Some(Box::pin(handle_mesh_peer_lifecycle(
            rt,
            catalog,
            locale_pref,
            0,
            p,
        ))),
        "mesh.reconnect" => Some(Box::pin(handle_mesh_peer_lifecycle(
            rt,
            catalog,
            locale_pref,
            1,
            p,
        ))),
        "mesh.forget" => Some(Box::pin(handle_mesh_peer_lifecycle(
            rt,
            catalog,
            locale_pref,
            2,
            p,
        ))),
        "mesh.sub_summaries" => Some(Box::pin(handle_sub_share_rpc(
            0,
            rt,
            catalog,
            locale_pref,
            p,
        ))),
        "mesh.sub_sync_request" => Some(Box::pin(handle_sub_share_rpc(
            1,
            rt,
            catalog,
            locale_pref,
            p,
        ))),
        "mesh.sub_sync_respond" => Some(Box::pin(handle_sub_share_rpc(
            2,
            rt,
            catalog,
            locale_pref,
            p,
        ))),
        "mesh.sub_sync_revoke" => Some(Box::pin(handle_sub_share_rpc(
            3,
            rt,
            catalog,
            locale_pref,
            p,
        ))),
        "firewall.diagnose" => Some(Box::pin(handle_firewall_rpc(
            rt,
            catalog,
            locale_pref,
            false,
            p,
        ))),
        "firewall.recheck" => Some(Box::pin(handle_firewall_rpc(
            rt,
            catalog,
            locale_pref,
            true,
            p,
        ))),
        "rules.draft" => Some(Box::pin(handle_rules_aux_rpc(
            0,
            rt,
            catalog,
            locale_pref,
            p,
        ))),
        "rules.geosite_status" => Some(Box::pin(handle_rules_aux_rpc(
            1,
            rt,
            catalog,
            locale_pref,
            p,
        ))),
        "rules.geosite_update" => Some(Box::pin(handle_rules_aux_rpc(
            2,
            rt,
            catalog,
            locale_pref,
            p,
        ))),
        "diagnostics.conflicts" => Some(Box::pin(handle_diagnostics_conflicts(
            rt,
            catalog,
            locale_pref,
            p,
        ))),
        other => {
            crate::handlers_feedback::try_route_feedback_rpc(rt, catalog, locale_pref, other, p)
                .or_else(|| {
                    crate::handlers_wave31_circle_group::try_route_wave31_rpc(
                        rt,
                        catalog,
                        locale_pref,
                        other,
                        p,
                    )
                })
                .or_else(|| {
                    crate::handlers_wave46_brain::try_route_wave46_rpc(
                        rt,
                        catalog,
                        locale_pref,
                        other,
                        p,
                    )
                })
                .or_else(|| {
                    crate::handlers_wave54_config::try_route_wave54_config_rpc(
                        rt,
                        catalog,
                        locale_pref,
                        other,
                        p,
                    )
                })
                .or_else(|| {
                    crate::handlers_wave55_tunnel::try_route_wave55_tunnel_rpc(
                        rt,
                        catalog,
                        locale_pref,
                        other,
                        p,
                    )
                })
                .or_else(|| {
                    crate::handlers_wave59_sync::try_route_wave59_sync_rpc(
                        rt,
                        catalog,
                        locale_pref,
                        other,
                        p,
                    )
                })
                .or_else(|| {
                    crate::handlers_wave60::try_route_wave60_rpc(rt, catalog, locale_pref, other, p)
                })
                .or_else(|| {
                    crate::handlers_wave63_transfer::try_route_wave63_transfer_rpc(
                        rt,
                        catalog,
                        locale_pref,
                        other,
                        p,
                    )
                })
        }
    }
}

fn parse_firewall_os(p: &Value) -> Result<FirewallOs, GuardrailError> {
    match p.get("os") {
        None | Some(Value::Null) => Ok(FirewallOs::current()),
        Some(Value::String(raw)) => {
            FirewallOs::parse(raw).ok_or_else(|| GuardrailError::invalid_argument("os", raw))
        }
        Some(_) => Err(GuardrailError::invalid_argument(
            "os",
            "os must be a string",
        )),
    }
}

async fn handle_firewall_rpc(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    is_recheck: bool,
    p: &Value,
) -> ResponseEnvelope {
    let step = if is_recheck {
        "firewall.recheck"
    } else {
        "firewall.diagnose"
    };
    if let Err(err) = parse_plane_context(p) {
        return err_env(catalog, locale_pref, step, err);
    }
    let os = match parse_firewall_os(p) {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, step, err),
    };
    let recheck_count = if is_recheck {
        rt.wave18
            .firewall_recheck_count
            .fetch_add(1, Ordering::Relaxed)
            .saturating_add(1)
    } else {
        rt.wave18.firewall_recheck_count.load(Ordering::Relaxed)
    };
    let diag = diagnose_firewall(os, catalog, locale_pref, recheck_count);
    let prev = rt
        .wave18
        .last_firewall_status
        .lock()
        .ok()
        .and_then(|mut g| g.replace(diag.status));
    let state_version = rt.state_version().await;
    let facts = if is_recheck {
        json!({
            "state_version": state_version,
            "previous_status": prev,
            "status_changed": prev.is_some_and(|p| p != diag.status),
            "firewall": diag,
        })
    } else {
        json!({
            "state_version": state_version,
            "firewall": diag,
        })
    };
    ok_connected(catalog, locale_pref, step, state_version, facts)
}
