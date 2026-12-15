//! Wave 16A rule toggle, drag-order persistence, and per-node policy (`NodePolicy`) RPC handlers.
//!
//! Invoked exclusively by `handle_rules_set` after strict Human-only and L-010 taint guards.

use std::collections::BTreeMap;

use flx_core::{
    Actor, GuardrailError, NodePolicyView, PlaneContext, UntrustedConditionDto,
    UntrustedNodePolicyDto,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::json;

use crate::handlers::err_env;
use crate::handlers_util::ok_connected;
use crate::runtime::DaemonRuntime;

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

#[allow(clippy::too_many_arguments)]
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
        return err_env(
            catalog,
            locale_pref,
            "rules.set",
            GuardrailError::invalid_argument("id", "missing rule id for toggle"),
        );
    };
    let Some(enabled) = enabled else {
        return err_env(
            catalog,
            locale_pref,
            "rules.set",
            GuardrailError::invalid_argument("enabled", "missing boolean enabled flag for toggle"),
        );
    };
    match rt
        .cp
        .toggle_user_rule_with_context(actor, rule_id, enabled, reason, ctx)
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
                    "action": "toggle",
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

#[allow(clippy::too_many_arguments)]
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
        return err_env(
            catalog,
            locale_pref,
            "rules.set",
            GuardrailError::invalid_argument("order", "missing rule id order array for reorder"),
        );
    };
    match rt
        .cp
        .reorder_user_rules_with_context(actor, order, reason, ctx)
        .await
    {
        Ok((state_version, ordered_rules, persisted)) => {
            let rules: Vec<_> = ordered_rules.into_iter().map(|r| r.to_view()).collect();
            let applied_order: Vec<&str> = rules.iter().map(|r| r.id.as_str()).collect();
            let node_policies = node_policy_views(rt).await;
            ok_connected(
                catalog,
                locale_pref,
                "rules.set",
                state_version,
                json!({
                    "state_version": state_version,
                    "action": "reorder",
                    "order": applied_order,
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

#[allow(clippy::too_many_arguments)]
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
        return err_env(
            catalog,
            locale_pref,
            "rules.set",
            GuardrailError::invalid_argument("node_name", "missing node_name for set_node_policy"),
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
                    "action": "set_node_policy",
                    "node_name": valid_name,
                    "node_policy": saved_policy.to_view(&valid_name),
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

#[allow(clippy::too_many_arguments)]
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
        return err_env(
            catalog,
            locale_pref,
            "rules.set",
            GuardrailError::invalid_argument(
                "node_name",
                "missing node_name for delete_node_policy",
            ),
        );
    };
    match rt
        .cp
        .delete_node_policy_with_context(actor, node_name, reason, ctx)
        .await
    {
        Ok((state_version, valid_name, removed, persisted)) => {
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
                    "action": "delete_node_policy",
                    "node_name": valid_name,
                    "removed": removed,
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

#[allow(clippy::too_many_arguments)]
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
        return err_env(
            catalog,
            locale_pref,
            "rules.set",
            GuardrailError::invalid_argument(
                "node_policies",
                "missing node_policies map for set_node_policies",
            ),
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
                    "action": "set_node_policies",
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
