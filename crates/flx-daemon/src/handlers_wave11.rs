//! Wave 11A + Wave 16A 4-layer fine-grained routing rules UDS JSON-RPC handlers
//! (`rules.list`, `rules.set`, `rules.test`).
//!
//! Enforces RSI #06 (L-017) zero-trust deserialization via dedicated untrusted ingress DTOs,
//! fail-closed `UntrustedExternal` taint guards, strict Human-only mutation guards,
//! Anti-Self-Lockout protection, endpoint/path canonicalization, and 4-layer attribution.

use std::future::Future;
use std::pin::Pin;

use flx_core::cjson as json;
use flx_core::{
    GuardrailError, JsonObj, UntrustedConditionDto, UntrustedNodePolicyDto,
    list_region_groups_adaptive, list_service_pack_summaries,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_mode::attach_selective_disconnect_facts;
pub(crate) use crate::handlers_rules_test::handle_rules_test;
use crate::handlers_util::{ok_connected, parse_strict_human_ctx};
use crate::handlers_wave16::{
    handle_node_policies_replace, handle_node_policy_delete, handle_node_policy_set,
    handle_rules_reorder, handle_rules_toggle, node_policy_views, rules_set_ok,
};
use crate::runtime::DaemonRuntime;

fn erase_env_fut<'a, F>(fut: F) -> Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>
where
    F: Future<Output = ResponseEnvelope> + Send + 'a,
{
    Box::pin(fut)
}

#[derive(Debug)]
struct UntrustedRuleSetDto {
    action: Option<String>,
    id: Option<String>,
    condition: Option<UntrustedConditionDto>,
    outbound: Option<String>,
    enabled: Option<bool>,
    note: Option<String>,
    reason: Option<String>,
    order: Option<Vec<String>>,
    node_name: Option<String>,
    node_policy: Option<UntrustedNodePolicyDto>,
    mode_override: Option<String>,
    allow_only: Option<Vec<UntrustedConditionDto>>,
    direct_bypass: Option<Vec<UntrustedConditionDto>>,
    node_policies: Option<Vec<(String, UntrustedNodePolicyDto)>>,
}

#[inline(never)]
fn parse_opt_cond_vec(
    obj: &JsonObj<'_>,
    key: &str,
) -> Result<Option<Vec<UntrustedConditionDto>>, GuardrailError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(arr)) => arr
            .iter()
            .map(UntrustedConditionDto::from_json_value)
            .collect::<Result<Vec<_>, _>>()
            .map(Some),
        Some(_) => Err(GuardrailError::invalid_argument(
            key,
            "expected condition array",
        )),
    }
}

#[inline(never)]
fn parse_rule_set_dto(p: &Value) -> Result<Box<UntrustedRuleSetDto>, GuardrailError> {
    let obj = JsonObj::from_value(p, false)?;
    let condition = match obj.get("condition") {
        None | Some(Value::Null) => None,
        Some(v) => Some(UntrustedConditionDto::from_json_value(v)?),
    };
    let node_policy = match obj.get("node_policy") {
        None | Some(Value::Null) => None,
        Some(v) => Some(UntrustedNodePolicyDto::from_json_value(v)?),
    };
    let node_policies = match obj.get("node_policies") {
        None | Some(Value::Null) => None,
        Some(Value::Object(m)) => {
            let mut out = Vec::with_capacity(m.len());
            for (k, v) in m {
                out.push((k.clone(), UntrustedNodePolicyDto::from_json_value(v)?));
            }
            Some(out)
        }
        Some(_) => {
            return Err(GuardrailError::invalid_argument(
                "node_policies",
                "expected object map",
            ));
        }
    };
    Ok(Box::new(UntrustedRuleSetDto {
        action: obj.opt_str("action")?,
        id: obj.opt_str("id")?,
        condition,
        outbound: obj.opt_str("outbound")?,
        enabled: obj.opt_bool("enabled")?,
        note: obj.opt_str("note")?,
        reason: obj.opt_str("reason")?,
        order: obj.opt_str_vec("order")?,
        node_name: obj.opt_str("node_name")?,
        node_policy,
        mode_override: obj.opt_str("mode_override")?,
        allow_only: parse_opt_cond_vec(&obj, "allow_only")?,
        direct_bypass: parse_opt_cond_vec(&obj, "direct_bypass")?,
        node_policies,
    }))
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
    let (actor, ctx) = match parse_strict_human_ctx(
        rt,
        catalog,
        locale_pref,
        p,
        ("rules.set", "rules.set"),
        "untrusted_external cannot mutate persistent routing rules",
        "persistent routing rules are strictly human-only; AI actors must use ephemeral lease.add",
    )
    .await
    {
        Ok(v) => v,
        Err(env) => return env,
    };
    let dto = match parse_rule_set_dto(p) {
        Ok(d) => d,
        Err(err) => return err_env(catalog, locale_pref, "rules.set", err),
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
    let old_ruleset = rt.current_ruleset().await;

    let mut env = match inferred_action.as_str() {
        "upsert" | "add" | "update" => {
            let Some(cond_dto) = dto.condition else {
                return crate::handlers_util::invalid_arg_env(
                    catalog,
                    locale_pref,
                    "rules.set",
                    "condition",
                    "missing rule condition object",
                );
            };
            let condition = match cond_dto.into_validated() {
                Ok(c) => c,
                Err(err) => return err_env(catalog, locale_pref, "rules.set", err),
            };
            let Some(outbound) = dto.outbound.as_deref() else {
                return crate::handlers_util::invalid_arg_env(
                    catalog,
                    locale_pref,
                    "rules.set",
                    "outbound",
                    "missing outbound target",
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
                    rules_set_ok(
                        rt,
                        catalog,
                        locale_pref,
                        state_version,
                        "upsert",
                        persisted,
                        vec![("rule_id", json!(rule.id)), ("rule", json!(rule.to_view()))],
                    )
                    .await
                }
                Err(err) => err_env(catalog, locale_pref, "rules.set", err),
            }
        }
        "delete" | "remove" => {
            let Some(rule_id) = dto.id.as_deref() else {
                return crate::handlers_util::invalid_arg_env(
                    catalog,
                    locale_pref,
                    "rules.set",
                    "id",
                    "missing rule id for delete",
                );
            };
            match rt
                .cp
                .delete_user_rule_with_context(&actor, rule_id, reason, &ctx)
                .await
            {
                Ok((state_version, persisted)) => {
                    rules_set_ok(
                        rt,
                        catalog,
                        locale_pref,
                        state_version,
                        "delete",
                        persisted,
                        vec![("rule_id", json!(rule_id.trim()))],
                    )
                    .await
                }
                Err(err) => err_env(catalog, locale_pref, "rules.set", err),
            }
        }
        "toggle" | "set_enabled" => {
            erase_env_fut(handle_rules_toggle(
                rt,
                catalog,
                locale_pref,
                &actor,
                &ctx,
                dto.id.as_deref(),
                dto.enabled,
                reason,
            ))
            .await
        }
        "reorder" | "set_order" => {
            erase_env_fut(handle_rules_reorder(
                rt,
                catalog,
                locale_pref,
                &actor,
                &ctx,
                dto.order.as_deref(),
                reason,
            ))
            .await
        }
        "set_node_policy" | "node_policy" | "upsert_node_policy" => {
            erase_env_fut(handle_node_policy_set(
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
            ))
            .await
        }
        "delete_node_policy" | "clear_node_policy" | "remove_node_policy" => {
            erase_env_fut(handle_node_policy_delete(
                rt,
                catalog,
                locale_pref,
                &actor,
                &ctx,
                dto.node_name.as_deref(),
                reason,
            ))
            .await
        }
        "set_node_policies" | "replace_node_policies" => {
            erase_env_fut(handle_node_policies_replace(
                rt,
                catalog,
                locale_pref,
                &actor,
                &ctx,
                dto.node_policies,
                reason,
            ))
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
    };
    if env.ok {
        let report = rt.reconcile_selective_disconnect(&old_ruleset).await;
        attach_selective_disconnect_facts(&mut env, &report);
    }
    env
}
