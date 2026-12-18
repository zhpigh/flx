//! Wave 18A read-only cross-OS firewall diagnosis (`firewall.diagnose`, `firewall.recheck`)
//! and GeoIP/GeoSite status (`rules.geosite_status`) RPC handlers.

use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::atomic::Ordering;

use flx_core::GuardrailError;
use flx_core::cjson as json;
use flx_core::routing::DEFAULT_GEO_UPDATE_INTERVAL_SECS;
use flx_heal::{FirewallOs, diagnose_firewall};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use flx_proto::BootstrapResolver;
use serde_json::Value;

use crate::geo_fetch::bootstrap_or_update_geo_pack;
use crate::handlers::{err_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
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
    let state_version = rt.cp.status().await.state_version;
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
    let state_version = rt.cp.status().await.state_version;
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

pub(crate) async fn handle_rules_geosite_status(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    if let Err(err) = parse_plane_context(p) {
        return err_env(catalog, locale_pref, "rules.geosite_status", err);
    }
    let snap = rt.wave18.geo_pack.snapshot();
    let status = snap.status_view();
    let matched_domain_tag = match p.get("query_domain") {
        None | Some(Value::Null) => None,
        Some(Value::String(dom)) => snap.lookup_domain(dom).map(String::from),
        Some(_) => {
            return crate::handlers_util::invalid_arg_env(
                catalog,
                locale_pref,
                "rules.geosite_status",
                "query_domain",
                "query_domain must be a string",
            );
        }
    };
    let matched_ip_tag = match p.get("query_ip") {
        None | Some(Value::Null) => None,
        Some(Value::String(ip_s)) => {
            let Ok(ip) = ip_s.trim().parse::<IpAddr>() else {
                return crate::handlers_util::invalid_arg_env(
                    catalog,
                    locale_pref,
                    "rules.geosite_status",
                    "query_ip",
                    ip_s,
                );
            };
            snap.lookup_ip(ip).map(String::from)
        }
        Some(_) => {
            return crate::handlers_util::invalid_arg_env(
                catalog,
                locale_pref,
                "rules.geosite_status",
                "query_ip",
                "query_ip must be an IP string",
            );
        }
    };
    let state_version = rt.cp.status().await.state_version;
    ok_connected(
        catalog,
        locale_pref,
        "rules.geosite_status",
        state_version,
        json!({
            "state_version": state_version,
            "geosite": status,
            "matched_domain_tag": matched_domain_tag,
            "matched_ip_tag": matched_ip_tag,
        }),
    )
}

pub(crate) async fn handle_rules_geosite_update(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "rules.geosite_update", err),
    };
    if ctx.trust.is_untrusted() {
        return crate::handlers_util::reject_untrusted_env(
            rt,
            catalog,
            locale_pref,
            &actor,
            ("rules.geosite_update", "geosite update"),
            "untrusted_external cannot trigger GeoIP/GeoSite hot-reload",
            &ctx,
        )
        .await;
    }
    let Some(url) = crate::handlers_util::param_str(p, "url")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "rules.geosite_update",
            "url",
            "url is required for rules.geosite_update",
        );
    };
    let expected_sha256 = crate::handlers_util::param_str(p, "expected_sha256")
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let force = p.get("force").and_then(Value::as_bool).unwrap_or(true);
    let interval_secs = p
        .get("interval_secs")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_GEO_UPDATE_INTERVAL_SECS);
    let timeout_secs = p.get("timeout_secs").and_then(Value::as_u64).unwrap_or(15);

    let resolver = BootstrapResolver::global();
    let report = bootstrap_or_update_geo_pack(
        rt,
        url,
        expected_sha256,
        force,
        interval_secs,
        timeout_secs,
        &resolver,
    )
    .await;
    let state_version = rt.cp.status().await.state_version;
    ok_connected(
        catalog,
        locale_pref,
        "rules.geosite_update",
        state_version,
        json!({
            "state_version": state_version,
            "update": report,
        }),
    )
}
