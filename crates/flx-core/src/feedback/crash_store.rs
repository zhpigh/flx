//! Minimal atomic sanitized crash notice store (`.tmp.<pid>.<atomic_seq>`, `0600`, zero secrets).
//!
//! Records only version/OS/error-code/exit-code/sanitized stack summary on crash. On next startup,
//! returns a read-only pending notice for explicit human consent; clears immediately after send
//! or dismissal.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::config::persistence::{read_regular_file_nofollow_bounded, write_atomic_file_no_backup};
use crate::feedback::builder::generate_feedback_id;
use crate::feedback::fs_guard::ensure_secure_parent_for_file;
use crate::feedback::sanitizer::FeedbackSanitizer;
use crate::feedback::schema::{
    FEEDBACK_SCHEMA_VERSION, FeedbackDiagnostics, FeedbackDraft, FeedbackEnv, FeedbackError,
    FeedbackKind, FeedbackProduct, FeedbackSource, MAX_CRASH_NOTICE_BYTES, MAX_STACK_SUMMARY_CHARS,
};

/// Minimal sanitized crash notice persisted across restarts for gentle opt-in confirmation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrashNotice {
    pub schema: String,
    pub id: String,
    pub app_version: String,
    pub commit: String,
    pub os: String,
    pub module: String,
    pub error_code: String,
    pub exit_code: Option<i32>,
    pub stack_summary: String,
    pub created_unix_secs: u64,
    pub redaction_verified: bool,
}

fn parse_crash_notice_val(val: &serde_json::Value) -> Result<CrashNotice, FeedbackError> {
    let me = |e: crate::GuardrailError| {
        FeedbackError::Config(crate::ConfigError::ParseError(e.to_string()))
    };
    let o = crate::JsonObj::from_value(val, false).map_err(me)?;
    let exit_code = match o.get("exit_code") {
        None | Some(serde_json::Value::Null) => None,
        Some(v) => Some(
            v.as_i64()
                .and_then(|n| i32::try_from(n).ok())
                .ok_or_else(|| {
                    FeedbackError::Config(crate::ConfigError::ParseError(
                        "invalid exit_code".into(),
                    ))
                })?,
        ),
    };
    Ok(CrashNotice {
        schema: o.req_str("schema").map_err(me)?,
        id: o.req_str("id").map_err(me)?,
        app_version: o.req_str("app_version").map_err(me)?,
        commit: o.req_str("commit").map_err(me)?,
        os: o.req_str("os").map_err(me)?,
        module: o.req_str("module").map_err(me)?,
        error_code: o.req_str("error_code").map_err(me)?,
        exit_code,
        stack_summary: o.req_str("stack_summary").map_err(me)?,
        created_unix_secs: o.req_u64("created_unix_secs").map_err(me)?,
        redaction_verified: o.req_bool("redaction_verified").map_err(me)?,
    })
}

pub(crate) fn parse_friction_event_val(
    val: &serde_json::Value,
) -> Option<crate::feedback::FrictionEvent> {
    use crate::feedback::FrictionCategory;
    let o = crate::JsonObj::from_value(val, false).ok()?;
    let source = match o.req_str("source").ok()?.as_str() {
        "in_app" => FeedbackSource::InApp,
        "crash_recovery" => FeedbackSource::CrashRecovery,
        "web_anon" => FeedbackSource::WebAnon,
        "github" => FeedbackSource::Github,
        "ai_agent" => FeedbackSource::AiAgent,
        _ => return None,
    };
    let product = match o.req_str("product").ok()?.as_str() {
        "ori" => FeedbackProduct::Ori,
        "emo" => FeedbackProduct::Emo,
        "flx" => FeedbackProduct::Flx,
        "mgo" => FeedbackProduct::Mgo,
        "sen" => FeedbackProduct::Sen,
        _ => return None,
    };
    let category = match o.req_str("category").ok()?.as_str() {
        "route_failure" => FrictionCategory::RouteFailure,
        "timeout" => FrictionCategory::Timeout,
        "retry_burst" => FrictionCategory::RetryBurst,
        "unexpected_error" => FrictionCategory::UnexpectedError,
        "human_preempted" => FrictionCategory::HumanPreempted,
        "capability_gap" => FrictionCategory::CapabilityGap,
        "other" => FrictionCategory::Other,
        _ => return None,
    };
    Some(crate::feedback::FrictionEvent {
        schema: o.req_str("schema").ok()?,
        id: o.req_str("id").ok()?,
        timestamp_unix_secs: o.req_u64("timestamp_unix_secs").ok()?,
        source,
        product,
        tool_or_cmd: o.req_str("tool_or_cmd").ok()?,
        category,
        error_code: o.opt_str("error_code").ok()?,
        latency_ms: o.opt_u64("latency_ms").ok()?,
        retry_count: o.req_u32("retry_count").ok()?,
        summary: o.req_str("summary").ok()?,
        param_skeleton: o.req_str_vec("param_skeleton").ok()?,
        redaction_verified: o.req_bool("redaction_verified").ok()?,
    })
}

/// Raw unsanitized crash details captured at panic/signal boundary.
#[derive(Debug, Clone, Default)]
pub struct CrashNoticeDraft {
    pub app_version: String,
    pub commit: String,
    pub os: String,
    pub module: String,
    pub error_code: String,
    pub exit_code: Option<i32>,
    pub stack_summary: String,
}

/// Atomic on-disk store for a single pending sanitized crash notice.
#[derive(Debug, Clone)]
pub struct CrashNoticeStore {
    path: PathBuf,
}

impl CrashNoticeStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Sanitize, fail-closed verify, size-cap, and atomically persist a minimal crash notice.
    pub fn record_crash(
        &self,
        draft: &CrashNoticeDraft,
        sanitizer: &FeedbackSanitizer,
    ) -> Result<CrashNotice, FeedbackError> {
        let app_version =
            sanitize_or_default(sanitizer, &draft.app_version, 64, env!("CARGO_PKG_VERSION"));
        let commit = sanitize_or_default(sanitizer, &draft.commit, 64, "local");
        let default_os = format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH);
        let os = sanitize_or_default(sanitizer, &draft.os, 96, &default_os);
        let module = sanitize_or_default(sanitizer, &draft.module, 96, "flx-daemon");
        let error_code = sanitize_or_default(sanitizer, &draft.error_code, 96, "UNEXPECTED_EXIT");
        let (stack_summary, _) =
            sanitizer.sanitize_text(draft.stack_summary.trim(), MAX_STACK_SUMMARY_CHARS);

        let mut notice = CrashNotice {
            schema: FEEDBACK_SCHEMA_VERSION.to_string(),
            id: generate_feedback_id("crash"),
            app_version,
            commit,
            os,
            module,
            error_code,
            exit_code: draft.exit_code,
            stack_summary,
            created_unix_secs: unix_now_secs(),
            redaction_verified: false,
        };

        let verify_json = crate::to_compact_json_string(&notice)?;
        sanitizer
            .verify_clean(&verify_json)
            .map_err(FeedbackError::RedactionVerificationFailed)?;
        notice.redaction_verified = true;

        let encoded = crate::to_pretty_json_vec(&notice)?;
        if encoded.len() > MAX_CRASH_NOTICE_BYTES {
            return Err(FeedbackError::PayloadTooLarge {
                actual: encoded.len(),
                max: MAX_CRASH_NOTICE_BYTES,
            });
        }
        ensure_secure_parent_for_file(&self.path, true)?;
        write_atomic_file_no_backup(&self.path, &encoded)?;
        Ok(notice)
    }

    /// Read-only load of the pending sanitized crash notice, if present.
    pub fn load_pending(&self) -> Result<Option<CrashNotice>, FeedbackError> {
        ensure_secure_parent_for_file(&self.path, false)?;
        match read_regular_file_nofollow_bounded(&self.path, (MAX_CRASH_NOTICE_BYTES * 2) as u64) {
            Ok(bytes) => {
                let val: serde_json::Value = crate::parse_json_utf8(&bytes)?;
                let notice = parse_crash_notice_val(&val)?;
                if !notice.redaction_verified {
                    return Err(FeedbackError::RedactionVerificationFailed(
                        "persisted crash notice missing redaction_verified=true".to_string(),
                    ));
                }
                Ok(Some(notice))
            }
            Err(crate::ConfigError::Io(ref err)) if err.kind() == ErrorKind::NotFound => Ok(None),
            Err(err) => Err(FeedbackError::Config(err)),
        }
    }

    /// Clear any pending crash notice immediately (refuses symlinks & symlinked parents).
    /// Returns `true` if a file was removed, `false` if none existed.
    pub fn dismiss(&self) -> Result<bool, FeedbackError> {
        ensure_secure_parent_for_file(&self.path, false)?;
        match fs::symlink_metadata(&self.path) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(FeedbackError::Io(std::io::Error::new(
                        ErrorKind::PermissionDenied,
                        format!(
                            "refusing to remove symlink crash notice: {}",
                            self.path.display()
                        ),
                    )));
                }
                fs::remove_file(&self.path)?;
                Ok(true)
            }
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(false),
            Err(err) => Err(FeedbackError::Io(err)),
        }
    }

    /// Convert a pending crash notice into a `FeedbackDraft` for user preview & consented submit.
    pub fn to_feedback_draft(notice: &CrashNotice, locale: &str, theme: &str) -> FeedbackDraft {
        let exit_part = notice
            .exit_code
            .map(|c| format!(" (exit {c})"))
            .unwrap_or_default();
        FeedbackDraft {
            source: FeedbackSource::CrashRecovery,
            product: FeedbackProduct::Flx,
            kind: FeedbackKind::Crash,
            summary: format!(
                "Crash recovery notice in {}: {}{}",
                notice.module, notice.error_code, exit_part
            ),
            repro_steps: Vec::new(),
            env: Some(FeedbackEnv {
                app_version: notice.app_version.clone(),
                commit: notice.commit.clone(),
                os: notice.os.clone(),
                locale: locale.to_string(),
                theme: theme.to_string(),
            }),
            diagnostics: FeedbackDiagnostics {
                error_code: Some(notice.error_code.clone()),
                latency_ms: None,
                recent_events: vec![format!("crash_module={}", notice.module)],
                stack_summary: (!notice.stack_summary.is_empty())
                    .then(|| notice.stack_summary.clone()),
            },
            include_env: true,
            contact_optional: None,
        }
    }
}

fn sanitize_or_default(
    sanitizer: &FeedbackSanitizer,
    raw: &str,
    max_chars: usize,
    fallback: &str,
) -> String {
    let (clean, _) = sanitizer.sanitize_text(raw.trim(), max_chars);
    if clean.trim().is_empty() {
        fallback.to_string()
    } else {
        clean
    }
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
