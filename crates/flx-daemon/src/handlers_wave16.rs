//! Wave 16A rule toggle, drag-order persistence, and per-node policy (`NodePolicy`) RPC handlers.
//!
//! Invoked exclusively by `handle_rules_set` after strict Human-only and L-010 taint guards.

use std::collections::BTreeMap;

use flx_core::cjson as json;
use flx_core::{Actor, PlaneContext, UntrustedConditionDto, UntrustedNodePolicyDto, jval};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::{Map, Value};

use crate::handlers::err_env;
use crate::handlers_rules_app::{enrich_rule_view_json, enrich_rule_views_json};
use crate::handlers_util::{BoxEnvFut, ok_connected};
use crate::runtime::DaemonRuntime;

#[inline(never)]
pub(crate) async fn node_policy_views(rt: &DaemonRuntime) -> Map<String, Value> {
    let mut out = Map::new();
    for (name, policy) in rt.cp.list_node_policies().await {
        let view = policy.to_view(&name);
        out.insert(name, jval(&view));
    }
    out
}

#[inline(never)]
pub(crate) fn rules_set_ok<'a>(
    rt: &'a DaemonRuntime,
    catalog: &'a LocaleCatalog,
    locale_pref: &'a str,
    state_version: u64,
    action: &'a str,
    persisted: bool,
    extra: Vec<(&'static str, Value)>,
) -> BoxEnvFut<'a> {
    Box::pin(async move {
        let raw_rules = rt.cp.list_user_rules().await;
        let exe_map = rt.wave31.app_rule_executables.read().await;
        let rules = enrich_rule_views_json(&raw_rules, &exe_map);
        drop(exe_map);
        let node_policies = node_policy_views(rt).await;
        let mut val = json!({
            "state_version": state_version,
            "action": action,
            "rules_count": rules.len(),
            "persisted": persisted,
            "rules": rules,
            "node_policies": node_policies,
        });
        if let Value::Object(ref mut map) = val {
            for (k, v) in extra {
                map.insert(k.to_string(), v);
            }
        }
        ok_connected(catalog, locale_pref, "rules.set", state_version, val)
    })
}

#[inline(never)]
fn rules_invalid(
    catalog: &LocaleCatalog,
    locale_pref: &str,
    field: &str,
    msg: &str,
) -> ResponseEnvelope {
    crate::handlers_util::invalid_arg_env(catalog, locale_pref, "rules.set", field, msg)
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(crate) async fn handle_rules_toggle(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    actor: &Actor,
    ctx: &PlaneContext,
    id: Option<&str>,
    enabled: Option<bool>,
    reason: &str,
) -> ResponseEnvelope {
    let Some(rule_id) = id else {
        return rules_invalid(catalog, locale_pref, "id", "missing rule id for toggle");
    };
    let Some(enabled) = enabled else {
        return rules_invalid(
            catalog,
            locale_pref,
            "enabled",
            "missing boolean enabled flag for toggle",
        );
    };
    match rt
        .cp
        .toggle_user_rule_with_context(actor, rule_id, enabled, reason, ctx)
        .await
    {
        Ok((state_version, rule, persisted)) => {
            let rule_view = {
                let exe_map = rt.wave31.app_rule_executables.read().await;
                enrich_rule_view_json(&rule, &exe_map)
            };
            rules_set_ok(
                rt,
                catalog,
                locale_pref,
                state_version,
                "toggle",
                persisted,
                vec![("rule_id", json!(rule.id)), ("rule", rule_view)],
            )
            .await
        }
        Err(err) => err_env(catalog, locale_pref, "rules.set", err),
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(crate) async fn handle_rules_reorder(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    actor: &Actor,
    ctx: &PlaneContext,
    order: Option<&[String]>,
    reason: &str,
) -> ResponseEnvelope {
    let Some(order) = order else {
        return rules_invalid(
            catalog,
            locale_pref,
            "order",
            "missing rule id order array for reorder",
        );
    };
    match rt
        .cp
        .reorder_user_rules_with_context(actor, order, reason, ctx)
        .await
    {
        Ok((state_version, ordered_rules, persisted)) => {
            let applied_order: Vec<String> = ordered_rules.into_iter().map(|r| r.id).collect();
            rules_set_ok(
                rt,
                catalog,
                locale_pref,
                state_version,
                "reorder",
                persisted,
                vec![("order", json!(applied_order))],
            )
            .await
        }
        Err(err) => err_env(catalog, locale_pref, "rules.set", err),
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(crate) async fn handle_node_policy_set(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    actor: &Actor,
    ctx: &PlaneContext,
    node_name: Option<&str>,
    nested_policy: Option<UntrustedNodePolicyDto>,
    flat_mode: Option<String>,
    flat_allow: Option<Vec<UntrustedConditionDto>>,
    flat_bypass: Option<Vec<UntrustedConditionDto>>,
    reason: &str,
) -> ResponseEnvelope {
    let Some(node_name) = node_name else {
        return rules_invalid(
            catalog,
            locale_pref,
            "node_name",
            "missing node_name for set_node_policy",
        );
    };
    let policy_dto = nested_policy.unwrap_or_else(|| UntrustedNodePolicyDto {
        mode_override: flat_mode,
        allow_only: flat_allow.unwrap_or_default(),
        direct_bypass: flat_bypass.unwrap_or_default(),
    });
    let policy = match policy_dto.into_validated() {
        Ok(p) => p,
        Err(err) => return err_env(catalog, locale_pref, "rules.set", err),
    };
    match rt
        .cp
        .set_node_policy_with_context(actor, node_name, policy, reason, ctx)
        .await
    {
        Ok((state_version, valid_name, saved_policy, persisted)) => {
            let view = saved_policy.to_view(&valid_name);
            rules_set_ok(
                rt,
                catalog,
                locale_pref,
                state_version,
                "set_node_policy",
                persisted,
                vec![
                    ("node_name", json!(valid_name)),
                    ("node_policy", json!(view)),
                ],
            )
            .await
        }
        Err(err) => err_env(catalog, locale_pref, "rules.set", err),
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(crate) async fn handle_node_policy_delete(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    actor: &Actor,
    ctx: &PlaneContext,
    node_name: Option<&str>,
    reason: &str,
) -> ResponseEnvelope {
    let Some(node_name) = node_name else {
        return rules_invalid(
            catalog,
            locale_pref,
            "node_name",
            "missing node_name for delete_node_policy",
        );
    };
    match rt
        .cp
        .delete_node_policy_with_context(actor, node_name, reason, ctx)
        .await
    {
        Ok((state_version, valid_name, removed, persisted)) => {
            rules_set_ok(
                rt,
                catalog,
                locale_pref,
                state_version,
                "delete_node_policy",
                persisted,
                vec![
                    ("node_name", json!(valid_name)),
                    ("removed", json!(removed)),
                ],
            )
            .await
        }
        Err(err) => err_env(catalog, locale_pref, "rules.set", err),
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(crate) async fn handle_node_policies_replace(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    actor: &Actor,
    ctx: &PlaneContext,
    raw_map: Option<Vec<(String, UntrustedNodePolicyDto)>>,
    reason: &str,
) -> ResponseEnvelope {
    let Some(raw_map) = raw_map else {
        return rules_invalid(
            catalog,
            locale_pref,
            "node_policies",
            "missing node_policies map for set_node_policies",
        );
    };
    let mut validated = BTreeMap::new();
    for (name, dto) in raw_map {
        let policy = match dto.into_validated() {
            Ok(p) => p,
            Err(err) => return err_env(catalog, locale_pref, "rules.set", err),
        };
        validated.insert(name, policy);
    }
    match rt
        .cp
        .replace_node_policies_with_context(actor, validated, reason, ctx)
        .await
    {
        Ok((state_version, _saved, persisted)) => {
            rules_set_ok(
                rt,
                catalog,
                locale_pref,
                state_version,
                "set_node_policies",
                persisted,
                Vec::new(),
            )
            .await
        }
        Err(err) => err_env(catalog, locale_pref, "rules.set", err),
    }
}
