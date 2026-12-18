//! Human-only `sub.remove` RPC handler with RSI #09/#12 atomic persistence & rollback.
//!
//! - Strictly rejects AI actors and `UntrustedExternal` callers (L-010).
//! - Removes subscription metadata from `subscriptions.json` and, when `remove_nodes` is true
//!   (default), deletes all non-builtin nodes in that group (or ungrouped nodes when `group == ""`).
//! - Safely switches `selected_outbound` to the first remaining real (non-placeholder) node or
//!   `"direct"` whenever the active outbound was removed.
//! - Rolls back `subscriptions.json` atomically if `profile.json` commit fails.

use flx_core::cjson as json;
use flx_core::{GuardrailError, MAX_SUBSCRIPTION_GROUP_LEN, save_subscriptions_atomic};
use flx_i18n::{LocaleCatalog, MessageKey, ResponseEnvelope, params};
use serde_json::Value;

use crate::handlers::{err_env, ok_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::handlers_sub::is_strict_human;
use crate::runtime::DaemonRuntime;

pub(crate) async fn handle_sub_remove(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    match run_sub_remove(rt, catalog, locale_pref, p).await {
        Ok(env) => env,
        Err(err) => err_env(catalog, locale_pref, "sub.remove", err),
    }
}

async fn run_sub_remove(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> Result<ResponseEnvelope, GuardrailError> {
    let actor = parse_actor(p);
    let ctx = parse_plane_context(p)?;
    if ctx.trust.is_untrusted() {
        return Err(rt
            .cp
            .reject_untrusted_action(
                &actor,
                "sub.remove",
                "sub.remove",
                "untrusted_external cannot remove subscriptions or nodes",
                &ctx,
            )
            .await);
    }
    if !is_strict_human(&actor, p) {
        return Err(GuardrailError::unauthorized(
            "sub.remove",
            "subscription removal is strictly human-only; AI actors are forbidden",
        ));
    }

    let raw_group = match p.get("group") {
        Some(Value::String(s)) => {
            if s.chars().any(char::is_control) {
                return Err(GuardrailError::invalid_argument(
                    "group",
                    "subscription group must not contain control characters",
                ));
            }
            let trimmed = s.trim();
            if trimmed.len() > MAX_SUBSCRIPTION_GROUP_LEN {
                return Err(GuardrailError::invalid_argument(
                    "group",
                    "subscription group exceeds 128 byte limit",
                ));
            }
            trimmed.to_string()
        }
        _ => {
            return Err(GuardrailError::invalid_argument(
                "group",
                "group must be a string (use \"\" to clear ungrouped nodes)",
            ));
        }
    };

    let remove_nodes = match p.get("remove_nodes") {
        None | Some(Value::Null) => true,
        Some(Value::Bool(b)) => *b,
        Some(_) => {
            return Err(GuardrailError::invalid_argument(
                "remove_nodes",
                "remove_nodes must be a boolean",
            ));
        }
    };

    let reason = crate::handlers_util::param_str(p, "reason")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("sub.remove");

    let mut sub_guard = rt.subscriptions.write().await;
    let prev_subs = sub_guard.clone();
    let had_sub_meta = !raw_group.is_empty() && prev_subs.iter().any(|s| s.group == raw_group);
    let has_group_nodes = if raw_group.is_empty() {
        true
    } else {
        rt.cp
            .list_nodes()
            .await
            .iter()
            .any(|n| n.group.as_deref() == Some(raw_group.as_str()))
    };

    if !raw_group.is_empty() {
        if !remove_nodes && !had_sub_meta {
            return Err(GuardrailError::not_found(&raw_group));
        }
        if !had_sub_meta && !has_group_nodes {
            return Err(GuardrailError::not_found(&raw_group));
        }
    }

    let mut next_subs = prev_subs.clone();
    if had_sub_meta {
        next_subs.retain(|s| s.group != raw_group);
    }

    let path_opt = rt.subscriptions_path.lock().ok().and_then(|g| g.clone());
    if had_sub_meta && let Some(ref path) = path_opt {
        save_subscriptions_atomic(path, &next_subs)
            .map_err(|e| GuardrailError::invalid_argument("subscriptions_path", &e.to_string()))?;
    }

    let audit_reason = if raw_group.is_empty() {
        format!("{reason} group=<ungrouped>")
    } else {
        format!("{reason} group={raw_group}")
    };

    let removal = match rt
        .cp
        .remove_group_nodes_with_context(&actor, &raw_group, remove_nodes, &audit_reason, &ctx)
        .await
    {
        Ok(outcome) => outcome,
        Err(err) => {
            if had_sub_meta && let Some(ref path) = path_opt {
                let _ = save_subscriptions_atomic(path, &prev_subs);
            }
            return Err(err);
        }
    };

    *sub_guard = next_subs;
    drop(sub_guard);
    if had_sub_meta {
        rt.sub_scheduler.remove_schedule(&raw_group);
    }

    if !removal.removed_names.is_empty() {
        let mut cache = rt.latency_cache.write().await;
        let mut status_cache = rt.probe_status_cache.write().await;
        let mut failed = rt.failed_nodes.write().await;
        for name in &removal.removed_names {
            cache.remove(name);
            status_cache.remove(name);
            failed.remove(name);
            rt.adaptive_scorer.remove_node(name);
        }
    }

    let removed_nodes_count = removal.removed_names.len();
    let group_label = if raw_group.is_empty() {
        "ungrouped"
    } else {
        raw_group.as_str()
    };
    let audit_detail = format!(
        "group={},remove_nodes={},removed_sub={},removed_nodes={},remaining_nodes={},selected_outbound={},switched={}",
        group_label,
        remove_nodes,
        had_sub_meta,
        removed_nodes_count,
        removal.remaining_nodes_count,
        removal.selected_outbound,
        removal.switched_outbound,
    );
    let state_version = rt
        .cp
        .record_audited_mutation(&actor, "sub_remove", &audit_reason, audit_detail, &ctx)
        .await?;

    Ok(ok_env(
        catalog,
        locale_pref,
        "sub.remove",
        json!({
            "group": raw_group,
            "remove_nodes": remove_nodes,
            "removed_subscription": had_sub_meta,
            "removed_nodes_count": removed_nodes_count,
            "remaining_nodes_count": removal.remaining_nodes_count,
            "selected_outbound": removal.selected_outbound,
            "switched_outbound": removal.switched_outbound,
            "state_version": state_version,
        }),
        MessageKey::AuditSubRemoved,
        params(&[
            ("group", group_label),
            ("count", &removed_nodes_count.to_string()),
        ]),
    ))
}
