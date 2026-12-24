//! Error types for `sovereign-feedback-core`.

use thiserror::Error;

/// Unified error type for `sovereign.feedback.v1` sanitization, submission channels, and local RSI queue.
#[derive(Debug, Error)]
pub enum FeedbackError {
    #[error("required feedback field is empty: {0}")]
    EmptyField(&'static str),

    #[error("fail-closed redaction verification failed: {0}")]
    RedactionFailed(String),

    #[error("silent feedback submission is forbidden: explicit human confirmation is required")]
    SilentSubmissionForbidden,

    #[error("invalid sovereign app_id: {0:?}")]
    InvalidAppId(String),

    #[error("invalid destination path: {0}")]
    InvalidPath(String),

    #[error("insecure destination permissions or symlink rejected: {0}")]
    InsecurePermissions(String),

    #[error("serialization error: {0}")]
    Serialization(String),

    #[error("protocol error: {0}")]
    Proto(#[from] sovereign_proto::ProtoError),

    #[error("storage error: {0}")]
    Brain(#[from] sovereign_brain_core::BrainError),

    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
}
