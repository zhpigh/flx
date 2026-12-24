use crate::sensory::PrivacyClass;
use thiserror::Error;

/// Errors returned by `AntiDriftValidator::verify` during post-approval verification.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DriftError {
    #[error("fail-closed: secure text field is focused; execution forbidden")]
    SecureFieldFocused,

    #[error("foreground app drifted: approved={approved:?}, live={live:?}")]
    ForegroundAppMismatch { approved: String, live: String },

    #[error("window id drifted: approved={approved}, live={live}")]
    WindowIdMismatch { approved: u64, live: u64 },

    #[error("frame hash drifted: approved={approved}, live={live}")]
    FrameHashMismatch { approved: String, live: String },

    #[error(
        "focused accessibility element drifted: approved=({approved_role:?}, {approved_title:?}), live=({live_role:?}, {live_title:?})"
    )]
    FocusedAxMismatch {
        approved_role: Option<String>,
        live_role: Option<String>,
        approved_title: Option<String>,
        live_title: Option<String>,
    },

    #[error("monotonic clock regression detected: approved_ns={approved_ns}, live_ns={live_ns}")]
    ClockRegression { approved_ns: u64, live_ns: u64 },

    #[error("observed envelope is stale: age_ns={age_ns} > max_age_ns={max_age_ns}")]
    StaleEnvelope { age_ns: u64, max_age_ns: u64 },
}

impl DriftError {
    /// Stable machine-readable error code for contract vectors and telemetry.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::SecureFieldFocused => "DRIFT_SECURE_FIELD",
            Self::ForegroundAppMismatch { .. } => "DRIFT_FOREGROUND_APP_MISMATCH",
            Self::WindowIdMismatch { .. } => "DRIFT_WINDOW_ID_MISMATCH",
            Self::FrameHashMismatch { .. } => "DRIFT_FRAME_HASH_MISMATCH",
            Self::FocusedAxMismatch { .. } => "DRIFT_FOCUSED_AX_MISMATCH",
            Self::ClockRegression { .. } => "DRIFT_CLOCK_REGRESSION",
            Self::StaleEnvelope { .. } => "DRIFT_STALE_ENVELOPE",
        }
    }
}

/// Top-level protocol validation and security invariant errors.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum ProtoError {
    #[error(
        "security red line violated: remote or non-hardware confirmation forbidden ({reason})"
    )]
    RemoteConfirmForbidden { reason: String },

    #[error(
        "projection invariant violated: window_sharing_none must be true to prevent self-excitation"
    )]
    WindowSharingNoneRequired,

    #[error("fail-closed privacy mask inconsistent: active mask requires video_blackout=true and audio_mute=true")]
    IncompletePrivacyMask,

    #[error("remote egress forbidden for privacy class {privacy_class:?}")]
    RemoteEgressForbidden { privacy_class: PrivacyClass },

    #[error("invalid sensory confidence {0}: must be finite and within 0.0..=1.0")]
    InvalidConfidence(f32),

    #[error(
        "invalid modality URI {0:?}: must be non-empty canonical sensory://<dimension>/<channel>"
    )]
    InvalidModalityUri(String),

    #[error("invalid spatial anchor: coordinates must be finite")]
    InvalidSpatialAnchor,

    #[error("invalid protocol version: expected {expected:?}, got {actual:?}")]
    InvalidProtocolVersion {
        expected: &'static str,
        actual: String,
    },

    #[error("required field {0:?} must not be empty")]
    EmptyField(&'static str),

    #[error("invalid JSON wire payload: {0}")]
    InvalidJson(String),

    #[error("duplicate JSON key {key:?} at {path}")]
    DuplicateJsonKey { key: String, path: String },

    #[error("explicit user consent required before submission")]
    ConsentRequired,

    #[error("unauthorized operation: {0}")]
    Unauthorized(String),

    #[error("invalid argument: {0}")]
    InvalidArgument(String),

    #[error("payload size {actual} bytes exceeds limit {max} bytes")]
    PayloadTooLarge { actual: usize, max: usize },

    #[error("redaction verification failed: {0}")]
    RedactionVerificationFailed(String),

    #[error("invalid hex encoding in field {field:?}: {reason}")]
    InvalidHex { field: &'static str, reason: String },

    #[error("SHA-256 checksum mismatch: expected={expected}, actual={actual}")]
    ChecksumMismatch { expected: String, actual: String },

    #[error("invalid chunk index {index} for total_chunks={total}")]
    InvalidChunkIndex { index: u32, total: u32 },

    #[error("invalid approval decision: {0}")]
    InvalidApprovalDecision(String),

    #[error(transparent)]
    Drift(#[from] DriftError),
}

impl ProtoError {
    /// Stable machine-readable error code for contract vectors and automated verification.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::RemoteConfirmForbidden { .. } => "REMOTE_CONFIRM_FORBIDDEN",
            Self::WindowSharingNoneRequired => "WINDOW_SHARING_NONE_REQUIRED",
            Self::IncompletePrivacyMask => "INCOMPLETE_PRIVACY_MASK",
            Self::RemoteEgressForbidden { .. } => "REMOTE_EGRESS_FORBIDDEN",
            Self::InvalidConfidence(_) => "INVALID_CONFIDENCE",
            Self::InvalidModalityUri(_) => "INVALID_MODALITY_URI",
            Self::InvalidSpatialAnchor => "INVALID_SPATIAL_ANCHOR",
            Self::InvalidProtocolVersion { .. } => "INVALID_PROTOCOL_VERSION",
            Self::EmptyField(_) => "EMPTY_FIELD",
            Self::InvalidJson(_) => "INVALID_JSON",
            Self::DuplicateJsonKey { .. } => "DUPLICATE_JSON_KEY",
            Self::ConsentRequired => "CONSENT_REQUIRED",
            Self::Unauthorized(_) => "UNAUTHORIZED",
            Self::InvalidArgument(_) => "INVALID_ARGUMENT",
            Self::PayloadTooLarge { .. } => "PAYLOAD_TOO_LARGE",
            Self::RedactionVerificationFailed(_) => "REDACTION_VERIFICATION_FAILED",
            Self::InvalidHex { .. } => "INVALID_HEX",
            Self::ChecksumMismatch { .. } => "CHECKSUM_MISMATCH",
            Self::InvalidChunkIndex { .. } => "INVALID_CHUNK_INDEX",
            Self::InvalidApprovalDecision(_) => "INVALID_APPROVAL_DECISION",
            Self::Drift(err) => err.code(),
        }
    }
}
