//! Wave 30A `flxctl feedback preview|bundle|friction|crash` offline and daemon execution.

use std::path::PathBuf;

use flx_core::cjson as json;
use flx_core::feedback::resolve_private_feedback_dir;
use flx_core::{
    FEEDBACK_SCHEMA_VERSION, FeedbackDiagnostics, FeedbackDraft, FeedbackEndpoints, FeedbackEnv,
    FeedbackKind, FeedbackProduct, FeedbackSanitizer, FeedbackSource, build_feedback_preview,
    validate_submit_gate, write_local_bundle,
};
use flx_daemon::DaemonClient;
use flx_i18n::{LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope};
use serde_json::Value;

use crate::args::FeedbackCommands;
use crate::offline::cli_build_env;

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
            relay_url,
            consent,
            offline: true,
        } => {
            if relay_url.as_deref().is_some_and(|u| !u.trim().is_empty()) {
                return Some(offline_err(
                    &catalog,
                    loc,
                    "feedback.bundle.offline",
                    ResponseCode::InvalidArgument,
                    "caller relay_url override is forbidden",
                ));
            }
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
            let dir = match out_dir {
                Some(explicit) => PathBuf::from(explicit),
                None => match resolve_private_feedback_dir("bundles") {
                    Ok(private_dir) => private_dir,
                    Err(err) => {
                        return Some(offline_err(
                            &catalog,
                            loc,
                            "feedback.bundle.offline",
                            ResponseCode::InvalidArgument,
                            &err.to_string(),
                        ));
                    }
                },
            };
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
    }
}

/// P0-2/P0-1 MCP defense-in-depth guard: blocks AI/MCP `relay_url` overrides, `bundle_dir`,
/// and side-effecting `anonymous-relay` / `local-bundle` channels before daemon dispatch.
pub(crate) fn guard_mcp_feedback_submit(
    args: &Value,
    locale_pref: &str,
) -> Option<ResponseEnvelope> {
    if args
        .get("trust")
        .is_some_and(|v| v.as_str() != Some("trusted_user"))
    {
        return None;
    }
    let has_param = |k: &str| match args.get(k) {
        None | Some(Value::Null) => false,
        Some(Value::String(s)) => !s.trim().is_empty(),
        Some(_) => true,
    };
    let catalog = LocaleCatalog::new();
    if has_param("relay_url") {
        return Some(offline_err(
            &catalog,
            locale_pref,
            "feedback.submit",
            ResponseCode::InvalidArgument,
            "caller relay_url override is forbidden",
        ));
    }
    let ch = args
        .get("channel")
        .and_then(Value::as_str)
        .unwrap_or("dry-run")
        .trim()
        .to_ascii_lowercase();
    if has_param("bundle_dir")
        || matches!(
            ch.as_str(),
            "anonymous-relay" | "anonymous_relay" | "local-bundle" | "local_bundle"
        )
    {
        return Some(cli_build_env(
            &catalog,
            locale_pref,
            ResponseCode::Unauthorized,
            ("feedback.submit", MessageKey::ErrUnauthorized),
            json!({ "outbound_sent": false }),
            &[("action", "feedback.submit")],
            Some("AI/MCP actor cannot export local bundles or transmit to relay".to_string()),
        ));
    }
    None
}

fn offline_ok(catalog: &LocaleCatalog, loc: &str, step_id: &str, facts: Value) -> ResponseEnvelope {
    cli_build_env(
        catalog,
        loc,
        ResponseCode::Ok,
        (step_id, MessageKey::StatusOffline),
        facts,
        &[("mode", "rule")],
        None,
    )
}

fn offline_err(
    catalog: &LocaleCatalog,
    loc: &str,
    step_id: &str,
    code: ResponseCode,
    detail: &str,
) -> ResponseEnvelope {
    cli_build_env(
        catalog,
        loc,
        code,
        (step_id, MessageKey::ErrInvalidArgument),
        json!({ "offline": true }),
        &[("field", "feedback")],
        Some(detail.to_string()),
    )
}
