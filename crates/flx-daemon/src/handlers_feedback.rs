//! Wave 30A JSON-RPC 2.0 router & handlers for `feedback.preview` and `feedback.submit`.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;

use flx_core::{
    CrashNoticeStore, FEEDBACK_SCHEMA_VERSION, GuardrailError, build_feedback_preview,
    validate_submit_gate, write_local_bundle,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::{Value, json};

use crate::feedback_relay::post_anonymous_relay;
use crate::feedback_state::build_runtime_sanitizer;
use crate::handlers::{err_env, parse_actor};
use crate::handlers_feedback_aux::{
    build_draft_from_params, handle_feedback_crash_dismiss, handle_feedback_crash_pending,
    handle_feedback_report_friction, map_feedback_err, resolve_endpoints,
};
use crate::handlers_ops::parse_plane_context;
use crate::handlers_util::{invalid_arg_env, ok_connected, param_str, reject_untrusted_env};
use crate::runtime::DaemonRuntime;

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

/// Dispatch Wave 30A feedback RPC methods; returns `None` for unrelated methods.
pub(crate) fn try_route_feedback_rpc<'a>(
    rt: &'a DaemonRuntime,
    catalog: &'a LocaleCatalog,
    locale_pref: &'a str,
    method: &str,
    p: &'a Value,
) -> Option<BoxRpcFuture<'a>> {
    match method {
        "feedback.preview" => Some(Box::pin(handle_feedback_preview(
            rt,
            catalog,
            locale_pref,
            p,
        ))),
        "feedback.submit" => Some(Box::pin(handle_feedback_submit(
            rt,
            catalog,
            locale_pref,
            p,
        ))),
        "feedback.crash_pending" => Some(Box::pin(handle_feedback_crash_pending(
            rt,
            catalog,
            locale_pref,
            p,
        ))),
        "feedback.crash_dismiss" => Some(Box::pin(handle_feedback_crash_dismiss(
            rt,
            catalog,
            locale_pref,
            p,
        ))),
        "feedback.report_friction" => Some(Box::pin(handle_feedback_report_friction(
            rt,
            catalog,
            locale_pref,
            p,
        ))),
        _ => None,
    }
}

async fn handle_feedback_preview(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    if let Err(err) = parse_plane_context(p) {
        return err_env(catalog, locale_pref, "feedback.preview", err);
    }
    let status = rt.cp.status().await;
    let draft =
        match build_draft_from_params(rt, p, &status.active_locale, status.theme.as_str()).await {
            Ok(d) => d,
            Err(err) => return err_env(catalog, locale_pref, "feedback.preview", err),
        };
    let sanitizer = build_runtime_sanitizer(rt).await;
    let endpoints = resolve_endpoints(rt, p);
    match build_feedback_preview(&draft, &sanitizer, &endpoints) {
        Ok(preview) => ok_connected(
            catalog,
            locale_pref,
            "feedback.preview",
            status.state_version,
            json!({
                "schema": FEEDBACK_SCHEMA_VERSION,
                "outbound_sent": false,
                "preview": preview,
            }),
        ),
        Err(err) => err_env(
            catalog,
            locale_pref,
            "feedback.preview",
            map_feedback_err(err),
        ),
    }
}

async fn handle_feedback_submit(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "feedback.submit", err),
    };
    if ctx.trust.is_untrusted() {
        return reject_untrusted_env(
            rt,
            catalog,
            locale_pref,
            &actor,
            ("feedback.submit", "feedback.submit"),
            "untrusted_external cannot submit feedback",
            &ctx,
        )
        .await;
    }

    let user_consented = p.get("user_consented").and_then(Value::as_bool) == Some(true);
    if !user_consented {
        return err_env(
            catalog,
            locale_pref,
            "feedback.submit",
            GuardrailError::unauthorized(
                "feedback.submit",
                "explicit user_consented=true is required before submitting feedback",
            ),
        );
    }

    let channel = param_str(p, "channel").unwrap_or("dry-run");
    let normalized = match channel.trim().to_ascii_lowercase().as_str() {
        "dry-run" | "dry_run" => "dry-run",
        "local-bundle" | "local_bundle" => "local-bundle",
        "mailto" => "mailto",
        "github-url" | "github_url" => "github-url",
        "anonymous-relay" | "anonymous_relay" => "anonymous-relay",
        other => {
            return invalid_arg_env(
                catalog,
                locale_pref,
                "feedback.submit",
                "channel",
                &format!("unsupported feedback channel '{other}'"),
            );
        }
    };

    let status = rt.cp.status().await;
    let from_pending_crash = p
        .get("from_pending_crash")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let draft = if from_pending_crash {
        let pending = rt
            .feedback
            .crash_store
            .lock()
            .ok()
            .and_then(|s| s.load_pending().ok().flatten());
        let Some(notice) = pending else {
            return err_env(
                catalog,
                locale_pref,
                "feedback.submit",
                GuardrailError::not_found("pending_crash_notice"),
            );
        };
        CrashNoticeStore::to_feedback_draft(&notice, &status.active_locale, status.theme.as_str())
    } else {
        match build_draft_from_params(rt, p, &status.active_locale, status.theme.as_str()).await {
            Ok(d) => d,
            Err(err) => return err_env(catalog, locale_pref, "feedback.submit", err),
        }
    };

    let sanitizer = build_runtime_sanitizer(rt).await;
    let endpoints = resolve_endpoints(rt, p);
    let preview = match build_feedback_preview(&draft, &sanitizer, &endpoints) {
        Ok(pv) => pv,
        Err(err) => {
            return err_env(
                catalog,
                locale_pref,
                "feedback.submit",
                map_feedback_err(err),
            );
        }
    };

    let is_relay = normalized == "anonymous-relay";
    if let Err(err) = validate_submit_gate(&preview, user_consented, is_relay) {
        return err_env(
            catalog,
            locale_pref,
            "feedback.submit",
            map_feedback_err(err),
        );
    }

    let mut facts = json!({
        "schema": FEEDBACK_SCHEMA_VERSION,
        "feedback_id": preview.payload.id,
        "channel": normalized,
        "user_consented": true,
        "redaction_verified": preview.payload.redaction_verified,
        "outbound_sent": false,
    });

    match normalized {
        "dry-run" => {
            facts["preview"] = json!(preview);
        }
        "local-bundle" => {
            let dir = param_str(p, "bundle_dir")
                .filter(|s| !s.trim().is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| rt.feedback.current_bundle_dir());
            match write_local_bundle(&dir, &preview, user_consented) {
                Ok(files) => {
                    facts["bundle_files"] = json!(files);
                    facts["github"] = json!(preview.channels.github);
                    facts["mailto"] = json!(preview.channels.mailto);
                }
                Err(err) => {
                    return err_env(
                        catalog,
                        locale_pref,
                        "feedback.submit",
                        map_feedback_err(err),
                    );
                }
            }
        }
        "mailto" => {
            facts["mailto"] = json!(preview.channels.mailto);
            facts["payload"] = json!(preview.payload);
        }
        "github-url" => {
            facts["github"] = json!(preview.channels.github);
            facts["payload"] = json!(preview.payload);
        }
        "anonymous-relay" => {
            let allow_loopback = rt.feedback.allow_loopback_relay();
            match post_anonymous_relay(
                &preview.channels.anonymous_relay.endpoint,
                &preview.channels.anonymous_relay.compact_json,
                allow_loopback,
            )
            .await
            {
                Ok(outcome) => {
                    facts["outbound_sent"] = json!(true);
                    facts["relay_outcome"] = json!(outcome);
                    facts["payload_bytes"] = json!(preview.channels.anonymous_relay.payload_bytes);
                }
                Err(err) => return err_env(catalog, locale_pref, "feedback.submit", err),
            }
        }
        _ => unreachable!(),
    }

    let clear_crash = p
        .get("clear_pending_crash")
        .and_then(Value::as_bool)
        .unwrap_or(from_pending_crash);
    if clear_crash && normalized != "dry-run" {
        let cleared = rt
            .feedback
            .crash_store
            .lock()
            .ok()
            .and_then(|s| s.dismiss().ok())
            .unwrap_or(false);
        facts["pending_crash_cleared"] = json!(cleared);
    }

    ok_connected(
        catalog,
        locale_pref,
        "feedback.submit",
        status.state_version,
        facts,
    )
}
