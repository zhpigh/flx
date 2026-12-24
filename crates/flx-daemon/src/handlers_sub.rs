//! Subscription RPC handlers (`sub.fetch`, `sub.list`, `sub.refresh`):
//! - Parses `Subscription-Userinfo` quota/expiry headers safely (case-insensitive, overflow-checked).
//! - P1-4: Pre-validates group, URL length, and 64-group cap BEFORE fetching or mutating `profile.json`,
//!   and commits `subscriptions.json` + `profile.json` under lock with rollback on failure.
//! - Emits only `SubscriptionMetaView` (`Serialize`-only, RSI #06) — ZERO URL/token leakage.
//! - `sub.refresh` is strictly Human-only and preserves all independent `rules.json` user rules.

use flx_core::cjson as json;
use flx_core::{
    GuardrailError, SubFetchVia, SubscriptionMeta, SubscriptionMetaView, save_subscriptions_atomic,
};
use flx_i18n::{LocaleCatalog, MessageKey, ResponseEnvelope, params};
use serde_json::Value;

use crate::handlers::{err_env, ok_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::handlers_sub_upsert::{
    parse_and_validate_group, parse_sub_fetch_opts_params, persist_sub_sync_error,
    prepare_and_save_subs, prevalidate_sub_fetch,
};
use crate::handlers_util::ok_connected;
use crate::runtime::DaemonRuntime;
use crate::sub_fetch::validate_sub_url;
use crate::sub_fetch_opts::{SubFetchOptions, fetch_subscription_body_with_opts};
use crate::sub_parse::parse_subscription_body_with_opts;

pub(crate) fn is_strict_human(actor: &flx_core::Actor, p: &Value) -> bool {
    let explicit_non_human = p
        .get("actor_kind")
        .is_some_and(|v| v.as_str().is_none_or(|s| !s.eq_ignore_ascii_case("human")));
    actor.is_human() && !explicit_non_human
}

pub(crate) async fn handle_sub_fetch(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    match run_sub_fetch(rt, catalog, locale_pref, p).await {
        Ok(env) => env,
        Err(err) => err_env(catalog, locale_pref, "sub.fetch", err),
    }
}

async fn run_sub_fetch(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> Result<ResponseEnvelope, GuardrailError> {
    let raw_url = crate::handlers_util::param_str(p, "url")
        .ok_or_else(|| GuardrailError::invalid_argument("url", "missing subscription url"))?;
    let actor = parse_actor(p);
    let ctx = parse_plane_context(p)?;
    if ctx.trust.is_untrusted() {
        return Err(rt
            .cp
            .reject_untrusted_action(&actor, "sub.fetch", "sub.fetch", "untrusted_external", &ctx)
            .await);
    }
    let unpacked = flx_core::unwrap_subscription_deeplink_syntax(raw_url)
        .map_err(|e| GuardrailError::invalid_argument("url", &e.to_string()))?;
    let validated = validate_sub_url(&unpacked.url, rt.allow_loopback_sub_fetch())?;
    let url = validated.normalized_url.as_str();
    let group = parse_and_validate_group(p, &validated.host)?;
    let timeout_secs = p
        .get("timeout_secs")
        .and_then(Value::as_u64)
        .unwrap_or(15)
        .clamp(1, 60);
    let auto_refresh_secs = p.get("auto_refresh_secs").and_then(Value::as_u64);
    let filter_info_nodes = p
        .get("filter_info_nodes")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let (fetch_via, user_agent) = parse_sub_fetch_opts_params(p, SubFetchVia::Auto, "flx")?;
    prevalidate_sub_fetch(rt, &group, url, auto_refresh_secs).await?;
    let proxy_addr = rt.mixed.read().await.as_ref().map(|h| h.listen_addr);
    let opts = SubFetchOptions {
        fetch_via,
        user_agent: user_agent.clone(),
        proxy_addr,
    };
    let fetched = match fetch_subscription_body_with_opts(
        url,
        timeout_secs,
        rt.allow_loopback_sub_fetch(),
        &opts,
    )
    .await
    {
        Ok(v) => v,
        Err(err) => {
            let msg = err
                .diagnostic
                .clone()
                .unwrap_or_else(|| format!("{:?}", err.code));
            persist_sub_sync_error(rt, &group, &msg).await;
            return Err(err);
        }
    };
    let parsed = parse_subscription_body_with_opts(
        &fetched.body,
        &group,
        filter_info_nodes,
        rt.allow_loopback_sub_fetch(),
    )?;

    let audit_reason = format!("sub.fetch host={}", validated.host);
    let mut sub_guard = rt.subscriptions.write().await;
    let (next_subs, sub_view, path_opt) = prepare_and_save_subs(
        rt,
        &sub_guard,
        &group,
        url,
        parsed.nodes.len(),
        fetched.userinfo,
        auto_refresh_secs,
        fetch_via,
        &user_agent,
    )?;
    let (imported_count, total_nodes) = match rt
        .cp
        .upsert_group_nodes_with_context(&actor, parsed.nodes, &audit_reason, &ctx)
        .await
    {
        Ok(counts) => counts,
        Err(err) => {
            if let Some(ref path) = path_opt {
                let _ = save_subscriptions_atomic(path, &sub_guard);
            }
            return Err(err);
        }
    };
    *sub_guard = next_subs;
    drop(sub_guard);

    let audit_detail = format!(
        "host={},group={},imported={},skipped={},total={}",
        validated.host, group, imported_count, parsed.skipped_count, total_nodes
    );
    let state_version = rt
        .audit_mutation(&actor, "sub_fetch", &audit_reason, audit_detail, &ctx)
        .await?;
    Ok(ok_env(
        catalog,
        locale_pref,
        "sub.fetch",
        json!({
            "group": group,
            "format": parsed.format,
            "imported_count": imported_count,
            "skipped_count": parsed.skipped_count,
            "filtered_info_count": parsed.filtered_info_count,
            "rules_count": parsed.rules_count,
            "total_nodes": total_nodes,
            "info_metadata": parsed.info_metadata,
            "warning_count": parsed.warnings.len(),
            "warnings": parsed.warnings,
            "structured_warnings": parsed.structured_warnings,
            "subscription": sub_view,
            "state_version": state_version,
        }),
        MessageKey::AuditNodeImported,
        params(&[("count", &imported_count.to_string())]),
    ))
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
    let state_version = rt.state_version().await;
    let views: Vec<SubscriptionMetaView> = rt
        .subscriptions
        .read()
        .await
        .iter()
        .map(SubscriptionMeta::to_view)
        .collect();
    let nodes = rt.list_nodes().await;
    let health_summary = rt
        .adaptive_scorer
        .summarize_subscription_health_with_registry(&nodes, &rt.cp.dialer_registry());
    let count = views.len();
    ok_connected(
        catalog,
        locale_pref,
        "sub.list",
        state_version,
        json!({
            "state_version": state_version,
            "count": count,
            "subscriptions": views,
            "quarantined_count": health_summary.quarantined_count,
            "healthy_count": health_summary.healthy_count,
            "health_summary": health_summary,
        }),
    )
}

pub(crate) async fn handle_sub_refresh(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    match run_sub_refresh(rt, catalog, locale_pref, p).await {
        Ok(env) => env,
        Err(err) => err_env(catalog, locale_pref, "sub.refresh", err),
    }
}

async fn run_sub_refresh(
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
                "sub.refresh",
                "sub.refresh",
                "untrusted_external cannot refresh subscriptions",
                &ctx,
            )
            .await);
    }
    if !is_strict_human(&actor, p) {
        return Err(GuardrailError::unauthorized(
            "sub.refresh",
            "subscription refresh is strictly human-only; AI actors are forbidden",
        ));
    }
    let group = crate::handlers_util::param_str(p, "group")
        .or_else(|| crate::handlers_util::param_str(p, "id"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| GuardrailError::invalid_argument("group", "missing subscription group"))?;
    let timeout_secs = p
        .get("timeout_secs")
        .and_then(Value::as_u64)
        .unwrap_or(15)
        .clamp(1, 60);

    let meta = rt
        .subscriptions
        .read()
        .await
        .iter()
        .find(|s| s.group == group)
        .cloned()
        .ok_or_else(|| GuardrailError::not_found(group))?;

    let allow_lb = rt.allow_loopback_sub_fetch();
    let (fetch_via, user_agent) = parse_sub_fetch_opts_params(p, meta.fetch_via, &meta.user_agent)?;
    let proxy_addr = rt.mixed.read().await.as_ref().map(|h| h.listen_addr);
    let opts = SubFetchOptions {
        fetch_via,
        user_agent: user_agent.clone(),
        proxy_addr,
    };
    let fetched =
        match fetch_subscription_body_with_opts(meta.fetch_url(), timeout_secs, allow_lb, &opts)
            .await
        {
            Ok(v) => v,
            Err(err) => {
                let msg = err
                    .diagnostic
                    .clone()
                    .unwrap_or_else(|| format!("{:?}", err.code));
                persist_sub_sync_error(rt, group, &msg).await;
                return Err(err);
            }
        };
    let filter_info = p
        .get("filter_info_nodes")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let parsed =
        match parse_subscription_body_with_opts(&fetched.body, group, filter_info, allow_lb) {
            Ok(v) => v,
            Err(err) => {
                let msg = err
                    .diagnostic
                    .clone()
                    .unwrap_or_else(|| format!("{:?}", err.code));
                persist_sub_sync_error(rt, group, &msg).await;
                return Err(err);
            }
        };

    let audit_reason = format!("sub.refresh group={group} host={}", meta.url_host);
    let mut sub_guard = rt.subscriptions.write().await;
    let (next_subs, view, path_opt) = prepare_and_save_subs(
        rt,
        &sub_guard,
        group,
        meta.fetch_url(),
        parsed.nodes.len(),
        fetched.userinfo,
        Some(meta.auto_refresh_secs),
        fetch_via,
        &user_agent,
    )?;
    let (imported_count, removed_count, total_nodes) = match rt
        .cp
        .replace_group_nodes_with_context(&actor, group, parsed.nodes, &audit_reason, &ctx)
        .await
    {
        Ok(counts) => counts,
        Err(err) => {
            if let Some(ref path) = path_opt {
                let _ = save_subscriptions_atomic(path, &sub_guard);
            }
            return Err(err);
        }
    };
    *sub_guard = next_subs;
    drop(sub_guard);

    let audit_detail = format!(
        "host={},group={},imported={},removed={},skipped={},total={}",
        view.url_host, group, imported_count, removed_count, parsed.skipped_count, total_nodes
    );
    let state_version = rt
        .audit_mutation(&actor, "sub_refresh", &audit_reason, audit_detail, &ctx)
        .await?;
    Ok(ok_env(
        catalog,
        locale_pref,
        "sub.refresh",
        json!({
            "group": group,
            "format": parsed.format,
            "imported_count": imported_count,
            "removed_count": removed_count,
            "skipped_count": parsed.skipped_count,
            "filtered_info_count": parsed.filtered_info_count,
            "rules_count": parsed.rules_count,
            "total_nodes": total_nodes,
            "info_metadata": parsed.info_metadata,
            "warning_count": parsed.warnings.len(),
            "warnings": parsed.warnings,
            "structured_warnings": parsed.structured_warnings,
            "subscription": view,
            "state_version": state_version,
        }),
        MessageKey::AuditNodeImported,
        params(&[("count", &imported_count.to_string())]),
    ))
}
