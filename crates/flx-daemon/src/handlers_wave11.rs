//! Wave 11A fine-grained routing rules UDS JSON-RPC handlers (`rules.list`, `rules.set`, `rules.test`).
//!
//! Enforces RSI #06 (L-017) zero-trust deserialization via dedicated untrusted ingress DTOs,
//! fail-closed `UntrustedExternal` taint guards, Anti-Self-Lockout protection, URL host stripping,
//! and strict anti-drift `auto:<REGION>` target resolution.

use std::net::IpAddr;

use flx_core::{
    GuardrailError, RouteQuery, UntrustedConditionDto, extract_canonical_host,
    list_region_groups_adaptive, list_service_pack_summaries, resolve_policy_target_adaptive,
};
use flx_i18n::{LocaleCatalog, MessageKey, ResponseEnvelope, params};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::handlers::{err_env, ok_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::runtime::DaemonRuntime;

#[derive(Debug, Deserialize)]
struct UntrustedRuleSetDto {
    #[serde(default)]
    action: Option<String>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    condition: Option<UntrustedConditionDto>,
    #[serde(default)]
    outbound: Option<String>,
    #[serde(default)]
    enabled: Option<bool>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UntrustedRuleTestDto {
    target: String,
    #[serde(default)]
    app: Option<String>,
    #[serde(default)]
    app_ancestors: Vec<String>,
}

pub(crate) async fn handle_rules_list(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
) -> ResponseEnvelope {
    let status = rt.cp.status().await;
    let rules: Vec<_> = rt
        .cp
        .list_user_rules()
        .await
        .into_iter()
        .map(|r| r.to_view())
        .collect();
    let nodes = rt.cp.list_nodes().await;
    let latency_cache = rt.latency_cache.read().await.clone();
    let failed_nodes = rt.failed_nodes.read().await.clone();
    let service_packs = list_service_pack_summaries();
    let region_groups =
        list_region_groups_adaptive(&nodes, &latency_cache, &failed_nodes, &rt.adaptive_scorer);

    ok_env(
        catalog,
        locale_pref,
        "rules.list",
        json!({
            "state_version": status.state_version,
            "rules": rules,
            "service_packs": service_packs,
            "region_groups": region_groups,
        }),
        MessageKey::StatusConnected,
        params(&[("version", &status.state_version.to_string())]),
    )
}

pub(crate) async fn handle_rules_set(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "rules.set", err),
    };
    if ctx.trust.is_untrusted() {
        let err = rt
            .cp
            .reject_untrusted_action(
                &actor,
                "rules.set",
                "rules.set",
                "untrusted_external cannot mutate persistent routing rules",
                &ctx,
            )
            .await;
        return err_env(catalog, locale_pref, "rules.set", err);
    }
    // P1-2: Strict Human-only guard matching sysproxy.apply (reject AI and non-string actor_kind).
    let explicit_non_human = p
        .get("actor_kind")
        .is_some_and(|v| v.as_str().is_none_or(|s| !s.eq_ignore_ascii_case("human")));
    if !actor.is_human() || explicit_non_human {
        return err_env(
            catalog,
            locale_pref,
            "rules.set",
            GuardrailError::unauthorized(
                "rules.set",
                "persistent routing rules are strictly human-only; AI actors must use ephemeral lease.add",
            ),
        );
    }
    let dto: UntrustedRuleSetDto = match serde_json::from_value(p.clone()) {
        Ok(d) => d,
        Err(err) => {
            return err_env(
                catalog,
                locale_pref,
                "rules.set",
                GuardrailError::invalid_argument("params", &err.to_string()),
            );
        }
    };

    let action = dto
        .action
        .as_deref()
        .unwrap_or("upsert")
        .trim()
        .to_ascii_lowercase();
    let reason = dto.reason.as_deref().unwrap_or("rules.set");

    match action.as_str() {
        "upsert" | "add" | "update" => {
            let Some(cond_dto) = dto.condition else {
                return err_env(
                    catalog,
                    locale_pref,
                    "rules.set",
                    GuardrailError::invalid_argument("condition", "missing rule condition object"),
                );
            };
            let condition = match cond_dto.into_validated() {
                Ok(c) => c,
                Err(err) => return err_env(catalog, locale_pref, "rules.set", err),
            };
            let Some(outbound) = dto.outbound.as_deref() else {
                return err_env(
                    catalog,
                    locale_pref,
                    "rules.set",
                    GuardrailError::invalid_argument("outbound", "missing outbound target"),
                );
            };
            let enabled = dto.enabled.unwrap_or(true);
            match rt
                .cp
                .upsert_user_rule_with_context(
                    &actor, dto.id, condition, outbound, enabled, dto.note, reason, &ctx,
                )
                .await
            {
                Ok((state_version, rule, persisted)) => {
                    let rules: Vec<_> = rt
                        .cp
                        .list_user_rules()
                        .await
                        .into_iter()
                        .map(|r| r.to_view())
                        .collect();
                    ok_env(
                        catalog,
                        locale_pref,
                        "rules.set",
                        json!({
                            "state_version": state_version,
                            "action": "upsert",
                            "rule_id": rule.id,
                            "rule": rule.to_view(),
                            "rules_count": rules.len(),
                            "persisted": persisted,
                            "rules": rules,
                        }),
                        MessageKey::StatusConnected,
                        params(&[("version", &state_version.to_string())]),
                    )
                }
                Err(err) => err_env(catalog, locale_pref, "rules.set", err),
            }
        }
        "delete" | "remove" => {
            let Some(rule_id) = dto.id.as_deref() else {
                return err_env(
                    catalog,
                    locale_pref,
                    "rules.set",
                    GuardrailError::invalid_argument("id", "missing rule id for delete"),
                );
            };
            match rt
                .cp
                .delete_user_rule_with_context(&actor, rule_id, reason, &ctx)
                .await
            {
                Ok((state_version, persisted)) => {
                    let rules: Vec<_> = rt
                        .cp
                        .list_user_rules()
                        .await
                        .into_iter()
                        .map(|r| r.to_view())
                        .collect();
                    ok_env(
                        catalog,
                        locale_pref,
                        "rules.set",
                        json!({
                            "state_version": state_version,
                            "action": "delete",
                            "rule_id": rule_id.trim(),
                            "rules_count": rules.len(),
                            "persisted": persisted,
                            "rules": rules,
                        }),
                        MessageKey::StatusConnected,
                        params(&[("version", &state_version.to_string())]),
                    )
                }
                Err(err) => err_env(catalog, locale_pref, "rules.set", err),
            }
        }
        other => err_env(
            catalog,
            locale_pref,
            "rules.set",
            GuardrailError::invalid_argument(
                "action",
                &format!("unsupported rules.set action '{other}' (expected upsert or delete)"),
            ),
        ),
    }
}

pub(crate) async fn handle_rules_test(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let dto: UntrustedRuleTestDto = match serde_json::from_value(p.clone()) {
        Ok(d) => d,
        Err(err) => {
            return err_env(
                catalog,
                locale_pref,
                "rules.test",
                GuardrailError::invalid_argument("target", &err.to_string()),
            );
        }
    };

    let canonical_host = match extract_canonical_host(dto.target.trim()) {
        Ok(h) => h,
        Err(err) => return err_env(catalog, locale_pref, "rules.test", err),
    };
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
    let query = RouteQuery::new(domain, ip).with_app(app.clone(), dto.app_ancestors);

    let snap = rt.cp.routing_snapshot().await;
    let user_rules = rt.cp.list_user_rules().await;
    let decision = snap
        .engine
        .resolve(snap.mode, &snap.selected_outbound, &query);
    let matched_source = classify_matched_source(&decision.matched_rule, &user_rules);
    let latency_cache = rt.latency_cache.read().await.clone();
    let failed_nodes = rt.failed_nodes.read().await.clone();
    let selection = resolve_policy_target_adaptive(
        &decision.outbound,
        &snap.nodes,
        &latency_cache,
        &failed_nodes,
        &rt.adaptive_scorer,
    );

    ok_env(
        catalog,
        locale_pref,
        "rules.test",
        json!({
            "state_version": snap.state_version,
            "input_target": dto.target,
            "canonical_host": canonical_host,
            "app": app,
            "mode": snap.mode.as_str(),
            "matched_rule": decision.matched_rule,
            "matched_source": matched_source,
            "target_policy": selection.target_policy,
            "resolved_outbound": selection.resolved_outbound,
            "fail_closed": selection.fail_closed,
            "fail_closed_reason": selection.fail_closed_reason,
            "fallback_candidates": selection.fallback_candidates,
        }),
        MessageKey::StatusConnected,
        params(&[("version", &snap.state_version.to_string())]),
    )
}

fn classify_matched_source(matched_rule: &str, user_rules: &[flx_core::UserRouteRule]) -> String {
    if let Some(pack_id) = matched_rule.strip_prefix("builtin:") {
        return format!("builtin_service_pack:{pack_id}");
    }
    if matched_rule.starts_with("pinned:") {
        return "anti_self_lockout_pin".to_string();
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
