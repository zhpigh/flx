//! `sovereign-feedback-core`: thin zero-UI shared foundation for `sovereign.feedback.v1` and
//! per-app `sovereign.rsi.v1` local friction queues across all 6 sovereign apps
//! (`ori`, `emo`, `flx`, `mgo`, `sen`, `jvs`).
//!
//! Guarantees:
//! - `#![forbid(unsafe_code)]`, zero new external dependencies (reuses `sovereign-proto` + `sovereign-brain-core`).
//! - Fail-closed redaction (`Redactor` + `FeedbackSanitizer` + `/Users/<name>/` -> `~/` + email/IP/API-key/Bearer/PEM).
//! - Default zero silent upload: every submission channel (`GitHubIssue`, `Mailto`, `LocalBundle`)
//!   requires explicit [`HumanConfirmation::explicit_human_trigger`].
//! - Atomic `0600` (`O_NOFOLLOW`) local bundle export & per-app isolated `apps/<app>/feedback-queue.jsonl`.

#![forbid(unsafe_code)]

pub mod channels;
pub mod error;
pub mod preview;
pub mod rsi_queue;
pub mod sanitize;

pub use channels::{
    percent_encode, prepare_submission, BundleFormat, HumanConfirmation, SubmissionArtifact,
    SubmissionChannel,
};
pub use error::FeedbackError;
pub use preview::{
    build_sanitized_preview, FeedbackCategory, FeedbackDraft, SanitizedFeedbackPreview,
    MAX_CONFIG_DIFF_CHARS, MAX_DESCRIPTION_CHARS, MAX_LOG_EXCERPT_CHARS, MAX_TITLE_CHARS,
};
pub use rsi_queue::{
    RsiFeedbackEntry, RsiFeedbackQueue, MAX_RSI_QUEUE_BYTES, MAX_RSI_QUEUE_ENTRIES,
    RSI_FEEDBACK_SCHEMA,
};
pub use sanitize::{sanitize_text, verify_sanitized_clean, SanitizeOutcome};
