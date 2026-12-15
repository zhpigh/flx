//! Wave 11A + Wave 16A 4-layer fine-grained routing rules UDS JSON-RPC handlers
//! (`rules.list`, `rules.set`, `rules.test`).
//!
//! Enforces RSI #06 (L-017) zero-trust deserialization via dedicated untrusted ingress DTOs,
//! fail-closed `UntrustedExternal` taint guards, strict Human-only mutation guards,
//! Anti-Self-Lockout protection, endpoint/path canonicalization, and 4-layer attribution.

use std::collections::BTreeMap;

use flx_core::{
    GuardrailError, UntrustedConditionDto, UntrustedNodePolicyDto, list_region_groups_adaptive,
    list_service_pack_summaries,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::handlers::{err_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
pub(crate) use crate::handlers_rules_test::handle_rules_test;
use crate::handlers_util::ok_connected;
use crate::handlers_wave16::{
    handle_node_policies_replace, handle_node_policy_delete, handle_node_policy_set,
    handle_rules_reorder, handle_rules_toggle, node_policy_views,
};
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
    #[serde(default)]
    order: Option<Vec<String>>,
    #[serde(default)]
    node_name: Option<String>,
    #[serde(default)]
    node_policy: Option<UntrustedNodePolicyDto>,
    #[serde(default)]
    mode_override: Option<String>,
    #[serde(default)]
    allow_only: Option<Vec<UntrustedConditionDto>>,
    #[serde(default)]
    direct_bypass: Option<Vec<UntrustedConditionDto>>,
    #[serde(default)]
    node_policies: Option<BTreeMap<String, UntrustedNodePolicyDto>>,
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
    let node_policies = node_policy_views(rt).await;
    let nodes = rt.cp.list_nodes().await;
    let latency_cache = rt.latency_cache.read().await.clone();
    let failed_nodes = rt.failed_nodes.read().await.clone();
    let service_packs = list_service_pack_summaries();
    let region_groups =
        list_region_groups_adaptive(&nodes, &latency_cache, &failed_nodes, &rt.adaptive_scorer);

    ok_connected(
        catalog,
        locale_pref,
        "rules.list",
        status.state_version,
        json!({
            "state_version": status.state_version,
            "rules": rules,
            "node_policies": node_policies,
            "service_packs": service_packs,
            "region_groups": region_groups,
        }),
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

    let inferred_action = if let Some(ref a) = dto.action {
        a.trim().to_ascii_lowercase().replace('-', "_")
    } else if dto.condition.is_none() && dto.node_policies.is_some() {
        "set_node_policies".to_string()
    } else if dto.condition.is_none()
        && dto.node_name.is_some()
        && (dto.node_policy.is_some()
            || dto.mode_override.is_some()
            || dto.allow_only.is_some()
            || dto.direct_bypass.is_some())
    {
        "set_node_policy".to_string()
    } else if dto.condition.is_none() && dto.order.is_some() {
        "reorder".to_string()
    } else {
        "upsert".to_string()
    };
    let reason = dto.reason.as_deref().unwrap_or("rules.set");

    match inferred_action.as_str() {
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
                    let node_policies = node_policy_views(rt).await;
                    ok_connected(
                        catalog,
                        locale_pref,
                        "rules.set",
                        state_version,
                        json!({
                            "state_version": state_version,
                            "action": "upsert",
                            "rule_id": rule.id,
                            "rule": rule.to_view(),
                            "rules_count": rules.len(),
                            "persisted": persisted,
                            "rules": rules,
                            "node_policies": node_policies,
                        }),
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
                    let node_policies = node_policy_views(rt).await;
                    ok_connected(
                        catalog,
                        locale_pref,
                        "rules.set",
                        state_version,
                        json!({
                            "state_version": state_version,
                            "action": "delete",
                            "rule_id": rule_id.trim(),
                            "rules_count": rules.len(),
                            "persisted": persisted,
                            "rules": rules,
                            "node_policies": node_policies,
                        }),
                    )
                }
                Err(err) => err_env(catalog, locale_pref, "rules.set", err),
            }
        }
        "toggle" | "set_enabled" => {
            handle_rules_toggle(
                rt,
                catalog,
                locale_pref,
                &actor,
                &ctx,
                dto.id.as_deref(),
                dto.enabled,
                reason,
            )
            .await
        }
        "reorder" | "set_order" => {
            handle_rules_reorder(
                rt,
                catalog,
                locale_pref,
                &actor,
                &ctx,
                dto.order.as_deref(),
                reason,
            )
            .await
        }
        "set_node_policy" | "node_policy" | "upsert_node_policy" => {
            handle_node_policy_set(
                rt,
                catalog,
                locale_pref,
                &actor,
                &ctx,
                dto.node_name.as_deref(),
                dto.node_policy,
                dto.mode_override,
                dto.allow_only,
                dto.direct_bypass,
                reason,
            )
            .await
        }
        "delete_node_policy" | "clear_node_policy" | "remove_node_policy" => {
            handle_node_policy_delete(
                rt,
                catalog,
                locale_pref,
                &actor,
                &ctx,
                dto.node_name.as_deref(),
                reason,
            )
            .await
        }
        "set_node_policies" | "replace_node_policies" => {
            handle_node_policies_replace(
                rt,
                catalog,
                locale_pref,
                &actor,
                &ctx,
                dto.node_policies,
                reason,
            )
            .await
        }
        other => err_env(
            catalog,
            locale_pref,
            "rules.set",
            GuardrailError::invalid_argument(
                "action",
                &format!(
                    "unsupported rules.set action '{other}' (expected upsert, delete, toggle, reorder, set_node_policy, delete_node_policy, or set_node_policies)"
                ),
            ),
        ),
    }
}
