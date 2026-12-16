//! `sovereign.feedback.v1` data contract and error types (zero external dependencies).

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::config::ConfigError;

/// Unified schema identifier shared across the five-plane sovereign suite.
pub const FEEDBACK_SCHEMA_VERSION: &str = "sovereign.feedback.v1";

/// Default public repository slug (`owner/repo`) for pre-filled GitHub links.
pub const DEFAULT_GITHUB_REPO: &str = "flx-network/flx";

/// Default public feedback email address for pre-filled `mailto:` links.
pub const DEFAULT_FEEDBACK_EMAIL: &str = "feedback@flx.network";

/// Default stateless anonymous relay endpoint (HTTPS only in production).
pub const DEFAULT_ANONYMOUS_RELAY_URL: &str = "https://feedback.flx.network/v1/submit";

/// Maximum allowed byte size for compact `sovereign.feedback.v1` anonymous relay JSON.
pub const MAX_ANONYMOUS_PAYLOAD_BYTES: usize = 16 * 1024;

/// Maximum characters preserved in `summary`.
pub const MAX_SUMMARY_CHARS: usize = 500;

/// Maximum reproduction steps preserved.
pub const MAX_REPRO_STEPS: usize = 12;

/// Maximum recent sanitized state-machine events attached to diagnostics.
pub const MAX_RECENT_EVENTS: usize = 10;

/// Maximum characters preserved in `stack_summary`.
pub const MAX_STACK_SUMMARY_CHARS: usize = 1500;

/// Safe maximum URL length for pre-filled GitHub Issue/Discussion links.
pub const MAX_GITHUB_URL_LEN: usize = 2000;

/// Safe maximum URL length for pre-filled `mailto:` links.
pub const MAX_MAILTO_URL_LEN: usize = 1800;

/// Default and maximum bounded capacity of the local AI/CLI friction ring log.
pub const DEFAULT_FRICTION_RING_CAPACITY: usize = 256;

/// Maximum byte size for a persisted crash notice file.
pub const MAX_CRASH_NOTICE_BYTES: usize = 4 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FeedbackSource {
    #[default]
    InApp,
    CrashRecovery,
    WebAnon,
    Github,
    AiAgent,
}

impl FeedbackSource {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "in_app" | "in-app" | "cli" => Some(Self::InApp),
            "crash_recovery" | "crash-recovery" | "crash" => Some(Self::CrashRecovery),
            "web_anon" | "web-anon" => Some(Self::WebAnon),
            "github" => Some(Self::Github),
            "ai_agent" | "ai-agent" | "mcp" | "ai" => Some(Self::AiAgent),
            _ => None,
        }
    }
}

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
}

/// Sanitized non-PII runtime environment summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackEnv {
    pub app_version: String,
    pub commit: String,
    pub os: String,
    pub locale: String,
    pub theme: String,
}

impl Default for FeedbackEnv {
    fn default() -> Self {
        Self {
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            commit: "local".to_string(),
            os: format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH),
            locale: "en-US".to_string(),
            theme: "system".to_string(),
        }
    }
}

/// Sanitized diagnostics attached to a `sovereign.feedback.v1` payload.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackDiagnostics {
    pub error_code: Option<String>,
    pub latency_ms: Option<u64>,
    pub recent_events: Vec<String>,
    pub stack_summary: Option<String>,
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

/// Public target endpoints for the three submission channels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedbackEndpoints {
    pub github_repo: String,
    pub feedback_email: String,
    pub anonymous_relay_url: String,
}

impl Default for FeedbackEndpoints {
    fn default() -> Self {
        Self {
            github_repo: DEFAULT_GITHUB_REPO.to_string(),
            feedback_email: DEFAULT_FEEDBACK_EMAIL.to_string(),
            anonymous_relay_url: DEFAULT_ANONYMOUS_RELAY_URL.to_string(),
        }
    }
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

/// Route 1: zero-login one-click anonymous relay submission option.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnonymousRelayOption {
    pub endpoint: String,
    pub compact_json: String,
    pub payload_bytes: usize,
    pub max_bytes: usize,
    pub within_limit: bool,
    pub requires_consent: bool,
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
