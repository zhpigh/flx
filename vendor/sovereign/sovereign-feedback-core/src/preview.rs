//! 3-choose-1 feedback form draft and fail-closed sanitized pre-send preview
//! (`sovereign.feedback.v1`).

use crate::error::FeedbackError;
use crate::sanitize::{sanitize_text, verify_sanitized_clean};
use serde::{Deserialize, Serialize};
use sovereign_brain_core::epoch_now_ms;
use sovereign_i18n_core::{translate, CoreLocale};
use sovereign_proto::{
    generate_feedback_id, FeedbackDiagnostics, FeedbackEnv, FeedbackKind, FeedbackPayload,
    FeedbackSource, PlaneId, FEEDBACK_PROTOCOL, MAX_REPRO_STEPS, MAX_STACK_SUMMARY_CHARS,
    MAX_SUMMARY_CHARS,
};

/// Maximum sanitized length for description / log / diff excerpts.
pub const MAX_TITLE_CHARS: usize = 160;
pub const MAX_DESCRIPTION_CHARS: usize = 3_000;
pub const MAX_LOG_EXCERPT_CHARS: usize = 2_000;
pub const MAX_CONFIG_DIFF_CHARS: usize = 2_000;

/// Unified 3-choose-1 feedback category across all 6 sovereign apps.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FeedbackCategory {
    #[default]
    BugReport,
    FeatureIdea,
    ExperienceFriction,
}

impl FeedbackCategory {
    pub const ALL: [FeedbackCategory; 3] =
        [Self::BugReport, Self::FeatureIdea, Self::ExperienceFriction];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BugReport => "bug_report",
            Self::FeatureIdea => "feature_idea",
            Self::ExperienceFriction => "experience_friction",
        }
    }

    pub const fn github_label(self) -> &'static str {
        match self {
            Self::BugReport => "bug",
            Self::FeatureIdea => "feature",
            Self::ExperienceFriction => "friction",
        }
    }

    pub const fn to_proto_kind(self) -> FeedbackKind {
        match self {
            Self::BugReport => FeedbackKind::Bug,
            Self::FeatureIdea => FeedbackKind::Feature,
            Self::ExperienceFriction => FeedbackKind::Friction,
        }
    }

    pub const fn i18n_key(self) -> &'static str {
        match self {
            Self::BugReport => "feedback.category.bug_report",
            Self::FeatureIdea => "feedback.category.feature_idea",
            Self::ExperienceFriction => "feedback.category.experience_friction",
        }
    }

    pub fn localized_label(self, locale: &str) -> &'static str {
        let code = CoreLocale::from_tag(locale).as_code();
        translate(code, self.i18n_key())
    }
}

/// Raw user-supplied feedback draft before mandatory sanitization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackDraft {
    pub app_id: String,
    pub app_version: String,
    pub os_version: String,
    #[serde(default)]
    pub category: FeedbackCategory,
    pub title: String,
    pub description: String,
    #[serde(default)]
    pub include_diagnostics: bool,
    #[serde(default)]
    pub sanitized_log_excerpt: Option<String>,
    #[serde(default)]
    pub sanitized_config_diff: Option<String>,
    /// Optional reproduction steps for full compatibility with `mgo`/`flx` feedback forms.
    #[serde(default)]
    pub repro_steps: Vec<String>,
    /// Optional app-known sensitive terms (private node hosts, custom domains) to scrub.
    #[serde(default)]
    pub known_terms: Vec<String>,
}

/// 100% plaintext-previewable, fail-closed sanitized feedback package ready for explicit human review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SanitizedFeedbackPreview {
    pub schema: String,
    pub id: String,
    pub created_at_ms: u64,
    pub app_id: String,
    pub app_version: String,
    pub os_version: String,
    pub category: FeedbackCategory,
    pub title: String,
    pub description: String,
    pub include_diagnostics: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sanitized_log_excerpt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sanitized_config_diff: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repro_steps: Vec<String>,
    pub redacted_count: usize,
    pub redaction_verified: bool,
    pub human_readable_preview: String,
    pub json_plaintext: String,
}

impl SanitizedFeedbackPreview {
    /// Converts this sanitized preview into a canonical `sovereign_proto::FeedbackPayload`.
    pub fn to_proto_payload(&self) -> Result<FeedbackPayload, FeedbackError> {
        let product = parse_plane_id(&self.app_id);
        let summary_combined = if self.description.trim().is_empty() {
            self.title.clone()
        } else {
            truncate_chars(
                &format!("{} — {}", self.title, self.description),
                MAX_SUMMARY_CHARS,
            )
        };
        let stack_summary = self
            .sanitized_log_excerpt
            .as_deref()
            .map(|s| truncate_chars(s, MAX_STACK_SUMMARY_CHARS));
        let recent_events = self
            .sanitized_config_diff
            .as_deref()
            .map(|d| vec![truncate_chars(d, 160)])
            .unwrap_or_default();

        let payload = FeedbackPayload {
            schema: FEEDBACK_PROTOCOL.to_string(),
            id: self.id.clone(),
            source: FeedbackSource::InApp,
            product,
            kind: self.category.to_proto_kind(),
            summary: summary_combined,
            repro_steps: self.repro_steps.clone(),
            env: FeedbackEnv {
                app_version: self.app_version.clone(),
                commit: "local".to_string(),
                os: self.os_version.clone(),
                locale: "en".to_string(),
                theme: "system".to_string(),
            },
            diagnostics: FeedbackDiagnostics {
                error_code: None,
                latency_ms: None,
                recent_events,
                stack_summary,
            },
            redaction_verified: self.redaction_verified,
            contact_optional: None,
        };
        payload.validate()?;
        Ok(payload)
    }
}

fn parse_plane_id(app_id: &str) -> PlaneId {
    match app_id.trim().to_ascii_lowercase().as_str() {
        "ori" => PlaneId::Ori,
        "emo" => PlaneId::Emo,
        "flx" => PlaneId::Flx,
        "mgo" => PlaneId::Mgo,
        "sen" => PlaneId::Sen,
        _ => PlaneId::Jvs,
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    match s.char_indices().nth(max_chars) {
        Some((idx, _)) => s[..idx].to_string(),
        None => s.to_string(),
    }
}

/// Builds a fail-closed sanitized pre-send preview from a raw [`FeedbackDraft`].
///
/// Guarantees:
/// - Forces every field (including pre-labeled `sanitized_log_excerpt` and `sanitized_config_diff`)
///   through [`sanitize_text`] (`Redactor` + `FeedbackSanitizer` + `~/` home-path stripping +
///   email/IP/API-key/Bearer/PEM scrubbing).
/// - Omits diagnostics completely when `draft.include_diagnostics == false`.
/// - Runs fail-closed post-redaction audit [`verify_sanitized_clean`] across serialized JSON and
///   Markdown preview before setting `redaction_verified = true`.
pub fn build_sanitized_preview(
    draft: &FeedbackDraft,
) -> Result<SanitizedFeedbackPreview, FeedbackError> {
    if draft.app_id.trim().is_empty() {
        return Err(FeedbackError::EmptyField("app_id"));
    }
    if draft.title.trim().is_empty() {
        return Err(FeedbackError::EmptyField("title"));
    }
    if draft.description.trim().is_empty() {
        return Err(FeedbackError::EmptyField("description"));
    }

    let terms = &draft.known_terms;
    let mut redacted_count = 0usize;

    let app_id_out = sanitize_text(draft.app_id.trim(), terms, 32);
    redacted_count += app_id_out.redacted_count;

    let app_ver_out = sanitize_text(draft.app_version.trim(), terms, 64);
    redacted_count += app_ver_out.redacted_count;

    let os_ver_out = sanitize_text(draft.os_version.trim(), terms, 96);
    redacted_count += os_ver_out.redacted_count;

    let title_out = sanitize_text(draft.title.trim(), terms, MAX_TITLE_CHARS);
    redacted_count += title_out.redacted_count;
    if title_out.text.trim().is_empty() {
        return Err(FeedbackError::EmptyField("title"));
    }

    let desc_out = sanitize_text(draft.description.trim(), terms, MAX_DESCRIPTION_CHARS);
    redacted_count += desc_out.redacted_count;
    if desc_out.text.trim().is_empty() {
        return Err(FeedbackError::EmptyField("description"));
    }

    let mut repro_steps = Vec::new();
    for step in draft.repro_steps.iter().take(MAX_REPRO_STEPS) {
        let out = sanitize_text(step.trim(), terms, 240);
        redacted_count += out.redacted_count;
        if !out.text.trim().is_empty() {
            repro_steps.push(out.text);
        }
    }

    let (sanitized_log_excerpt, sanitized_config_diff) = if draft.include_diagnostics {
        let log = draft
            .sanitized_log_excerpt
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| {
                let out = sanitize_text(s, terms, MAX_LOG_EXCERPT_CHARS);
                redacted_count += out.redacted_count;
                out.text
            });
        let diff = draft
            .sanitized_config_diff
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| {
                let out = sanitize_text(s, terms, MAX_CONFIG_DIFF_CHARS);
                redacted_count += out.redacted_count;
                out.text
            });
        (log, diff)
    } else {
        (None, None)
    };

    let id = generate_feedback_id("fb");
    let created_at_ms = epoch_now_ms();

    let mut preview = SanitizedFeedbackPreview {
        schema: FEEDBACK_PROTOCOL.to_string(),
        id,
        created_at_ms,
        app_id: app_id_out.text,
        app_version: app_ver_out.text,
        os_version: os_ver_out.text,
        category: draft.category,
        title: title_out.text,
        description: desc_out.text,
        include_diagnostics: draft.include_diagnostics,
        sanitized_log_excerpt,
        sanitized_config_diff,
        repro_steps,
        redacted_count,
        redaction_verified: false,
        human_readable_preview: String::new(),
        json_plaintext: String::new(),
    };

    let human_readable = format_human_preview(&preview);
    verify_sanitized_clean(&human_readable, terms)?;

    preview.redaction_verified = true;
    preview.human_readable_preview = human_readable;

    // Serialize a clean diagnostic JSON body without duplicating `json_plaintext` inside itself.
    let json_doc = serde_json::json!({
        "schema": preview.schema,
        "id": preview.id,
        "created_at_ms": preview.created_at_ms,
        "app_id": preview.app_id,
        "app_version": preview.app_version,
        "os_version": preview.os_version,
        "category": preview.category,
        "title": preview.title,
        "description": preview.description,
        "include_diagnostics": preview.include_diagnostics,
        "sanitized_log_excerpt": preview.sanitized_log_excerpt,
        "sanitized_config_diff": preview.sanitized_config_diff,
        "repro_steps": preview.repro_steps,
        "redacted_count": preview.redacted_count,
        "redaction_verified": preview.redaction_verified,
    });
    let json_plaintext = serde_json::to_string_pretty(&json_doc)
        .map_err(|e| FeedbackError::Serialization(e.to_string()))?;
    verify_sanitized_clean(&json_plaintext, terms)?;

    preview.json_plaintext = json_plaintext;
    Ok(preview)
}

fn format_human_preview(p: &SanitizedFeedbackPreview) -> String {
    let mut md = String::new();
    md.push_str(&format!(
        "## [{}][{}] {}\n\n",
        p.app_id,
        p.category.github_label(),
        p.title
    ));
    md.push_str(&format!("- Feedback ID: `{}`\n", p.id));
    md.push_str(&format!("- App: `{} {}`\n", p.app_id, p.app_version));
    md.push_str(&format!("- OS: `{}`\n", p.os_version));
    md.push_str(&format!(
        "- Redacted Items: `{}` (verified clean)\n\n",
        p.redacted_count
    ));
    md.push_str("### Description\n");
    md.push_str(&p.description);
    md.push_str("\n\n");

    if !p.repro_steps.is_empty() {
        md.push_str("### Steps to Reproduce\n");
        for (idx, step) in p.repro_steps.iter().enumerate() {
            md.push_str(&format!("{}. {step}\n", idx + 1));
        }
        md.push('\n');
    }

    if p.include_diagnostics {
        if let Some(ref log) = p.sanitized_log_excerpt {
            md.push_str("### Sanitized Log Excerpt\n```\n");
            md.push_str(log);
            md.push_str("\n```\n\n");
        }
        if let Some(ref diff) = p.sanitized_config_diff {
            md.push_str("### Sanitized Config Diff\n```\n");
            md.push_str(diff);
            md.push_str("\n```\n\n");
        }
    }

    md
}
