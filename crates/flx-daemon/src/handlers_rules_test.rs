//! Wave 11A + Wave 16A `rules.test` dry-run evaluation & 4-layer attribution handler.

use std::net::IpAddr;

use flx_core::cjson as json;
use flx_core::{
    JsonObj, RouteQuery, parse_target_endpoint, resolve_policy_target_adaptive,
    validate_path_prefix,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::ok_connected;
use crate::runtime::DaemonRuntime;

#[derive(Debug)]
struct UntrustedRuleTestDto {
    target: String,
    app: Option<String>,
    app_ancestors: Vec<String>,
    port: Option<u16>,
    path: Option<String>,
    node_name: Option<String>,
}

fn parse_rule_test_dto(p: &Value) -> Result<UntrustedRuleTestDto, flx_core::GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    Ok(UntrustedRuleTestDto {
        target: obj.req_str("target")?,
        app: obj.opt_str("app")?,
        app_ancestors: obj.opt_str_vec("app_ancestors")?.unwrap_or_default(),
        port: obj.opt_u16("port")?,
        path: obj.opt_str("path")?,
        node_name: obj.opt_str("node_name")?,
    })
}

pub(crate) async fn handle_rules_test(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let dto = match parse_rule_test_dto(p) {
        Ok(d) => d,
        Err(err) => return err_env(catalog, locale_pref, "rules.test", err),
    };
    if dto.port == Some(0) {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "rules.test",
            "port",
            "port must be in 1..=65535",
        );
    }

    let parsed = match parse_target_endpoint(&dto.target) {
        Ok(ep) => ep,
        Err(err) => return err_env(catalog, locale_pref, "rules.test", err),
    };
    let effective_port = dto.port.or_else(|| parsed.effective_port());
    let effective_path = match dto.path.as_deref() {
        Some(raw_p) => match validate_path_prefix(raw_p) {
            Ok(p) => p,
            Err(err) => return err_env(catalog, locale_pref, "rules.test", err),
        },
        None => parsed.path,
    };
    let canonical_host = parsed.host;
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
    let query = RouteQuery::new(domain, ip)
        .with_app(app.clone(), dto.app_ancestors)
        .with_endpoint(effective_port, effective_path.clone());

    let snap = rt.cp.routing_snapshot().await;
    let user_rules = rt.cp.list_user_rules().await;
    if let Some(ref n) = dto.node_name
        && (n.is_empty() || n.trim() != n)
    {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "rules.test",
            "node_name",
            "node_name must be non-empty without surrounding whitespace",
        );
    }
    let override_node = dto.node_name.as_deref();
    let effective_selected = override_node.unwrap_or(&snap.selected_outbound);
    let decision = snap.engine.resolve(snap.mode, effective_selected, &query);
    let target_outbound = if override_node.is_some() && decision.matched_rule == "default" {
        effective_selected
    } else {
        &decision.outbound
    };
    let matched_source = classify_matched_source(&decision.matched_rule, &user_rules);
    let latency_cache = rt.latency_cache.read().await.clone();
    let failed_nodes = rt.failed_nodes.read().await.clone();
    let selection = resolve_policy_target_adaptive(
        target_outbound,
        &snap.nodes,
        &latency_cache,
        &failed_nodes,
        &rt.adaptive_scorer,
    );

    ok_connected(
        catalog,
        locale_pref,
        "rules.test",
        snap.state_version,
        json!({
            "state_version": snap.state_version,
            "input_target": dto.target,
            "canonical_host": canonical_host,
            "port": effective_port,
            "path": effective_path,
            "app": app,
            "mode": snap.mode.as_str(),
            "matched_layer": decision.matched_layer.as_str(),
            "matched_rule_id": decision.matched_rule_id(),
            "matched_rule": decision.matched_rule,
            "matched_source": matched_source,
            "target_policy": selection.target_policy,
            "resolved_outbound": selection.resolved_outbound,
            "fail_closed": selection.fail_closed,
            "fail_closed_reason": selection.fail_closed_reason,
            "fallback_candidates": selection.fallback_candidates,
        }),
    )
}

fn classify_matched_source(matched_rule: &str, user_rules: &[flx_core::UserRouteRule]) -> String {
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
            flx_core::UserRuleCondition::ServicePack { id } => format!("service_pack:{id}"),
            other => format!("user_rule:{}", other.kind_str()),
        };
    }
    "base_or_lease_rule".to_string()
}
