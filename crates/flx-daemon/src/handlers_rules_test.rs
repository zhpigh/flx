//! Wave 11A + Wave 16A + Wave 81A `rules.test` dry-run evaluation, safe URL host extraction,
//! 4-layer attribution, and Wave 73 split-DNS route linkage.

use std::collections::BTreeMap;
use std::net::IpAddr;

use flx_core::cjson as json;
use flx_core::{
    GuardrailError, JsonObj, RouteQuery, UserRouteRule, UserRuleCondition, parse_target_endpoint,
    resolve_policy_target_adaptive, validate_path_prefix,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use flx_mesh::{PERSONAL_CIRCLE_ID, validate_circle_slug};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::{RPC_META_KEYS, ok_connected};
use crate::handlers_wave31_circle_group::dto::check_trusted_read;
use crate::handlers_wave73_dns_eval::classify_split_route;
use crate::runtime::DaemonRuntime;
use crate::sync_pipe::rpc_parse::validate_actor_kind;
use crate::tunnel::guard::contains_control_or_invisible;

const RULE_TEST_KEYS: &[&str] = &[
    "target",
    "app",
    "app_ancestors",
    "port",
    "path",
    "node_name",
    "circle_id",
];

#[derive(Debug)]
struct UntrustedRuleTestDto {
    target: String,
    app: Option<String>,
    app_ancestors: Vec<String>,
    port: Option<u16>,
    path: Option<String>,
    node_name: Option<String>,
    circle_id: Option<String>,
}

fn parse_rule_test_dto(p: &Value) -> Result<UntrustedRuleTestDto, GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    obj.deny_unknown(RULE_TEST_KEYS, RPC_META_KEYS)?;
    let target = obj.req_str("target")?;
    if contains_control_or_invisible(&target) || target.chars().any(char::is_control) {
        return Err(GuardrailError::invalid_argument(
            "target",
            "target contains forbidden control or invisible characters",
        ));
    }
    let app = obj.opt_str("app")?;
    if let Some(ref a) = app
        && (contains_control_or_invisible(a) || a.chars().any(char::is_control))
    {
        return Err(GuardrailError::invalid_argument(
            "app",
            "app contains forbidden control or invisible characters",
        ));
    }
    let app_ancestors = obj.opt_str_vec("app_ancestors")?.unwrap_or_default();
    for anc in &app_ancestors {
        if contains_control_or_invisible(anc) || anc.chars().any(char::is_control) {
            return Err(GuardrailError::invalid_argument(
                "app_ancestors",
                "app_ancestors entry contains forbidden control or invisible characters",
            ));
        }
    }
    let circle_id = match obj.opt_str("circle_id")? {
        None => None,
        Some(raw) => Some(
            validate_circle_slug(&raw)
                .map_err(|m| GuardrailError::invalid_argument("circle_id", m))?,
        ),
    };
    Ok(UntrustedRuleTestDto {
        target,
        app,
        app_ancestors,
        port: obj.opt_u16("port")?,
        path: obj.opt_str("path")?,
        node_name: obj.opt_str("node_name")?,
        circle_id,
    })
}

/// Format a sanitized target string with credentials (`user:pass@`), query (`?...`), and
/// fragment (`#...`) strictly stripped so sensitive inputs never appear in responses or logs.
fn format_sanitized_target(host: &str, port: Option<u16>, path: Option<&str>) -> String {
    let mut out = if host.contains(':') && port.is_some() {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    if let Some(p) = port {
        out.push(':');
        out.push_str(&p.to_string());
    }
    if let Some(pfx) = path {
        out.push_str(pfx);
    }
    out
}

/// Expand optional `executable_name` aliases stored for `app_process` rules so `rules.test`
/// matches both `name_or_bundle` and `executable_name` while respecting `include_children`.
fn apply_executable_aliases(
    app: Option<String>,
    mut ancestors: Vec<String>,
    user_rules: &[UserRouteRule],
    exe_map: &BTreeMap<String, String>,
) -> (Option<String>, Vec<String>) {
    if exe_map.is_empty() {
        return (app, ancestors);
    }
    let mut effective_app = app;
    for rule in user_rules {
        if !rule.enabled {
            continue;
        }
        let UserRuleCondition::AppProcess {
            name_or_bundle,
            include_children,
        } = &rule.condition
        else {
            continue;
        };
        let Some(exe) = exe_map.get(&rule.id) else {
            continue;
        };
        if effective_app
            .as_deref()
            .is_some_and(|a| a.eq_ignore_ascii_case(exe))
        {
            effective_app = Some(name_or_bundle.clone());
        } else if *include_children
            && ancestors.iter().any(|anc| anc.eq_ignore_ascii_case(exe))
            && !ancestors
                .iter()
                .any(|anc| anc.eq_ignore_ascii_case(name_or_bundle))
        {
            ancestors.push(name_or_bundle.clone());
        }
    }
    (effective_app, ancestors)
}

pub(crate) async fn handle_rules_test(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "rules.test";
    if let Err(err) = validate_actor_kind(p) {
        return err_env(catalog, locale_pref, STEP, err);
    }
    if let Some(env) = check_trusted_read(rt, catalog, locale_pref, STEP, p).await {
        return env;
    }
    let dto = match parse_rule_test_dto(p) {
        Ok(d) => d,
        Err(err) => return err_env(catalog, locale_pref, STEP, err),
    };
    if dto.port == Some(0) {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            STEP,
            "port",
            "port must be in 1..=65535",
        );
    }

    let parsed = match parse_target_endpoint(&dto.target) {
        Ok(ep) => ep,
        Err(err) => return err_env(catalog, locale_pref, STEP, err),
    };
    let effective_port = dto.port.or_else(|| parsed.effective_port());
    let effective_path = match dto.path.as_deref() {
        Some(raw_p) => match validate_path_prefix(raw_p) {
            Ok(p) => p,
            Err(err) => return err_env(catalog, locale_pref, STEP, err),
        },
        None => parsed.path,
    };
    let canonical_host = parsed.host;
    let sanitized_input = format_sanitized_target(
        &canonical_host,
        dto.port.or(parsed.explicit_port),
        effective_path.as_deref(),
    );
    let (domain, ip) = match canonical_host.parse::<IpAddr>() {
        Ok(parsed_ip) => (None, Some(parsed_ip)),
        Err(_) => (Some(canonical_host.clone()), None),
    };
    let app = dto
        .app
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    let snap = rt.routing_snapshot().await;
    let user_rules = rt.list_user_rules().await;
    let exe_map = rt.wave31.app_rule_executables.read().await.clone();
    let (match_app, match_ancestors) =
        apply_executable_aliases(app.clone(), dto.app_ancestors, &user_rules, &exe_map);
    let query = RouteQuery::new(domain, ip)
        .with_app(match_app, match_ancestors)
        .with_endpoint(effective_port, effective_path.clone());

    if let Some(ref n) = dto.node_name
        && (n.is_empty() || n.trim() != n || contains_control_or_invisible(n))
    {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            STEP,
            "node_name",
            "node_name must be non-empty without surrounding whitespace",
        );
    }
    let override_node = dto.node_name.as_deref();
    let effective_selected = override_node.unwrap_or(&snap.selected_outbound);
    let avail_proxy_names: Vec<String> = flx_core::filter_routable_proxy_nodes(&snap.nodes)
        .into_iter()
        .map(|n| n.name.clone())
        .collect();
    let evolve_dec = rt.auto_evolve.resolve_with_human_priority(
        &snap.engine,
        snap.mode,
        effective_selected,
        &query,
        &avail_proxy_names,
    );
    let decision = evolve_dec.base_decision;
    let target_policy_raw = if override_node.is_some() && decision.matched_rule == "default" {
        effective_selected
    } else if evolve_dec.evolve_applied {
        evolve_dec.outbound.as_str()
    } else {
        &decision.outbound
    };
    let matched_source = classify_matched_source(&decision.matched_rule, &user_rules);
    let latency_cache = rt.latency_cache.read().await.clone();
    let failed_nodes = rt.failed_nodes.read().await.clone();
    let selection = resolve_policy_target_adaptive(
        target_policy_raw,
        &snap.nodes,
        &latency_cache,
        &failed_nodes,
        &rt.adaptive_scorer,
    );
    let target_outbound = selection
        .resolved_outbound
        .as_deref()
        .unwrap_or(&selection.target_policy);
    let effective_circle = dto.circle_id.as_deref().unwrap_or(PERSONAL_CIRCLE_ID);
    let dns_split = classify_split_route(rt, &canonical_host, effective_circle).await;

    ok_connected(
        catalog,
        locale_pref,
        STEP,
        snap.state_version,
        json!({
            "state_version": snap.state_version,
            "input_target": sanitized_input,
            "canonical_host": canonical_host,
            "normalized_host": canonical_host,
            "port": effective_port,
            "path": effective_path,
            "app": app,
            "mode": snap.mode.as_str(),
            "matched_layer": decision.matched_layer.as_str(),
            "matched_rule_id": decision.matched_rule_id(),
            "matched_rule": decision.matched_rule,
            "matched_source": matched_source,
            "target_policy": selection.target_policy,
            "target_outbound": target_outbound,
            "resolved_outbound": selection.resolved_outbound,
            "dns_split_route": dns_split.route,
            "dns_split_reason": dns_split.reason,
            "fail_closed": selection.fail_closed,
            "fail_closed_reason": selection.fail_closed_reason,
            "fallback_candidates": selection.fallback_candidates,
            "auto_evolve_applied": evolve_dec.evolve_applied,
            "yielded_to_human_rule": evolve_dec.yielded_to_human_rule,
            "auto_evolve_ladder_tier": evolve_dec.ladder_tier,
            "auto_evolve_score": evolve_dec.score,
        }),
    )
}

fn classify_matched_source(matched_rule: &str, user_rules: &[UserRouteRule]) -> String {
    if let Some(pack_id) = matched_rule.strip_prefix("builtin:") {
        return format!("builtin_service_pack:{pack_id}");
    }
    if matched_rule.starts_with("pinned:") {
        return "anti_self_lockout_pin".to_string();
    }
    if matched_rule.starts_with("node_policy:") {
        if matched_rule.contains(":direct_bypass:") {
            return "node_policy:direct_bypass".to_string();
        }
        if matched_rule.ends_with(":allow_only_fallback") {
            return "node_policy:allow_only_fallback".to_string();
        }
        if matched_rule.contains(":allow_only:") {
            return "node_policy:allow_only".to_string();
        }
        if matched_rule.ends_with(":force_global") {
            return "node_policy:force_global".to_string();
        }
        return "node_policy".to_string();
    }
    if matched_rule.starts_with("mode:") {
        return "routing_mode".to_string();
    }
    if matched_rule == "default" {
        return "default_outbound".to_string();
    }
    if let Some(rule) = user_rules.iter().find(|r| r.id == matched_rule) {
        return match &rule.condition {
            UserRuleCondition::ServicePack { id } => format!("service_pack:{id}"),
            other => format!("user_rule:{}", other.kind_str()),
        };
    }
    "base_or_lease_rule".to_string()
}
