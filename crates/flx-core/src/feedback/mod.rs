//! Unified five-plane sovereign feedback engine (`sovereign.feedback.v1`).
//!
//! Provides zero-dependency fail-closed local sanitization, 3-route zero-barrier
//! submission packaging (anonymous relay, pre-filled GitHub, pre-filled `mailto:`),
//! atomic minimal crash notices, and a local-only bounded AI/CLI friction ring.

pub mod builder;
pub mod crash_store;
pub mod friction_ring;
pub mod sanitizer;
mod sanitizer_kv;
mod sanitizer_tokens;
pub mod schema;

pub use builder::{
    build_feedback_preview, generate_feedback_id, percent_encode, validate_submit_gate,
    write_local_bundle,
};
pub use crash_store::{CrashNotice, CrashNoticeDraft, CrashNoticeStore};
pub use friction_ring::{
    FrictionCategory, FrictionCluster, FrictionEvent, FrictionEventDraft, FrictionRing,
};
pub use sanitizer::FeedbackSanitizer;
pub use schema::{
    AnonymousRelayOption, DEFAULT_ANONYMOUS_RELAY_URL, DEFAULT_FEEDBACK_EMAIL,
    DEFAULT_FRICTION_RING_CAPACITY, DEFAULT_GITHUB_REPO, FEEDBACK_SCHEMA_VERSION,
    FeedbackDiagnostics, FeedbackDraft, FeedbackEndpoints, FeedbackEnv, FeedbackError,
    FeedbackKind, FeedbackPayload, FeedbackPreview, FeedbackProduct, FeedbackSource,
    GithubSubmissionOption, LocalBundleFiles, MAX_ANONYMOUS_PAYLOAD_BYTES, MAX_CRASH_NOTICE_BYTES,
    MAX_GITHUB_URL_LEN, MAX_MAILTO_URL_LEN, MAX_RECENT_EVENTS, MAX_REPRO_STEPS,
    MAX_STACK_SUMMARY_CHARS, MAX_SUMMARY_CHARS, MailtoSubmissionOption, RedactionReport,
    SubmissionChannels,
};
