//! Wave 66A unified `sovereign-*` read-only Daemon RPC handlers:
//! - `permissions.spec` / `permissions.deeplink` / `permissions.evaluate` (`sovereign-permissions-core`)
//! - `brain.presets` / `brain.scan` / `brain.shared.status` (`sovereign-brain-core`)
//! - `feedback.rsi_queue` (`sovereign-feedback-core` `sovereign.rsi.v1`)
//! - `i18n.lookup` (`sovereign-i18n-core` shared public catalog + `flx.*` overlay)

use std::future::Future;
use std::pin::Pin;
use std::str::FromStr;
use std::time::Duration;

use flx_core::brain::{
    LocalScanner, ScanOptions, cloud_presets, open_shared_brain_store, open_shared_brain_store_in,
    summarize_shared_brain_store,
};
use flx_core::cjson as json;
use flx_core::feedback::RSI_FEEDBACK_SCHEMA;
use flx_core::permissions::{
    PERMISSIONS_PROTOCOL, PermissionKind, PermissionState, PrePromptPolicy, PrePromptRequest,
    flx_permission_specs, is_allowlisted_deep_link, resolve_permission_deeplink,
    silent_preflight_specs,
};
use flx_core::{GuardrailError, JsonObj, jval};
use flx_i18n::{CoreLocale, LocaleCatalog, ResponseEnvelope, SovereignLanguage};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::ok_connected;
use crate::handlers_wave31_circle_group::dto::check_trusted_read;
use crate::runtime::DaemonRuntime;

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

const META_KEYS: &[&str] = &[
    "actor_kind",
    "actor_id",
    "client_plane",
    "qos_class",
    "trust",
    "locale",
];

fn parse_obj<'a>(
    p: &'a Value,
    allow_null: bool,
    allowed: &[&str],
) -> Result<JsonObj<'a>, GuardrailError> {
    let obj = JsonObj::from_value(p, allow_null)?;
    obj.deny_unknown(allowed, META_KEYS)?;
    Ok(obj)
}

fn param_loc(o: &JsonObj<'_>, fallback: &str) -> Result<String, GuardrailError> {
    Ok(o.opt_str("locale")?.unwrap_or_else(|| fallback.to_string()))
}

/// Dispatch Wave 66A read-only unified `sovereign-*` RPC endpoints via a single compact async
/// state machine.
pub(crate) fn try_route_wave66_sovereign_rpc<'a>(
    rt: &'a DaemonRuntime,
    cat: &'a LocaleCatalog,
    loc: &'a str,
    method: &str,
    p: &'a Value,
) -> Option<BoxRpcFuture<'a>> {
    let (step, op) = match method {
        "permissions.spec" => ("permissions.spec", 0u8),
        "permissions.deeplink" => ("permissions.deeplink", 1u8),
        "permissions.evaluate" => ("permissions.evaluate", 2u8),
        "brain.presets" => ("brain.presets", 3u8),
        "brain.scan" => ("brain.scan", 4u8),
        "brain.shared.status" => ("brain.shared.status", 5u8),
        "feedback.rsi_queue" => ("feedback.rsi_queue", 6u8),
        "i18n.lookup" => ("i18n.lookup", 7u8),
        _ => return None,
    };
    Some(Box::pin(handle_sovereign_read(rt, cat, loc, step, op, p)))
}

async fn handle_sovereign_read(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    step: &'static str,
    op: u8,
    p: &Value,
) -> ResponseEnvelope {
    if let Some(env) = check_trusted_read(rt, cat, loc, step, p).await {
        return env;
    }
    let sv = rt.cp.status().await.state_version;
    let res = match op {
        0 => eval_permissions_spec(loc, sv, p),
        1 => eval_permissions_deeplink(sv, p),
        2 => eval_permissions_evaluate(loc, sv, p),
        3 => eval_brain_presets(sv, p),
        4 => eval_brain_scan(sv, p).await,
        5 => eval_brain_shared_status(rt, sv, p),
        6 => eval_feedback_rsi_queue(rt, sv, p),
        _ => eval_i18n_lookup(cat, loc, sv, p),
    };
    match res {
        Ok(facts) => ok_connected(cat, loc, step, sv, facts),
        Err(err) => err_env(cat, loc, step, err),
    }
}

fn eval_permissions_spec(loc: &str, sv: u64, p: &Value) -> Result<Value, GuardrailError> {
    let o = parse_obj(p, true, &["kind"])?;
    let eff_loc = param_loc(&o, loc)?;
    let kind_filter = match o.opt_str("kind")? {
        Some(raw) => Some(
            PermissionKind::from_str(&raw)
                .map_err(|e| GuardrailError::invalid_argument("kind", &e.to_string()))?,
        ),
        None => None,
    };
    let specs = flx_permission_specs(&eff_loc, kind_filter);
    Ok(json!({
        "state_version": sv,
        "protocol": PERMISSIONS_PROTOCOL,
        "count": specs.len(),
        "permissions": jval(&specs),
        "silent_preflight_specs": jval(&silent_preflight_specs()),
    }))
}

fn eval_permissions_deeplink(sv: u64, p: &Value) -> Result<Value, GuardrailError> {
    let o = parse_obj(p, false, &["kind", "url"])?;
    let (kind, url) = (o.opt_str("kind")?, o.opt_str("url")?);
    let (resolved_kind, deep_link) =
        resolve_permission_deeplink(kind.as_deref(), url.as_deref())
            .map_err(|e| GuardrailError::invalid_argument("deeplink", &e.to_string()))?;
    Ok(json!({
        "state_version": sv,
        "protocol": PERMISSIONS_PROTOCOL,
        "kind": resolved_kind.map(PermissionKind::id),
        "deep_link": deep_link,
        "allowlisted": is_allowlisted_deep_link(&deep_link),
    }))
}

fn eval_permissions_evaluate(loc: &str, sv: u64, p: &Value) -> Result<Value, GuardrailError> {
    let o = parse_obj(
        p,
        false,
        &["kind", "is_cold_launch", "user_initiated", "current_state"],
    )?;
    let kind = PermissionKind::from_str(&o.req_str("kind")?)
        .map_err(|e| GuardrailError::invalid_argument("kind", &e.to_string()))?;
    let is_cold_launch = o.opt_bool("is_cold_launch")?.unwrap_or(true);
    let user_initiated = o.opt_bool("user_initiated")?.unwrap_or(false);
    let state_raw = o
        .opt_str("current_state")?
        .unwrap_or_else(|| "not_determined".to_string());
    let current_state = match state_raw.trim().to_ascii_lowercase().as_str() {
        "granted" => PermissionState::Granted,
        "denied" => PermissionState::Denied,
        "degraded" => PermissionState::Degraded,
        "not_determined" | "not-determined" => PermissionState::NotDetermined,
        other => return Err(GuardrailError::invalid_argument("current_state", other)),
    };
    let req = PrePromptRequest {
        kind,
        is_cold_launch,
        user_initiated,
        current_state,
        locale: param_loc(&o, loc)?,
    };
    let decision = PrePromptPolicy::new().evaluate(&req);
    Ok(json!({
        "state_version": sv,
        "protocol": PERMISSIONS_PROTOCOL,
        "decision": jval(&decision),
    }))
}

fn eval_brain_presets(sv: u64, p: &Value) -> Result<Value, GuardrailError> {
    parse_obj(p, true, &[])?;
    let presets = cloud_presets();
    Ok(json!({
        "state_version": sv,
        "schema": flx_core::BRAIN_SCHEMA_V1,
        "count": presets.len(),
        "presets": jval(&presets),
    }))
}

async fn eval_brain_scan(sv: u64, p: &Value) -> Result<Value, GuardrailError> {
    let timeout_ms = parse_obj(p, true, &["probe_timeout_ms"])?
        .opt_u64("probe_timeout_ms")?
        .unwrap_or(150)
        .clamp(25, 2000);
    let opts = ScanOptions {
        probe_timeout: Duration::from_millis(timeout_ms),
        ..ScanOptions::default()
    };
    let report = tokio::task::spawn_blocking(move || LocalScanner::scan_with_options(&opts))
        .await
        .map_err(|e| GuardrailError::conflict(&format!("brain.scan task failed: {e}")))?;
    Ok(json!({
        "state_version": sv,
        "schema": flx_core::BRAIN_SCHEMA_V1,
        "report": jval(&report),
    }))
}

fn eval_brain_shared_status(
    rt: &DaemonRuntime,
    sv: u64,
    p: &Value,
) -> Result<Value, GuardrailError> {
    parse_obj(p, true, &[])?;
    let store = match rt.iceberg.sovereign_root() {
        Some(root) => Ok(open_shared_brain_store_in(root)),
        None => open_shared_brain_store(),
    };
    let summary = store
        .and_then(|s| summarize_shared_brain_store(&s))
        .map_err(|e| GuardrailError::invalid_argument("brain_store", &e.to_string()))?;
    Ok(json!({
        "state_version": sv,
        "shared_brain": jval(&summary),
    }))
}

fn eval_feedback_rsi_queue(
    rt: &DaemonRuntime,
    sv: u64,
    p: &Value,
) -> Result<Value, GuardrailError> {
    parse_obj(p, true, &[])?;
    let entries = rt.feedback.list_rsi_entries();
    Ok(json!({
        "state_version": sv,
        "schema": RSI_FEEDBACK_SCHEMA,
        "count": entries.len(),
        "entries": jval(&entries),
    }))
}

fn eval_i18n_lookup(
    cat: &LocaleCatalog,
    loc: &str,
    sv: u64,
    p: &Value,
) -> Result<Value, GuardrailError> {
    let o = parse_obj(p, false, &["key"])?;
    let key = o.req_str("key")?;
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return Err(GuardrailError::invalid_argument("key", "empty"));
    }
    let eff_loc = param_loc(&o, loc)?;
    let effective = CoreLocale::from_tag(&eff_loc);
    let value = cat.translate_shared(&eff_loc, trimmed, &[]);
    let options: Vec<Value> = SovereignLanguage::selector_options(effective)
        .into_iter()
        .map(|o| json!({ "code": o.code, "label": o.label }))
        .collect();
    Ok(json!({
        "state_version": sv,
        "key": trimmed,
        "locale": effective.as_code(),
        "value": value,
        "language_options": options,
    }))
}
