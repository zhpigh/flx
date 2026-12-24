//! Wave 30A JSON-RPC 2.0 handlers for `feedback.crash_pending`, `feedback.crash_dismiss`,
//! and `feedback.report_friction` (strictly local bounded ring, zero network I/O).

use flx_core::cjson as json;
use flx_core::{
    Actor, CrashNoticeStore, FeedbackDiagnostics, FeedbackDraft, FeedbackEndpoints, FeedbackEnv,
    FeedbackError, FeedbackKind, FeedbackProduct, FeedbackSource, FrictionCategory,
    FrictionEventDraft, GuardrailError, build_feedback_preview,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::feedback_state::build_runtime_sanitizer;
use crate::handlers::{err_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::handlers_util::{invalid_arg_env, ok_connected, param_str, reject_untrusted_env};
use crate::runtime::DaemonRuntime;

/// P0-5 shared trust guard: parses plane context & rejects `untrusted_external` on all feedback RPCs.
pub(crate) async fn guard_trusted_feedback(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    step: &str,
    deny_detail: &str,
    p: &Value,
) -> Result<Actor, Box<ResponseEnvelope>> {
    let actor = parse_actor(p);
    let ctx =
        parse_plane_context(p).map_err(|err| Box::new(err_env(catalog, locale_pref, step, err)))?;
    if ctx.trust.is_untrusted() {
        return Err(Box::new(
            reject_untrusted_env(
                rt,
                catalog,
                locale_pref,
                &actor,
                (step, step),
                deny_detail,
                &ctx,
            )
            .await,
        ));
    }
    Ok(actor)
}

pub(crate) async fn handle_feedback_aux_rpc(
    op: u8,
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = match op {
        0 => "feedback.crash_pending",
        1 => "feedback.crash_dismiss",
        _ => "feedback.report_friction",
    };
    if let Err(env) =
        guard_trusted_feedback(rt, catalog, locale_pref, step, "untrusted_external", p).await
    {
        return *env;
    }
    let status = rt.cp_status().await;
    match op {
        0 => {
            let endpoints = match resolve_endpoints(rt, p) {
                Ok(ep) => ep,
                Err(err) => return err_env(catalog, locale_pref, step, err),
            };
            let load_res = rt
                .feedback
                .crash_store
                .lock()
                .map_err(|_| FeedbackError::InvalidConfig("crash_store lock poisoned".to_string()))
                .and_then(|s| s.load_pending());
            match load_res {
                Ok(Some(notice)) => {
                    let sanitizer = build_runtime_sanitizer(rt).await;
                    let draft = CrashNoticeStore::to_feedback_draft(
                        &notice,
                        &status.active_locale,
                        status.theme.as_str(),
                    );
                    let preview = build_feedback_preview(&draft, &sanitizer, &endpoints).ok();
                    ok_connected(
                        catalog,
                        locale_pref,
                        step,
                        status.state_version,
                        json!({
                            "has_pending": true, "outbound_sent": false, "notice": notice, "preview": preview,
                        }),
                    )
                }
                Ok(None) => ok_connected(
                    catalog,
                    locale_pref,
                    step,
                    status.state_version,
                    json!({
                        "has_pending": false, "outbound_sent": false, "notice": Value::Null, "preview": Value::Null,
                    }),
                ),
                Err(err) => err_env(catalog, locale_pref, step, map_feedback_err(err)),
            }
        }
        1 => {
            let res = rt
                .feedback
                .crash_store
                .lock()
                .map_err(|_| FeedbackError::InvalidConfig("crash_store lock poisoned".to_string()))
                .and_then(|s| s.dismiss());
            match res {
                Ok(dismissed) => ok_connected(
                    catalog,
                    locale_pref,
                    step,
                    status.state_version,
                    json!({
                        "dismissed": dismissed, "has_pending": false, "outbound_sent": false,
                    }),
                ),
                Err(err) => err_env(catalog, locale_pref, step, map_feedback_err(err)),
            }
        }
        _ => {
            let list_only = p.get("list_only").and_then(Value::as_bool).unwrap_or(false);
            if list_only {
                let Ok(ring) = rt.feedback.friction_ring.lock() else {
                    return err_env(
                        catalog,
                        locale_pref,
                        step,
                        GuardrailError::invalid_argument("friction_ring", "lock poisoned"),
                    );
                };
                return ok_connected(
                    catalog,
                    locale_pref,
                    step,
                    status.state_version,
                    json!({
                        "recorded": false,
                        "outbound_sent": false,
                        "ring_len": ring.len(),
                        "ring_capacity": ring.capacity(),
                        "events": ring.list_events(),
                        "clusters": ring.cluster_summary(),
                    }),
                );
            }
            let summary = param_str(p, "summary").unwrap_or("").trim();
            if summary.is_empty() {
                return invalid_arg_env(
                    catalog,
                    locale_pref,
                    step,
                    "summary",
                    "friction summary must not be empty",
                );
            }
            let category = match param_str(p, "category") {
                None => FrictionCategory::Other,
                Some(raw) => match FrictionCategory::parse(raw) {
                    Some(c) => c,
                    None => return invalid_arg_env(catalog, locale_pref, step, "category", raw),
                },
            };
            let source = param_str(p, "source")
                .and_then(FeedbackSource::parse)
                .unwrap_or_else(|| {
                    if param_str(p, "actor_kind").is_some_and(|a| a.eq_ignore_ascii_case("ai")) {
                        FeedbackSource::AiAgent
                    } else {
                        FeedbackSource::InApp
                    }
                });
            let draft = FrictionEventDraft {
                source,
                tool_or_cmd: param_str(p, "tool_or_cmd")
                    .or_else(|| param_str(p, "tool"))
                    .unwrap_or("flxctl")
                    .to_string(),
                category,
                error_code: param_str(p, "error_code").map(String::from),
                latency_ms: p.get("latency_ms").and_then(Value::as_u64),
                retry_count: p
                    .get("retry_count")
                    .and_then(Value::as_u64)
                    .and_then(|v| u32::try_from(v).ok())
                    .unwrap_or(0),
                summary: summary.to_string(),
                param_skeleton: parse_str_array(p, "param_skeleton"),
            };
            let sanitizer = build_runtime_sanitizer(rt).await;
            let Ok(mut ring) = rt.feedback.friction_ring.lock() else {
                return err_env(
                    catalog,
                    locale_pref,
                    step,
                    GuardrailError::invalid_argument("friction_ring", "lock poisoned"),
                );
            };
            match ring.record(&draft, &sanitizer) {
                Ok(event) => ok_connected(
                    catalog,
                    locale_pref,
                    step,
                    status.state_version,
                    json!({
                        "recorded": true,
                        "outbound_sent": false,
                        "event": event,
                        "ring_len": ring.len(),
                        "ring_capacity": ring.capacity(),
                        "clusters": ring.cluster_summary(),
                    }),
                ),
                Err(err) => err_env(catalog, locale_pref, step, map_feedback_err(err)),
            }
        }
    }
}

pub(crate) async fn build_draft_from_params(
    rt: &DaemonRuntime,
    p: &Value,
    active_locale: &str,
    theme: &str,
) -> Result<FeedbackDraft, GuardrailError> {
    let summary = param_str(p, "summary").unwrap_or("").trim();
    if summary.is_empty() {
        return Err(GuardrailError::invalid_argument(
            "summary",
            "feedback summary must not be empty",
        ));
    }
    let kind = match param_str(p, "kind") {
        None => FeedbackKind::Bug,
        Some(raw) => {
            FeedbackKind::parse(raw).ok_or_else(|| GuardrailError::invalid_argument("kind", raw))?
        }
    };
    let source = match param_str(p, "source") {
        None => {
            if param_str(p, "actor_kind").is_some_and(|a| a.eq_ignore_ascii_case("ai")) {
                FeedbackSource::AiAgent
            } else {
                FeedbackSource::InApp
            }
        }
        Some(raw) => FeedbackSource::parse(raw)
            .ok_or_else(|| GuardrailError::invalid_argument("source", raw))?,
    };
    let include_env = p
        .get("include_env")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let mut recent_events = parse_str_array(p, "recent_events");
    if recent_events.is_empty() && include_env {
        recent_events = rt
            .cp
            .audit_log()
            .await
            .into_iter()
            .rev()
            .take(5)
            .map(|a| format!("audit:{}:v{}", a.stage, a.state_version))
            .collect();
    }
    Ok(FeedbackDraft {
        source,
        product: FeedbackProduct::Flx,
        kind,
        summary: summary.to_string(),
        repro_steps: parse_str_array(p, "repro_steps"),
        env: Some(FeedbackEnv {
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            commit: "local".to_string(),
            os: format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH),
            locale: active_locale.to_string(),
            theme: theme.to_string(),
        }),
        diagnostics: FeedbackDiagnostics {
            error_code: param_str(p, "error_code").map(String::from),
            latency_ms: p.get("latency_ms").and_then(Value::as_u64),
            recent_events,
            stack_summary: param_str(p, "stack_summary").map(String::from),
        },
        include_env,
        contact_optional: param_str(p, "contact_optional").map(String::from),
    })
}

/// P0-1: Resolve trusted daemon feedback endpoints; strictly reject caller `relay_url` overrides.
pub(crate) fn resolve_endpoints(
    rt: &DaemonRuntime,
    p: &Value,
) -> Result<FeedbackEndpoints, GuardrailError> {
    if let Some(raw) = p.get("relay_url")
        && !raw.is_null()
    {
        let non_empty = raw.as_str().map(|s| !s.trim().is_empty()).unwrap_or(true);
        if non_empty {
            return Err(GuardrailError::invalid_argument(
                "relay_url",
                "caller relay_url override is forbidden; only trusted official relay endpoints are allowed",
            ));
        }
    }
    let mut ep = rt.feedback.current_endpoints();
    if let Some(repo) = param_str(p, "github_repo").filter(|s| !s.trim().is_empty()) {
        ep.github_repo = repo.trim().to_string();
    }
    if let Some(email) = param_str(p, "feedback_email").filter(|s| !s.trim().is_empty()) {
        ep.feedback_email = email.trim().to_string();
    }
    Ok(ep)
}

pub(crate) fn parse_str_array(p: &Value, key: &str) -> Vec<String> {
    p.get(key)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn map_feedback_err(err: FeedbackError) -> GuardrailError {
    match err {
        FeedbackError::ConsentRequired => GuardrailError::unauthorized(
            "feedback.submit",
            "explicit user_consented=true is required before submitting feedback",
        ),
        FeedbackError::EmptySummary => {
            GuardrailError::invalid_argument("summary", "feedback summary must not be empty")
        }
        FeedbackError::PayloadTooLarge { actual, max } => GuardrailError::invalid_argument(
            "payload",
            &format!("sanitized payload {actual} bytes exceeds {max} bytes limit"),
        ),
        FeedbackError::RedactionVerificationFailed(msg) => {
            GuardrailError::invalid_argument("redaction", &msg)
        }
        other => GuardrailError::invalid_argument("feedback", &other.to_string()),
    }
}
