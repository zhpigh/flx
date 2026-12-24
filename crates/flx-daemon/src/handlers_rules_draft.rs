//! Wave 87A read-only AI/Human rule draft preview (`rules.draft`) and hardened GeoIP/GeoSite
//! status & atomic hot-reload (`rules.geosite_status`, `rules.geosite_update`) RPC handlers.

use std::net::IpAddr;

use flx_core::cjson as json;
use flx_core::routing::DEFAULT_GEO_UPDATE_INTERVAL_SECS;
use flx_core::{
    GuardrailError, JsonObj, RuleDraftInput, build_rule_draft_preview,
    resolve_policy_target_adaptive,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use flx_proto::BootstrapResolver;
use serde_json::Value;

use crate::geo_fetch::bootstrap_or_update_geo_pack;
use crate::handlers::{err_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::handlers_rules_app::{parse_strict_condition, validate_executable_name};
use crate::handlers_util::ok_connected;
use crate::handlers_wave31_circle_group::dto::check_trusted_read;
use crate::runtime::DaemonRuntime;
use crate::sync_pipe::rpc_parse::validate_actor_kind;
use crate::tunnel::guard::contains_control_or_invisible;

use crate::handlers_util::RPC_META_KEYS;
const RULE_DRAFT_KEYS: &[&str] = &[
    "prompt",
    "condition",
    "outbound",
    "note",
    "include_child_processes",
    "executable_name",
];

#[inline(never)]
fn parse_rule_draft_input(p: &Value) -> Result<RuleDraftInput, GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(RULE_DRAFT_KEYS, RPC_META_KEYS)?;
    let prompt = obj.opt_str("prompt")?;
    if let Some(ref s) = prompt
        && (contains_control_or_invisible(s) || s.chars().any(char::is_control))
    {
        return Err(GuardrailError::invalid_argument(
            "prompt",
            "prompt contains forbidden control or invisible characters",
        ));
    }
    let top_inc = obj.opt_bool("include_child_processes")?;
    let top_exe = obj
        .opt_str("executable_name")?
        .map(|s| validate_executable_name(&s))
        .transpose()?;
    let (condition, executable_name) = match obj.get("condition") {
        None | Some(Value::Null) => (None, top_exe),
        Some(v) => {
            let (c, exe) = parse_strict_condition(v, top_inc, top_exe)?;
            (Some(c), exe)
        }
    };
    let note = obj.opt_str("note")?;
    if let Some(ref n) = note
        && (contains_control_or_invisible(n) || n.chars().any(char::is_control))
    {
        return Err(GuardrailError::invalid_argument(
            "note",
            "note contains forbidden control or invisible characters",
        ));
    }
    Ok(RuleDraftInput {
        prompt,
        condition,
        outbound: obj.opt_str("outbound")?,
        note,
        include_child_processes: top_inc,
        executable_name,
    })
}

pub(crate) async fn handle_rules_aux_rpc(
    op: u8,
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = match op {
        0 => "rules.draft",
        1 => "rules.geosite_status",
        _ => "rules.geosite_update",
    };
    match op {
        0 => {
            if let Err(err) = validate_actor_kind(p) {
                return err_env(catalog, locale_pref, step, err);
            }
            if let Some(env) = check_trusted_read(rt, catalog, locale_pref, step, p).await {
                return env;
            }
            let input = match parse_rule_draft_input(p) {
                Ok(v) => v,
                Err(err) => return err_env(catalog, locale_pref, step, err),
            };
            let mut preview = match build_rule_draft_preview(input) {
                Ok(v) => v,
                Err(err) => return err_env(catalog, locale_pref, step, err),
            };
            let snap = rt.routing_snapshot().await;
            let latency_cache = rt.latency_cache.read().await.clone();
            let failed_nodes = rt.failed_nodes.read().await.clone();
            let selection = resolve_policy_target_adaptive(
                &preview.outbound,
                &snap.nodes,
                &latency_cache,
                &failed_nodes,
                &rt.adaptive_scorer,
            );
            let outbound_available = !selection.fail_closed;
            if selection.fail_closed {
                preview.warnings.push("outbound_unavailable".to_string());
            }
            ok_connected(
                catalog,
                locale_pref,
                step,
                snap.state_version,
                json!({
                    "state_version": snap.state_version,
                    "preview_only": true,
                    "requires_human_apply": true,
                    "outbound_available": outbound_available,
                    "resolved_outbound": selection.resolved_outbound,
                    "draft": preview,
                }),
            )
        }
        1 => {
            if let Some(env) = check_trusted_read(rt, catalog, locale_pref, step, p).await {
                return env;
            }
            if let Err(err) = JsonObj::from_value(p, true)
                .and_then(|o| o.deny_unknown(&["query_domain", "query_ip"], RPC_META_KEYS))
            {
                return err_env(catalog, locale_pref, step, err);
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
                        step,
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
                            step,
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
                        step,
                        "query_ip",
                        "query_ip must be an IP string",
                    );
                }
            };
            let sv = rt.state_version().await;
            ok_connected(
                catalog,
                locale_pref,
                step,
                sv,
                json!({
                    "state_version": sv,
                    "geosite": status,
                    "matched_domain_tag": matched_domain_tag,
                    "matched_ip_tag": matched_ip_tag,
                }),
            )
        }
        _ => {
            let actor = parse_actor(p);
            let ctx = match parse_plane_context(p) {
                Ok(c) => c,
                Err(err) => return err_env(catalog, locale_pref, step, err),
            };
            if ctx.trust.is_untrusted() {
                return crate::handlers_util::reject_untrusted_env(
                    rt,
                    catalog,
                    locale_pref,
                    &actor,
                    (step, "geosite update"),
                    "untrusted_external cannot trigger GeoIP/GeoSite hot-reload",
                    &ctx,
                )
                .await;
            }
            if let Err(err) = JsonObj::from_value(p, false).and_then(|o| {
                o.deny_unknown(
                    &[
                        "url",
                        "expected_sha256",
                        "force",
                        "interval_secs",
                        "timeout_secs",
                    ],
                    RPC_META_KEYS,
                )
            }) {
                return err_env(catalog, locale_pref, step, err);
            }
            let Some(url) = crate::handlers_util::param_str(p, "url")
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return crate::handlers_util::invalid_arg_env(
                    catalog,
                    locale_pref,
                    step,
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
            let sv = rt.state_version().await;
            ok_connected(
                catalog,
                locale_pref,
                step,
                sv,
                json!({ "state_version": sv, "update": report }),
            )
        }
    }
}
