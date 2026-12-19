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
use crate::handlers_rules_draft::{
    handle_rules_draft, handle_rules_geosite_status, handle_rules_geosite_update,
};
use crate::handlers_util::ok_connected;
use crate::handlers_wave18_mesh::{
    handle_mesh_disconnect, handle_mesh_forget, handle_mesh_reconnect,
};
use crate::handlers_wave18_pair::{
    handle_pair_approve, handle_pair_pending, handle_pair_regenerate, handle_pair_reject,
    handle_pair_request,
};
use crate::handlers_wave18_sub_share::{
    handle_mesh_sub_summaries, handle_mesh_sub_sync_request, handle_mesh_sub_sync_respond,
    handle_mesh_sub_sync_revoke,
};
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
        "pair.regenerate" => Some(Box::pin(handle_pair_regenerate(
            rt,
            catalog,
            locale_pref,
            p,
        ))),
        "pair.request" => Some(Box::pin(handle_pair_request(rt, catalog, locale_pref, p))),
        "pair.pending" => Some(Box::pin(handle_pair_pending(rt, catalog, locale_pref, p))),
        "pair.approve" => Some(Box::pin(handle_pair_approve(rt, catalog, locale_pref, p))),
        "pair.reject" => Some(Box::pin(handle_pair_reject(rt, catalog, locale_pref, p))),
        "mesh.disconnect" => Some(Box::pin(handle_mesh_disconnect(
            rt,
            catalog,
            locale_pref,
            p,
        ))),
        "mesh.reconnect" => Some(Box::pin(handle_mesh_reconnect(rt, catalog, locale_pref, p))),
        "mesh.forget" => Some(Box::pin(handle_mesh_forget(rt, catalog, locale_pref, p))),
        "mesh.sub_summaries" => Some(Box::pin(handle_mesh_sub_summaries(
            rt,
            catalog,
            locale_pref,
            p,
        ))),
        "mesh.sub_sync_request" => Some(Box::pin(handle_mesh_sub_sync_request(
            rt,
            catalog,
            locale_pref,
            p,
        ))),
        "mesh.sub_sync_respond" => Some(Box::pin(handle_mesh_sub_sync_respond(
            rt,
            catalog,
            locale_pref,
            p,
        ))),
        "mesh.sub_sync_revoke" => Some(Box::pin(handle_mesh_sub_sync_revoke(
            rt,
            catalog,
            locale_pref,
            p,
        ))),
        "firewall.diagnose" => Some(Box::pin(handle_firewall_diagnose(
            rt,
            catalog,
            locale_pref,
            p,
        ))),
        "firewall.recheck" => Some(Box::pin(handle_firewall_recheck(
            rt,
            catalog,
            locale_pref,
            p,
        ))),
        "rules.draft" => Some(Box::pin(handle_rules_draft(rt, catalog, locale_pref, p))),
        "rules.geosite_status" => Some(Box::pin(handle_rules_geosite_status(
            rt,
            catalog,
            locale_pref,
            p,
        ))),
        "rules.geosite_update" => Some(Box::pin(handle_rules_geosite_update(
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

pub(crate) async fn handle_firewall_diagnose(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    if let Err(err) = parse_plane_context(p) {
        return err_env(catalog, locale_pref, "firewall.diagnose", err);
    }
    let os = match parse_firewall_os(p) {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "firewall.diagnose", err),
    };
    let recheck_count = rt.wave18.firewall_recheck_count.load(Ordering::Relaxed);
    let diag = diagnose_firewall(os, catalog, locale_pref, recheck_count);
    if let Ok(mut g) = rt.wave18.last_firewall_status.lock() {
        *g = Some(diag.status);
    }
    let state_version = rt.state_version().await;
    ok_connected(
        catalog,
        locale_pref,
        "firewall.diagnose",
        state_version,
        json!({
            "state_version": state_version,
            "firewall": diag,
        }),
    )
}

pub(crate) async fn handle_firewall_recheck(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    if let Err(err) = parse_plane_context(p) {
        return err_env(catalog, locale_pref, "firewall.recheck", err);
    }
    let os = match parse_firewall_os(p) {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "firewall.recheck", err),
    };
    let recheck_count = rt
        .wave18
        .firewall_recheck_count
        .fetch_add(1, Ordering::Relaxed)
        .saturating_add(1);
    let diag = diagnose_firewall(os, catalog, locale_pref, recheck_count);
    let previous_status = rt
        .wave18
        .last_firewall_status
        .lock()
        .ok()
        .and_then(|mut g| g.replace(diag.status));
    let status_changed = previous_status.is_some_and(|prev| prev != diag.status);
    let state_version = rt.state_version().await;
    ok_connected(
        catalog,
        locale_pref,
        "firewall.recheck",
        state_version,
        json!({
            "state_version": state_version,
            "previous_status": previous_status,
            "status_changed": status_changed,
            "firewall": diag,
        }),
    )
}
