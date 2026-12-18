//! `sovereign.feedback.v1` data contract and error types.
//!
//! Shared protocol constants and wire structs are re-exported directly from `sovereign-proto`
//! and `sovereign-feedback-core` (zero duplicate definitions).

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::config::ConfigError;

pub use sovereign_feedback_core::{
    BundleFormat, FeedbackCategory as SovereignFeedbackCategory,
    FeedbackDraft as SovereignFeedbackDraft, FeedbackError as SovereignFeedbackError,
    HumanConfirmation, MAX_RSI_QUEUE_BYTES, MAX_RSI_QUEUE_ENTRIES, RSI_FEEDBACK_SCHEMA,
    RsiFeedbackEntry, RsiFeedbackQueue, SanitizeOutcome, SanitizedFeedbackPreview,
    SubmissionArtifact as SovereignSubmissionArtifact,
    SubmissionChannel as SovereignSubmissionChannel, build_sanitized_preview, prepare_submission,
    sanitize_text as sovereign_sanitize_text, verify_sanitized_clean,
};
pub use sovereign_proto::{
    AnonymousRelayOption, DEFAULT_ANONYMOUS_RELAY_URL, DEFAULT_FEEDBACK_EMAIL,
    DEFAULT_FRICTION_RING_CAPACITY, DEFAULT_GITHUB_REPO,
    FEEDBACK_PROTOCOL as FEEDBACK_SCHEMA_VERSION, FeedbackDiagnostics, FeedbackEndpoints,
    FeedbackEnv, FeedbackSource, MAX_ANONYMOUS_PAYLOAD_BYTES, MAX_CRASH_NOTICE_BYTES,
    MAX_GITHUB_URL_LEN, MAX_MAILTO_URL_LEN, MAX_RECENT_EVENTS, MAX_REPRO_STEPS,
    MAX_STACK_SUMMARY_CHARS, MAX_SUMMARY_CHARS,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FeedbackProduct {
    Ori,
    Emo,
    #[default]
    Flx,
    Mgo,
    Sen,
}

impl FeedbackProduct {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Ori => "ori",
            Self::Emo => "emo",
            Self::Flx => "flx",
            Self::Mgo => "mgo",
            Self::Sen => "sen",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FeedbackKind {
    #[default]
    Bug,
    Feature,
    Friction,
    Crash,
}

impl FeedbackKind {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "bug" => Some(Self::Bug),
            "feature" | "request" => Some(Self::Feature),
            "friction" => Some(Self::Friction),
            "crash" => Some(Self::Crash),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Bug => "bug",
            Self::Feature => "feature",
            Self::Friction => "friction",
            Self::Crash => "crash",
        }
    }

    pub const fn to_sovereign_category(self) -> SovereignFeedbackCategory {
        match self {
            Self::Bug | Self::Crash => SovereignFeedbackCategory::BugReport,
            Self::Feature => SovereignFeedbackCategory::FeatureIdea,
            Self::Friction => SovereignFeedbackCategory::ExperienceFriction,
        }
    }
}

/// Canonical `sovereign.feedback.v1` JSON payload ready for preview and consented submission.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackPayload {
    pub schema: String,
    pub id: String,
    pub source: FeedbackSource,
    pub product: FeedbackProduct,
    pub kind: FeedbackKind,
    pub summary: String,
    pub repro_steps: Vec<String>,
    pub env: FeedbackEnv,
    pub diagnostics: FeedbackDiagnostics,
    pub redaction_verified: bool,
    pub contact_optional: Option<String>,
}

/// Raw unsanitized feedback draft supplied by a human or AI caller.
#[derive(Debug, Clone, Default)]
pub struct FeedbackDraft {
    pub source: FeedbackSource,
    pub product: FeedbackProduct,
    pub kind: FeedbackKind,
    pub summary: String,
    pub repro_steps: Vec<String>,
    pub env: Option<FeedbackEnv>,
    pub diagnostics: FeedbackDiagnostics,
    pub include_env: bool,
    pub contact_optional: Option<String>,
}

/// Counts of redacted sensitive items recorded during fail-closed local sanitization.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedactionReport {
    pub urls_and_subs_stripped: usize,
    pub secrets_and_keys_stripped: usize,
    pub paths_and_users_stripped: usize,
    pub ips_and_hosts_stripped: usize,
    pub total_redactions: usize,
    pub verified: bool,
}

impl RedactionReport {
    pub(crate) fn merge(&mut self, other: &Self) {
        self.urls_and_subs_stripped += other.urls_and_subs_stripped;
        self.secrets_and_keys_stripped += other.secrets_and_keys_stripped;
        self.paths_and_users_stripped += other.paths_and_users_stripped;
        self.ips_and_hosts_stripped += other.ips_and_hosts_stripped;
        self.total_redactions += other.total_redactions;
    }
}

/// Route 2: local sanitized bundle + pre-filled GitHub Issue/Discussion URLs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GithubSubmissionOption {
    pub issue_url: String,
    pub discussion_url: String,
    pub truncated: bool,
    pub markdown_bundle: String,
}

/// Route 3: pre-filled `mailto:` link + copyable sanitized Markdown bundle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailtoSubmissionOption {
    pub mailto_url: String,
    pub recipient: String,
    pub subject: String,
    pub truncated: bool,
    pub markdown_bundle: String,
}

/// All three zero-barrier submission routes generated from a verified payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubmissionChannels {
    pub anonymous_relay: AnonymousRelayOption,
    pub github: GithubSubmissionOption,
    pub mailto: MailtoSubmissionOption,
}

/// Complete 100% plaintext-previewable feedback package before any data leaves the device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackPreview {
    pub payload: FeedbackPayload,
    pub json_plaintext: String,
    pub markdown_bundle: String,
    pub redaction_report: RedactionReport,
    pub channels: SubmissionChannels,
}

/// Paths written by local sanitized bundle export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalBundleFiles {
    pub json_path: String,
    pub markdown_path: String,
}

#[derive(Debug, Error)]
pub enum FeedbackError {
    #[error("explicit user consent (user_consented=true) is required before submitting feedback")]
    ConsentRequired,
    #[error("feedback summary must not be empty")]
    EmptySummary,
    #[error("fail-closed redaction verification failed: {0}")]
    RedactionVerificationFailed(String),
    #[error("sanitized feedback payload ({actual} bytes) exceeds limit ({max} bytes)")]
    PayloadTooLarge { actual: usize, max: usize },
    #[error("invalid feedback configuration: {0}")]
    InvalidConfig(String),
    #[error("feedback I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("feedback persistence error: {0}")]
    Config(#[from] ConfigError),
    #[error("feedback JSON error: {0}")]
    Json(#[from] serde_json::Error),
}
