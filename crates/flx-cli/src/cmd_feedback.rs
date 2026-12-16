//! Wave 30A `flxctl feedback preview|bundle|friction|crash` offline and daemon execution.

use std::collections::BTreeMap;
use std::path::PathBuf;

use flx_core::{
    FEEDBACK_SCHEMA_VERSION, FeedbackDiagnostics, FeedbackDraft, FeedbackEndpoints, FeedbackEnv,
    FeedbackKind, FeedbackProduct, FeedbackSanitizer, FeedbackSource, build_feedback_preview,
    validate_submit_gate, write_local_bundle,
};
use flx_daemon::DaemonClient;
use flx_i18n::{EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, params};
use serde_json::{Value, json};

use crate::args::FeedbackCommands;

pub(crate) fn try_handle_offline_feedback(
    action: &FeedbackCommands,
    locale_override: Option<&str>,
) -> Option<ResponseEnvelope> {
    let catalog = LocaleCatalog::new();
    let loc = locale_override.unwrap_or("system");
    match action {
        FeedbackCommands::Preview {
            summary,
            kind,
            repro_steps,
            error_code,
            contact,
            offline: true,
        } => {
            let Some(k) = FeedbackKind::parse(kind) else {
                return Some(offline_err(
                    &catalog,
                    loc,
                    "feedback.preview",
                    ResponseCode::InvalidArgument,
                    "kind",
                ));
            };
            let draft = FeedbackDraft {
                source: FeedbackSource::InApp,
                product: FeedbackProduct::Flx,
                kind: k,
                summary: summary.clone(),
                repro_steps: repro_steps.clone(),
                env: Some(FeedbackEnv::default()),
                diagnostics: FeedbackDiagnostics {
                    error_code: error_code.clone(),
                    ..FeedbackDiagnostics::default()
                },
                include_env: true,
                contact_optional: contact.clone(),
            };
            let sanitizer = FeedbackSanitizer::default();
            match build_feedback_preview(&draft, &sanitizer, &FeedbackEndpoints::default()) {
                Ok(preview) => Some(offline_ok(
                    &catalog,
                    loc,
                    "feedback.preview.offline",
                    json!({
                        "offline": true,
                        "schema": FEEDBACK_SCHEMA_VERSION,
                        "outbound_sent": false,
                        "preview": preview,
                    }),
                )),
                Err(err) => Some(offline_err(
                    &catalog,
                    loc,
                    "feedback.preview.offline",
                    ResponseCode::InvalidArgument,
                    &err.to_string(),
                )),
            }
        }
        FeedbackCommands::Bundle {
            summary,
            kind,
            channel,
            out_dir,
            consent,
            offline: true,
            ..
        } => {
            if !consent {
                return Some(offline_err(
                    &catalog,
                    loc,
                    "feedback.bundle.offline",
                    ResponseCode::Unauthorized,
                    "explicit --consent is required",
                ));
            }
            let Some(k) = FeedbackKind::parse(kind) else {
                return Some(offline_err(
                    &catalog,
                    loc,
                    "feedback.bundle.offline",
                    ResponseCode::InvalidArgument,
                    "kind",
                ));
            };
            let draft = FeedbackDraft {
                source: FeedbackSource::InApp,
                product: FeedbackProduct::Flx,
                kind: k,
                summary: summary.clone(),
                env: Some(FeedbackEnv::default()),
                include_env: true,
                ..FeedbackDraft::default()
            };
            let sanitizer = FeedbackSanitizer::default();
            let preview =
                match build_feedback_preview(&draft, &sanitizer, &FeedbackEndpoints::default()) {
                    Ok(p) => p,
                    Err(err) => {
                        return Some(offline_err(
                            &catalog,
                            loc,
                            "feedback.bundle.offline",
                            ResponseCode::InvalidArgument,
                            &err.to_string(),
                        ));
                    }
                };
            if let Err(err) = validate_submit_gate(&preview, *consent, false) {
                return Some(offline_err(
                    &catalog,
                    loc,
                    "feedback.bundle.offline",
                    ResponseCode::Unauthorized,
                    &err.to_string(),
                ));
            }
            let dir = out_dir
                .as_ref()
                .map(PathBuf::from)
                .unwrap_or_else(|| std::env::temp_dir().join("flx-feedback-bundles"));
            let files = if channel == "local-bundle" {
                match write_local_bundle(&dir, &preview, *consent) {
                    Ok(f) => Some(f),
                    Err(err) => {
                        return Some(offline_err(
                            &catalog,
                            loc,
                            "feedback.bundle.offline",
                            ResponseCode::InternalError,
                            &err.to_string(),
                        ));
                    }
                }
            } else {
                None
            };
            Some(offline_ok(
                &catalog,
                loc,
                "feedback.bundle.offline",
                json!({
                    "offline": true,
                    "schema": FEEDBACK_SCHEMA_VERSION,
                    "feedback_id": preview.payload.id,
                    "channel": channel,
                    "user_consented": true,
                    "redaction_verified": preview.payload.redaction_verified,
                    "outbound_sent": false,
                    "bundle_files": files,
                    "github": preview.channels.github,
                    "mailto": preview.channels.mailto,
                }),
            ))
        }
        _ => None,
    }
}

pub(crate) async fn execute_feedback_cmd(
    client: &DaemonClient,
    action: FeedbackCommands,
) -> ResponseEnvelope {
    match action {
        FeedbackCommands::Preview {
            summary,
            kind,
            repro_steps,
            error_code,
            contact,
            ..
        } => {
            client
                .call(
                    "feedback.preview",
                    json!({
                        "summary": summary,
                        "kind": kind,
                        "repro_steps": repro_steps,
                        "error_code": error_code,
                        "contact_optional": contact,
                        "actor_kind": "human",
                        "actor_id": "cli"
                    }),
                )
                .await
        }
        FeedbackCommands::Bundle {
            summary,
            kind,
            channel,
            out_dir,
            relay_url,
            consent,
            ..
        } => {
            client
                .call(
                    "feedback.submit",
                    json!({
                        "summary": summary,
                        "kind": kind,
                        "channel": channel,
                        "bundle_dir": out_dir,
                        "relay_url": relay_url,
                        "user_consented": consent,
                        "actor_kind": "human",
                        "actor_id": "cli"
                    }),
                )
                .await
        }
        FeedbackCommands::Friction {
            tool,
            summary,
            category,
            error_code,
            latency_ms,
            retries,
            list,
        } => {
            client
                .call(
                    "feedback.report_friction",
                    json!({
                        "tool_or_cmd": tool,
                        "summary": summary,
                        "category": category,
                        "error_code": error_code,
                        "latency_ms": latency_ms,
                        "retry_count": retries,
                        "list_only": list,
                        "actor_kind": "human",
                        "actor_id": "cli"
                    }),
                )
                .await
        }
        FeedbackCommands::Crash { dismiss } => {
            let method = if dismiss {
                "feedback.crash_dismiss"
            } else {
                "feedback.crash_pending"
            };
            client.call(method, json!({})).await
        }
    }
}

fn offline_ok(catalog: &LocaleCatalog, loc: &str, step_id: &str, facts: Value) -> ResponseEnvelope {
    ResponseEnvelope::build(
        catalog,
        loc,
        EnvelopeInput {
            ok: true,
            code: ResponseCode::Ok,
            step_id: Some(step_id.to_string()),
            retryable: false,
            facts,
            message_key: MessageKey::StatusOffline,
            params: params(&[("mode", "rule")]),
            next_action_key: None,
            next_action_params: BTreeMap::new(),
            diagnostic: None,
        },
    )
}

fn offline_err(
    catalog: &LocaleCatalog,
    loc: &str,
    step_id: &str,
    code: ResponseCode,
    detail: &str,
) -> ResponseEnvelope {
    ResponseEnvelope::build(
        catalog,
        loc,
        EnvelopeInput {
            ok: false,
            code,
            step_id: Some(step_id.to_string()),
            retryable: false,
            facts: json!({ "offline": true }),
            message_key: MessageKey::ErrInvalidArgument,
            params: params(&[("field", "feedback")]),
            next_action_key: None,
            next_action_params: BTreeMap::new(),
            diagnostic: Some(detail.to_string()),
        },
    )
}
