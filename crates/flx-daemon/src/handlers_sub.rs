//! Subscription RPC handlers (`sub.fetch`, `sub.list`, `sub.refresh`):
//! - Parses `Subscription-Userinfo` quota/expiry headers safely (case-insensitive, overflow-checked).
//! - Persists per-group metadata atomically (`0600` + `.bak`, RSI #09) in `subscriptions.json`.
//! - Emits only `SubscriptionMetaView` (`Serialize`-only, RSI #06) — ZERO URL/token leakage.
//! - `sub.refresh` is strictly Human-only and preserves all independent `rules.json` user rules.

use std::time::{SystemTime, UNIX_EPOCH};

use flx_core::{
    DEFAULT_AUTO_REFRESH_SECS, GuardrailError, SubscriptionMeta, SubscriptionMetaView,
    SubscriptionUserinfo, save_subscriptions_atomic, upsert_subscription_meta,
};
use flx_i18n::{LocaleCatalog, MessageKey, ResponseEnvelope, params};
use serde_json::{Value, json};

use crate::handlers::{err_env, ok_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::runtime::DaemonRuntime;
use crate::sub_fetch::{fetch_subscription_body, validate_sub_url};
use crate::sub_parse::parse_subscription_body;

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(crate) fn is_strict_human(actor: &flx_core::Actor, p: &Value) -> bool {
    let explicit_non_human = p
        .get("actor_kind")
        .is_some_and(|v| v.as_str().is_none_or(|s| !s.eq_ignore_ascii_case("human")));
    actor.is_human() && !explicit_non_human
}

async fn record_subscription_meta(
    rt: &DaemonRuntime,
    group: &str,
    fetch_url: &str,
    node_count: usize,
    userinfo: Option<SubscriptionUserinfo>,
    auto_refresh_secs: Option<u64>,
) -> Result<SubscriptionMetaView, GuardrailError> {
    let mut guard = rt.subscriptions.write().await;
    let existing_auto = guard
        .iter()
        .find(|s| s.group == group)
        .map(|s| s.auto_refresh_secs)
        .unwrap_or(DEFAULT_AUTO_REFRESH_SECS);
    let entry = SubscriptionMeta::new(
        group,
        fetch_url,
        node_count,
        userinfo,
        unix_now_secs(),
        auto_refresh_secs.unwrap_or(existing_auto),
    )?;
    let view = entry.to_view();
    let mut next = guard.clone();
    upsert_subscription_meta(&mut next, entry)?;
    let path_opt = rt.subscriptions_path.lock().ok().and_then(|g| g.clone());
    if let Some(path) = path_opt {
        save_subscriptions_atomic(&path, &next)
            .map_err(|e| GuardrailError::invalid_argument("subscriptions_path", &e.to_string()))?;
    }
    *guard = next;
    Ok(view)
}

pub(crate) async fn handle_sub_fetch(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let Some(url) = p.get("url").and_then(Value::as_str) else {
        return err_env(
            catalog,
            locale_pref,
            "sub.fetch",
            GuardrailError::invalid_argument("url", "missing subscription url"),
        );
    };
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "sub.fetch", err),
    };
    if ctx.trust.is_untrusted() {
        let err = rt
            .cp
            .reject_untrusted_action(&actor, "sub.fetch", "sub.fetch", "untrusted_external", &ctx)
            .await;
        return err_env(catalog, locale_pref, "sub.fetch", err);
    }
    let validated = match validate_sub_url(url, rt.allow_loopback_sub_fetch()) {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "sub.fetch", err),
    };
    let group = p
        .get("group")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .unwrap_or_else(|| validated.host.clone());
    let timeout_secs = p
        .get("timeout_secs")
        .and_then(Value::as_u64)
        .unwrap_or(15)
        .clamp(1, 60);
    let auto_refresh_secs = p.get("auto_refresh_secs").and_then(Value::as_u64);

    let fetched =
        match fetch_subscription_body(url, timeout_secs, rt.allow_loopback_sub_fetch()).await {
            Ok(b) => b,
            Err(err) => return err_env(catalog, locale_pref, "sub.fetch", err),
        };
    let parsed = match parse_subscription_body(&fetched.body, &group) {
        Ok(res) => res,
        Err(err) => return err_env(catalog, locale_pref, "sub.fetch", err),
    };

    // Sanitized audit reason: NEVER persist full subscription URL, path, or query tokens.
    let audit_reason = format!("sub.fetch host={}", validated.host);
    let (imported_count, total_nodes) = match rt
        .cp
        .upsert_group_nodes_with_context(&actor, parsed.nodes, &audit_reason, &ctx)
        .await
    {
        Ok(counts) => counts,
        Err(err) => return err_env(catalog, locale_pref, "sub.fetch", err),
    };
    let sub_view = match record_subscription_meta(
        rt,
        &group,
        url,
        imported_count,
        fetched.userinfo,
        auto_refresh_secs,
    )
    .await
    {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "sub.fetch", err),
    };

    let audit_detail = format!(
        "host={},group={},imported={},skipped={},total={}",
        validated.host, group, imported_count, parsed.skipped_count, total_nodes
    );
    match rt
        .cp
        .record_audited_mutation(&actor, "sub_fetch", &audit_reason, audit_detail, &ctx)
        .await
    {
        Ok(state_version) => ok_env(
            catalog,
            locale_pref,
            "sub.fetch",
            json!({
                "group": group,
                "imported_count": imported_count,
                "skipped_count": parsed.skipped_count,
                "total_nodes": total_nodes,
                "warnings": parsed.warnings,
                "subscription": sub_view,
                "state_version": state_version,
            }),
            MessageKey::AuditNodeImported,
            params(&[("count", &imported_count.to_string())]),
        ),
        Err(err) => err_env(catalog, locale_pref, "sub.fetch", err),
    }
}

pub(crate) async fn handle_sub_list(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    if let Err(err) = parse_plane_context(p) {
        return err_env(catalog, locale_pref, "sub.list", err);
    }
    let state_version = rt.cp.status().await.state_version;
    let views: Vec<SubscriptionMetaView> = rt
        .subscriptions
        .read()
        .await
        .iter()
        .map(SubscriptionMeta::to_view)
        .collect();
    let count = views.len();
    ok_env(
        catalog,
        locale_pref,
        "sub.list",
        json!({
            "state_version": state_version,
            "count": count,
            "subscriptions": views,
        }),
        MessageKey::StatusConnected,
        params(&[("version", &state_version.to_string())]),
    )
}

pub(crate) async fn handle_sub_refresh(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "sub.refresh", err),
    };
    if ctx.trust.is_untrusted() {
        let err = rt
            .cp
            .reject_untrusted_action(
                &actor,
                "sub.refresh",
                "sub.refresh",
                "untrusted_external cannot refresh subscriptions",
                &ctx,
            )
            .await;
        return err_env(catalog, locale_pref, "sub.refresh", err);
    }
    if !is_strict_human(&actor, p) {
        return err_env(
            catalog,
            locale_pref,
            "sub.refresh",
            GuardrailError::unauthorized(
                "sub.refresh",
                "subscription refresh is strictly human-only; AI actors are forbidden",
            ),
        );
    }
    let Some(group) = p
        .get("group")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return err_env(
            catalog,
            locale_pref,
            "sub.refresh",
            GuardrailError::invalid_argument("group", "missing subscription group"),
        );
    };
    let timeout_secs = p
        .get("timeout_secs")
        .and_then(Value::as_u64)
        .unwrap_or(15)
        .clamp(1, 60);

    let stored = {
        let guard = rt.subscriptions.read().await;
        guard.iter().find(|s| s.group == group).cloned()
    };
    let Some(meta) = stored else {
        return err_env(
            catalog,
            locale_pref,
            "sub.refresh",
            GuardrailError::not_found(group),
        );
    };

    let fetched = match fetch_subscription_body(
        meta.fetch_url(),
        timeout_secs,
        rt.allow_loopback_sub_fetch(),
    )
    .await
    {
        Ok(f) => f,
        Err(err) => return err_env(catalog, locale_pref, "sub.refresh", err),
    };
    let parsed = match parse_subscription_body(&fetched.body, group) {
        Ok(res) => res,
        Err(err) => return err_env(catalog, locale_pref, "sub.refresh", err),
    };

    // Sanitized audit reason: NEVER persist full subscription URL, path, or query tokens.
    let audit_reason = format!("sub.refresh group={group} host={}", meta.url_host);
    let (imported_count, removed_count, total_nodes) = match rt
        .cp
        .replace_group_nodes_with_context(&actor, group, parsed.nodes, &audit_reason, &ctx)
        .await
    {
        Ok(counts) => counts,
        Err(err) => return err_env(catalog, locale_pref, "sub.refresh", err),
    };
    let view = match record_subscription_meta(
        rt,
        group,
        meta.fetch_url(),
        imported_count,
        fetched.userinfo,
        Some(meta.auto_refresh_secs),
    )
    .await
    {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "sub.refresh", err),
    };

    let audit_detail = format!(
        "host={},group={},imported={},removed={},skipped={},total={}",
        view.url_host, group, imported_count, removed_count, parsed.skipped_count, total_nodes
    );
    match rt
        .cp
        .record_audited_mutation(&actor, "sub_refresh", &audit_reason, audit_detail, &ctx)
        .await
    {
        Ok(state_version) => ok_env(
            catalog,
            locale_pref,
            "sub.refresh",
            json!({
                "group": group,
                "imported_count": imported_count,
                "removed_count": removed_count,
                "skipped_count": parsed.skipped_count,
                "total_nodes": total_nodes,
                "warnings": parsed.warnings,
                "subscription": view,
                "state_version": state_version,
            }),
            MessageKey::AuditNodeImported,
            params(&[("count", &imported_count.to_string())]),
        ),
        Err(err) => err_env(catalog, locale_pref, "sub.refresh", err),
    }
}
