//! Wave 16A rule toggle, drag-order persistence, and per-node policy (`NodePolicy`) RPC handlers.
//!
//! Invoked exclusively by `handle_rules_set` after strict Human-only and L-010 taint guards.

use std::collections::BTreeMap;

use flx_core::{
    Actor, NodePolicyView, PlaneContext, UntrustedConditionDto, UntrustedNodePolicyDto,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::{Map, Value, json};

use crate::handlers::err_env;
use crate::handlers_util::ok_connected;
use crate::runtime::DaemonRuntime;

#[inline(never)]
pub(crate) async fn node_policy_views(rt: &DaemonRuntime) -> BTreeMap<String, NodePolicyView> {
    rt.cp
        .list_node_policies()
        .await
        .into_iter()
        .map(|(name, policy)| {
            let view = policy.to_view(&name);
            (name, view)
        })
        .collect()
}

#[inline(never)]
pub(crate) async fn rules_set_ok(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    state_version: u64,
    action: &str,
    persisted: bool,
    extra: Vec<(&'static str, Value)>,
) -> ResponseEnvelope {
    let rules: Vec<_> = rt
        .cp
        .list_user_rules()
        .await
        .into_iter()
        .map(|r| r.to_view())
        .collect();
    let node_policies = node_policy_views(rt).await;
    let mut map = Map::new();
    map.insert("state_version".to_string(), json!(state_version));
    map.insert("action".to_string(), json!(action));
    map.insert("rules_count".to_string(), json!(rules.len()));
    map.insert("persisted".to_string(), json!(persisted));
    map.insert("rules".to_string(), json!(rules));
    map.insert("node_policies".to_string(), json!(node_policies));
    for (k, v) in extra {
        map.insert(k.to_string(), v);
    }
    ok_connected(
        catalog,
        locale_pref,
        "rules.set",
        state_version,
        Value::Object(map),
    )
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
            rules_set_ok(
                rt,
                catalog,
                locale_pref,
                state_version,
                "toggle",
                persisted,
                vec![("rule_id", json!(rule.id)), ("rule", json!(rule.to_view()))],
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
    raw_map: Option<BTreeMap<String, UntrustedNodePolicyDto>>,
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
