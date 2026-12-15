//! Wave 15A Human-only `transfer.web_share` JSON-RPC 2.0 handler.
//!
//! Enforces:
//! - Strict Human-only guard & L-010 `UntrustedExternal` rejection.
//! - RSI #10: forbids bare host `local_path`, guarantees `dry_run: true` never burns or
//!   rotates active one-time PINs, and keeps plaintext PIN out of audit logs (L-014).

use std::fs;
use std::path::Path;

use flx_core::GuardrailError;
use flx_i18n::{LocaleCatalog, MessageKey, ResponseEnvelope, params};
use flx_mesh::{open_regular_file_nofollow, resolve_confined_path, validate_safe_rel_path};
use serde_json::{Value, json};

use crate::handlers::{err_env, ok_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::handlers_sub::is_strict_human;
use crate::runtime::DaemonRuntime;
use crate::transfer_runtime::reject_bare_host_path;
use crate::web_share::{
    DEFAULT_WEB_SHARE_IDLE_SECS, MAX_WEB_SHARE_IDLE_SECS, WebShareHandle, WebShareMode,
};
use crate::web_share_ui::WEB_SHARE_HTML;

pub(crate) async fn handle_transfer_web_share(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "transfer.web_share", err),
    };
    if ctx.trust.is_untrusted() {
        let err = rt
            .cp
            .reject_untrusted_action(
                &actor,
                "transfer.web_share",
                "transfer.web_share",
                "untrusted_external cannot control Web Share",
                &ctx,
            )
            .await;
        return err_env(catalog, locale_pref, "transfer.web_share", err);
    }
    if !is_strict_human(&actor, p) {
        return err_env(
            catalog,
            locale_pref,
            "transfer.web_share",
            GuardrailError::unauthorized("transfer.web_share", "Web Share is strictly human-only"),
        );
    }
    if let Err(err) = reject_bare_host_path(p) {
        return err_env(catalog, locale_pref, "transfer.web_share", err);
    }

    let action = p
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("start")
        .trim()
        .to_ascii_lowercase();
    let dry_run = p.get("dry_run").and_then(Value::as_bool).unwrap_or(false);

    match action.as_str() {
        "status" => {
            let st = rt.cp.status().await;
            let view = rt.transfer.web_share_status().await;
            ok_env(
                catalog,
                locale_pref,
                "transfer.web_share",
                json!({
                    "state_version": st.state_version,
                    "action": "status",
                    "dry_run": dry_run,
                    "web_share": view,
                }),
                MessageKey::StatusConnected,
                params(&[("version", &st.state_version.to_string())]),
            )
        }
        "stop" => {
            if dry_run {
                let st = rt.cp.status().await;
                let view = rt.transfer.web_share_status().await;
                return ok_env(
                    catalog,
                    locale_pref,
                    "transfer.web_share",
                    json!({
                        "state_version": st.state_version,
                        "action": "stop",
                        "dry_run": true,
                        "web_share": view,
                    }),
                    MessageKey::StatusConnected,
                    params(&[("version", &st.state_version.to_string())]),
                );
            }
            if let Some(mut h) = rt.transfer.web_share.write().await.take() {
                h.stop("human_stopped").await;
            }
            let ver = rt
                .cp
                .record_audited_mutation(
                    &actor,
                    "web_share_stop",
                    "transfer.web_share",
                    "stopped=true".to_string(),
                    &ctx,
                )
                .await
                .unwrap_or(0);
            let view = rt.transfer.web_share_status().await;
            ok_env(
                catalog,
                locale_pref,
                "transfer.web_share",
                json!({
                    "state_version": ver,
                    "action": "stop",
                    "dry_run": false,
                    "web_share": view,
                }),
                MessageKey::StatusConnected,
                params(&[("version", &ver.to_string())]),
            )
        }
        "start" => {
            let mode_raw = p.get("mode").and_then(Value::as_str).unwrap_or("download");
            let Some(mode) = WebShareMode::parse(mode_raw) else {
                return err_env(
                    catalog,
                    locale_pref,
                    "transfer.web_share",
                    GuardrailError::invalid_argument("mode", "expected 'download' or 'upload'"),
                );
            };
            let Some(sandbox) = rt.transfer.sandbox_root() else {
                return err_env(
                    catalog,
                    locale_pref,
                    "transfer.web_share",
                    GuardrailError::invalid_argument(
                        "sandbox_root",
                        "transfer sandbox not configured",
                    ),
                );
            };
            let rel_path = match resolve_share_rel_path(rt, p, mode, &sandbox).await {
                Ok(r) => r,
                Err(err) => return err_env(catalog, locale_pref, "transfer.web_share", err),
            };
            // P2-4: Clamp idle_timeout_secs identically for both dry_run and live start.
            let idle_secs = p
                .get("idle_timeout_secs")
                .and_then(Value::as_u64)
                .unwrap_or(DEFAULT_WEB_SHARE_IDLE_SECS)
                .clamp(1, MAX_WEB_SHARE_IDLE_SECS);
            let bind_lan = p.get("bind_lan").and_then(Value::as_bool).unwrap_or(false);
            let transport_security = if bind_lan {
                "lan_ephemeral_pin_http"
            } else {
                "loopback_cleartext"
            };

            // RSI #10: dry_run NEVER binds a port, NEVER rotates/burns an active one-time PIN!
            if dry_run {
                let st = rt.cp.status().await;
                let current = rt.transfer.web_share_status().await;
                return ok_env(
                    catalog,
                    locale_pref,
                    "transfer.web_share",
                    json!({
                        "state_version": st.state_version,
                        "action": "start",
                        "dry_run": true,
                        "mode": mode,
                        "rel_path": rel_path,
                        "idle_timeout_secs": idle_secs,
                        "html_bytes": WEB_SHARE_HTML.len(),
                        "transport_security": transport_security,
                        "web_share": current,
                        "zero_audit_plaintext": true,
                    }),
                    MessageKey::StatusConnected,
                    params(&[("version", &st.state_version.to_string())]),
                );
            }

            if let Some(mut prev) = rt.transfer.web_share.write().await.take() {
                prev.stop("replaced").await;
            }
            let (handle, created) =
                match WebShareHandle::start(sandbox, mode, rel_path, idle_secs, bind_lan).await {
                    Ok(v) => v,
                    Err(err) => {
                        return err_env(
                            catalog,
                            locale_pref,
                            "transfer.web_share",
                            GuardrailError::invalid_argument(err.error_code(), &err.to_string()),
                        );
                    }
                };
            let view = handle.status_view();
            *rt.transfer.web_share.write().await = Some(handle);
            let detail = format!(
                "session_id={},mode={},port={},pin_fp={},idle_secs={}",
                created.session_id,
                created.mode.as_str(),
                created.listen_addr.port(),
                created.pin_fingerprint_sha256,
                created.idle_timeout_secs
            );
            match rt
                .cp
                .record_audited_mutation(
                    &actor,
                    "web_share_start",
                    "transfer.web_share",
                    detail,
                    &ctx,
                )
                .await
            {
                Ok(ver) => ok_env(
                    catalog,
                    locale_pref,
                    "transfer.web_share",
                    json!({
                        "state_version": ver,
                        "action": "start",
                        "dry_run": false,
                        "session_id": created.session_id,
                        "mode": created.mode,
                        "url": created.url,
                        "listen_addr": created.listen_addr.to_string(),
                        "port": created.listen_addr.port(),
                        "rel_path": created.rel_path,
                        "pin": created.pin.as_str(),
                        "pin_fingerprint_sha256": created.pin_fingerprint_sha256,
                        "idle_timeout_secs": created.idle_timeout_secs,
                        "html_bytes": created.html_bytes,
                        "transport_security": created.transport_security,
                        "web_share": view,
                        "zero_audit_plaintext": true,
                    }),
                    MessageKey::StatusConnected,
                    params(&[("version", &ver.to_string())]),
                ),
                Err(err) => {
                    // P2-2 rollback: stop and destroy listener if audit recording fails.
                    if let Some(mut h) = rt.transfer.web_share.write().await.take() {
                        h.stop("audit_rollback").await;
                    }
                    err_env(catalog, locale_pref, "transfer.web_share", err)
                }
            }
        }
        other => err_env(
            catalog,
            locale_pref,
            "transfer.web_share",
            GuardrailError::invalid_argument("action", &format!("unsupported action '{other}'")),
        ),
    }
}

async fn resolve_share_rel_path(
    rt: &DaemonRuntime,
    p: &Value,
    mode: WebShareMode,
    sandbox: &Path,
) -> Result<Option<String>, GuardrailError> {
    if mode == WebShareMode::Upload {
        let meta = fs::symlink_metadata(sandbox)
            .map_err(|e| GuardrailError::invalid_argument("sandbox_root", &e.to_string()))?;
        if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
            return Err(GuardrailError::invalid_argument(
                "sandbox_root",
                "sandbox root must be a non-symlink directory",
            ));
        }
        return Ok(None);
    }
    let rel = if let Some(r) = p.get("rel_path").and_then(Value::as_str) {
        r.to_string()
    } else if let Some(tid) = p.get("transfer_id").and_then(Value::as_str) {
        let sessions = rt.transfer.sessions.read().await;
        let tracked = sessions
            .get(tid)
            .ok_or_else(|| GuardrailError::not_found(tid))?;
        tracked
            .manifest
            .files
            .first()
            .map(|f| f.rel_path.clone())
            .ok_or_else(|| {
                GuardrailError::invalid_argument("transfer_id", "no files in transfer")
            })?
    } else {
        return Err(GuardrailError::invalid_argument(
            "rel_path",
            "download mode requires sandboxed rel_path or transfer_id",
        ));
    };
    let clean = validate_safe_rel_path(&rel)
        .map_err(|e| GuardrailError::invalid_argument(e.error_code(), &e.to_string()))?;
    let abs = resolve_confined_path(sandbox, &clean)
        .map_err(|e| GuardrailError::invalid_argument(e.error_code(), &e.to_string()))?;
    open_regular_file_nofollow(&abs)
        .map_err(|e| GuardrailError::invalid_argument(e.error_code(), &e.to_string()))?;
    Ok(Some(clean))
}
