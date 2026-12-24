//! Subscription metadata upsert (`sub.upsert`) and sync-error persistence helpers.

use std::path::PathBuf;

use flx_core::cjson as json;
use flx_core::{
    DEFAULT_AUTO_REFRESH_SECS, GuardrailError, MAX_SUBSCRIPTION_GROUP_LEN, MAX_SUBSCRIPTION_GROUPS,
    SubFetchVia, SubscriptionMeta, SubscriptionMetaView, SubscriptionUserinfo,
    normalize_sub_user_agent, sanitize_sync_error, save_subscriptions_atomic,
    upsert_subscription_meta,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::{err_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::handlers_sub::is_strict_human;
use crate::handlers_util::ok_connected;
use crate::handlers_wave18_pair::now_unix_secs;
use crate::runtime::DaemonRuntime;
use crate::sub_fetch::validate_sub_url;

/// Validate and normalize the optional `group` (or `name` alias) parameter for `sub.fetch`.
pub(crate) fn parse_and_validate_group(
    p: &Value,
    default_host: &str,
) -> Result<String, GuardrailError> {
    let field = p
        .get("group")
        .filter(|v| !v.is_null())
        .or_else(|| p.get("name"));
    let raw = match field {
        None | Some(Value::Null) => default_host,
        Some(Value::String(s)) => {
            if s.chars().any(char::is_control) {
                return Err(GuardrailError::invalid_argument(
                    "group",
                    "subscription group must not contain control characters",
                ));
            }
            let trimmed = s.trim();
            if trimmed.is_empty() {
                default_host
            } else {
                trimmed
            }
        }
        Some(_) => {
            return Err(GuardrailError::invalid_argument(
                "group",
                "subscription group must be a string",
            ));
        }
    };
    if raw.is_empty() || raw.len() > MAX_SUBSCRIPTION_GROUP_LEN || raw.chars().any(char::is_control)
    {
        return Err(GuardrailError::invalid_argument(
            "group",
            "subscription group must be 1..=128 printable bytes",
        ));
    }
    Ok(raw.to_string())
}

pub(crate) async fn prevalidate_sub_fetch(
    rt: &DaemonRuntime,
    group: &str,
    url: &str,
    auto_refresh_secs: Option<u64>,
) -> Result<(), GuardrailError> {
    let _ = SubscriptionMeta::new(
        group,
        url,
        0,
        None,
        0,
        auto_refresh_secs.unwrap_or(DEFAULT_AUTO_REFRESH_SECS),
    )?;
    let guard = rt.subscriptions.read().await;
    if !guard.iter().any(|s| s.group == group) && guard.len() >= MAX_SUBSCRIPTION_GROUPS {
        return Err(GuardrailError::invalid_argument(
            "group",
            "maximum subscription group capacity (64) reached",
        ));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare_and_save_subs(
    rt: &DaemonRuntime,
    current: &[SubscriptionMeta],
    group: &str,
    fetch_url: &str,
    node_count: usize,
    userinfo: Option<SubscriptionUserinfo>,
    auto_refresh_secs: Option<u64>,
    fetch_via: SubFetchVia,
    user_agent: &str,
) -> Result<(Vec<SubscriptionMeta>, SubscriptionMetaView, Option<PathBuf>), GuardrailError> {
    let existing_auto = current
        .iter()
        .find(|s| s.group == group)
        .map(|s| s.auto_refresh_secs)
        .unwrap_or(DEFAULT_AUTO_REFRESH_SECS);
    let entry = SubscriptionMeta::new(
        group,
        fetch_url,
        node_count,
        userinfo,
        now_unix_secs(),
        auto_refresh_secs.unwrap_or(existing_auto),
    )?
    .with_fetch_options(fetch_via, user_agent, None)?;
    let view = entry.to_view();
    let mut next = current.to_vec();
    upsert_subscription_meta(&mut next, entry)?;
    let path_opt = rt.subscriptions_path.lock().ok().and_then(|g| g.clone());
    if let Some(ref path) = path_opt {
        save_subscriptions_atomic(path, &next)
            .map_err(|e| GuardrailError::invalid_argument("subscriptions_path", &e.to_string()))?;
    }
    Ok((next, view, path_opt))
}

/// Parse optional `fetch_via` and `user_agent` overrides from RPC params.
pub(crate) fn parse_sub_fetch_opts_params(
    p: &Value,
    default_via: SubFetchVia,
    default_ua: &str,
) -> Result<(SubFetchVia, String), GuardrailError> {
    let fetch_via = match p.get("fetch_via") {
        None | Some(Value::Null) => default_via,
        Some(Value::String(s)) => SubFetchVia::parse(s)?,
        Some(_) => {
            return Err(GuardrailError::invalid_argument(
                "fetch_via",
                "fetch_via must be a string (auto | direct | proxy)",
            ));
        }
    };
    let user_agent = match p.get("user_agent") {
        None | Some(Value::Null) => normalize_sub_user_agent(default_ua)?,
        Some(Value::String(s)) => normalize_sub_user_agent(s)?,
        Some(_) => {
            return Err(GuardrailError::invalid_argument(
                "user_agent",
                "user_agent must be a string",
            ));
        }
    };
    Ok((fetch_via, user_agent))
}

/// Persist `sync_error` on an existing subscription without wiping cached nodes.
pub(crate) async fn persist_sub_sync_error(rt: &DaemonRuntime, group: &str, err: &str) {
    let sanitized = sanitize_sync_error(Some(err));
    let mut guard = rt.subscriptions.write().await;
    if let Some(meta) = guard.iter_mut().find(|s| s.group == group) {
        meta.sync_error = sanitized;
        let path_opt = rt.subscriptions_path.lock().ok().and_then(|g| g.clone());
        if let Some(ref path) = path_opt {
            let _ = save_subscriptions_atomic(path, &guard);
        }
    }
}

/// Human-only `sub.upsert` RPC: create or update subscription metadata (`url`, `auto_refresh_secs`,
/// `fetch_via`, `user_agent`) while preserving cached nodes and existing fields on edit.
pub(crate) async fn handle_sub_upsert(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    match run_sub_upsert(rt, catalog, locale_pref, p).await {
        Ok(env) => env,
        Err(err) => err_env(catalog, locale_pref, "sub.upsert", err),
    }
}

async fn run_sub_upsert(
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
                "sub.upsert",
                "sub.upsert",
                "untrusted_external cannot upsert subscriptions",
                &ctx,
            )
            .await);
    }
    if !is_strict_human(&actor, p) {
        return Err(GuardrailError::unauthorized(
            "sub.upsert",
            "subscription upsert is strictly human-only; AI actors are forbidden",
        ));
    }

    let raw_group = crate::handlers_util::param_str(p, "group")
        .or_else(|| crate::handlers_util::param_str(p, "name"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| GuardrailError::invalid_argument("group", "missing subscription group"))?;
    if raw_group.len() > MAX_SUBSCRIPTION_GROUP_LEN || raw_group.chars().any(char::is_control) {
        return Err(GuardrailError::invalid_argument(
            "group",
            "subscription group must be 1..=128 printable bytes",
        ));
    }

    let mut sub_guard = rt.subscriptions.write().await;
    let existing = sub_guard.iter().find(|s| s.group == raw_group).cloned();

    let resolved_url = match crate::handlers_util::param_str(p, "url")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw_url) => {
            let unpacked = flx_core::unwrap_subscription_deeplink_syntax(raw_url)
                .map_err(|e| GuardrailError::invalid_argument("url", &e.to_string()))?;
            let validated = validate_sub_url(&unpacked.url, rt.allow_loopback_sub_fetch())?;
            validated.normalized_url
        }
        None => existing
            .as_ref()
            .map(|e| e.fetch_url().to_string())
            .ok_or_else(|| {
                GuardrailError::invalid_argument(
                    "url",
                    "url is required when creating a new subscription",
                )
            })?,
    };

    let auto_refresh_secs = p
        .get("auto_refresh_secs")
        .and_then(Value::as_u64)
        .or_else(|| existing.as_ref().map(|e| e.auto_refresh_secs))
        .unwrap_or(DEFAULT_AUTO_REFRESH_SECS);
    let default_via = existing
        .as_ref()
        .map(|e| e.fetch_via)
        .unwrap_or(SubFetchVia::Auto);
    let default_ua = existing
        .as_ref()
        .map(|e| e.user_agent.as_str())
        .unwrap_or("flx");
    let (fetch_via, user_agent) = parse_sub_fetch_opts_params(p, default_via, default_ua)?;

    let userinfo = existing.as_ref().and_then(|e| {
        let u = flx_core::SubscriptionUserinfo {
            upload_bytes: e.upload_bytes,
            download_bytes: e.download_bytes,
            total_bytes: e.total_bytes,
            expire_unix_secs: e.expire_unix_secs,
        };
        (u.upload_bytes.is_some()
            || u.download_bytes.is_some()
            || u.total_bytes.is_some()
            || u.expire_unix_secs.is_some())
        .then_some(u)
    });
    let node_count = existing.as_ref().map(|e| e.node_count).unwrap_or(0);
    let last_updated = existing
        .as_ref()
        .map(|e| e.last_updated_unix_secs)
        .unwrap_or_else(now_unix_secs);
    let sync_error = existing.as_ref().and_then(|e| e.sync_error.as_deref());

    let entry = SubscriptionMeta::new(
        raw_group,
        &resolved_url,
        node_count,
        userinfo,
        last_updated,
        auto_refresh_secs,
    )?
    .with_fetch_options(fetch_via, &user_agent, sync_error)?;
    let view = entry.to_view();

    let mut next = sub_guard.clone();
    upsert_subscription_meta(&mut next, entry)?;
    let path_opt = rt.subscriptions_path.lock().ok().and_then(|g| g.clone());
    if let Some(ref path) = path_opt {
        save_subscriptions_atomic(path, &next)
            .map_err(|e| GuardrailError::invalid_argument("subscriptions_path", &e.to_string()))?;
    }
    *sub_guard = next;
    drop(sub_guard);

    let detail = format!(
        "group={},host={},fetch_via={},user_agent={}",
        view.group,
        view.url_host,
        view.fetch_via.as_str(),
        view.user_agent
    );
    let sv = rt
        .audit_mutation(&actor, "sub_upsert", "sub.upsert", detail, &ctx)
        .await?;
    Ok(ok_connected(
        catalog,
        locale_pref,
        "sub.upsert",
        sv,
        json!({
            "state_version": sv,
            "subscription": view,
        }),
    ))
}
