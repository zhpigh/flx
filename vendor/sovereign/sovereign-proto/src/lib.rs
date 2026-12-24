//! `sovereign-proto`: shared micro-protocols, century-scale sensory envelope,
//! fail-closed redaction, anti-drift verification, and authoritative contract vectors for `jvs`.

pub mod anti_drift;
pub mod common;
pub mod composer;
pub mod error;
pub mod feedback;
pub mod identity;
pub mod live;
pub mod redactor;
pub mod sensory;
pub mod strict_json;
pub mod transfer;
pub mod vectors;

pub use anti_drift::{AntiDriftValidator, ObservedEnvelope};
pub use common::{MessageOrigin, PlaneId};
pub use composer::{
    classify_attachment_kind, fold_long_paste, fold_long_paste_default, infer_mime_from_ext,
    scrub_sync_text, validate_attachment_path, ComposerAttachment, ComposerAttachmentKind,
    ComposerAttachmentSummary, ComposerDraft, ComposerDraftLoadOutcome, ComposerDraftSaveOutcome,
    ComposerDraftStore, ComposerDraftSyncSummary, ComposerPendingQueue, ComposerQueuedItem,
    ComposerRecallRing, ComposerStoreError, PasteFoldResult, COMPOSER_DRAFT_FILENAME,
    COMPOSER_PROTOCOL, DEFAULT_FOLD_CHAR_THRESHOLD, DEFAULT_FOLD_LINE_THRESHOLD,
    DEFAULT_PENDING_QUEUE_CAPACITY, DEFAULT_RECALL_CAPACITY, MAX_ATTACHMENTS_PER_DRAFT,
    MAX_DRAFT_FILE_BYTES,
};
pub use error::{DriftError, ProtoError};
pub use feedback::{
    build_feedback_preview, generate_feedback_id, validate_feedback_policy, validate_submit_gate,
    AnonymousRelayOption, FeedbackDiagnostics, FeedbackDraft, FeedbackEndpoints, FeedbackEnv,
    FeedbackEnvelope, FeedbackKind, FeedbackPayload, FeedbackPolicyCheck, FeedbackPreview,
    FeedbackReport, FeedbackSanitizer, FeedbackSource, GithubSubmissionOption,
    MailtoSubmissionOption, RedactionReport, SanitizedContextSnapshot, SubmissionChannel,
    SubmissionChannels, DEFAULT_ANONYMOUS_RELAY_URL, DEFAULT_FEEDBACK_EMAIL,
    DEFAULT_FRICTION_RING_CAPACITY, DEFAULT_GITHUB_REPO, FEEDBACK_PROTOCOL,
    MAX_ANONYMOUS_PAYLOAD_BYTES, MAX_CRASH_NOTICE_BYTES, MAX_GITHUB_URL_LEN, MAX_MAILTO_URL_LEN,
    MAX_RECENT_EVENTS, MAX_REPRO_STEPS, MAX_STACK_SUMMARY_CHARS, MAX_SUMMARY_CHARS,
};
pub use identity::{
    validate_wire_json, ApprovalDecision, ApprovalRequest, CapabilityGrant, HumanPreemptionEvent,
    IdentityEnvelope, IdentityMessage, LocalIdentity, PreemptionTrigger, IDENTITY_PROTOCOL,
};
pub use live::{InkPoint, InkStroke, InputActionKind, LiveEnvelope, LiveMessage, LIVE_PROTOCOL};
pub use redactor::{PrivacyMaskDecision, Redactor, SensitiveContext, REDACTED_MARKER};
pub use sensory::{ModalityUri, PrivacyClass, SensoryDimension, SensoryEnvelope, SpatialAnchor};
pub use strict_json::{validate_no_duplicate_keys, MAX_JSON_DEPTH};
pub use transfer::{
    compute_sha256_hex, verify_chunk, TransferAck, TransferChunk, TransferComplete,
    TransferEnvelope, TransferManifest, TransferMessage, TransferResume, TRANSFER_PROTOCOL,
};
