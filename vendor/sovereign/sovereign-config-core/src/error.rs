use sovereign_brain_core::BrainError;
use thiserror::Error;

/// Unified error type for `sovereign-config-core` (`sovereign.dual-iceberg.v1`).
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("invalid app id {app:?}; expected one of: ori, emo, flx, mgo, sen, jvs")]
    InvalidAppId { app: String },

    #[error("cross-app write forbidden: app {owner} cannot write path {path}")]
    CrossAppWriteForbidden { owner: String, path: String },

    #[error("cross-app read forbidden: app {owner} cannot read private data of {target}")]
    CrossAppReadForbidden { owner: String, target: String },

    #[error("schema validation failed: {reason}")]
    SchemaValidation { reason: String },

    #[error("unknown capability key: {key}")]
    UnknownKey { key: String },

    #[error("config validation failed for {key}: {reason}")]
    ValidationFailed { key: String, reason: String },

    #[error("remote/AI self-confirmation forbidden for {risk} operation: {reason}")]
    RemoteConfirmForbidden { risk: String, reason: String },

    #[error("human local confirmation required for {risk} operation (ops_hash={ops_hash})")]
    ConfirmationRequired { risk: String, ops_hash: String },

    #[error("invalid or expired local confirmation token: {reason}")]
    InvalidConfirmToken { reason: String },

    #[error("audit log tampering forbidden: {reason}")]
    AuditTamperForbidden { reason: String },

    #[error("keybinding conflict for {chord}: {reason}")]
    KeybindingConflict { chord: String, reason: String },

    #[error("hot-apply failed and rolled back: {reason}")]
    ApplyFailed { reason: String },

    #[error("dead-man switch transaction not found: {tx_id}")]
    DeadManNotFound { tx_id: String },

    #[error("transaction not found: {tx_id}")]
    TxNotFound { tx_id: String },

    #[error("transaction {tx_id} is not reversible: {reason}")]
    TxNotReversible { tx_id: String, reason: String },

    #[error("skill not found: {name}")]
    SkillNotFound { name: String },

    #[error("invalid skill name {name:?}: {reason}")]
    InvalidSkillName { name: String, reason: String },

    #[error("action handler not registered for key: {key}")]
    ActionNotRegistered { key: String },

    #[error("action execution failed for {key}: {reason}")]
    ActionFailed { key: String, reason: String },

    #[error("storage error: {0}")]
    Storage(#[from] BrainError),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

impl ConfigError {
    /// Stable machine-readable error code for CLI, MCP, and audit logs.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::InvalidAppId { .. } => "INVALID_APP_ID",
            Self::CrossAppWriteForbidden { .. } => "CROSS_APP_WRITE_FORBIDDEN",
            Self::CrossAppReadForbidden { .. } => "CROSS_APP_READ_FORBIDDEN",
            Self::SchemaValidation { .. } => "SCHEMA_VALIDATION_FAILED",
            Self::UnknownKey { .. } => "UNKNOWN_CAPABILITY_KEY",
            Self::ValidationFailed { .. } => "CONFIG_VALIDATION_FAILED",
            Self::RemoteConfirmForbidden { .. } => "REMOTE_CONFIRM_FORBIDDEN",
            Self::ConfirmationRequired { .. } => "CONFIRMATION_REQUIRED",
            Self::InvalidConfirmToken { .. } => "INVALID_CONFIRM_TOKEN",
            Self::AuditTamperForbidden { .. } => "AUDIT_TAMPER_FORBIDDEN",
            Self::KeybindingConflict { .. } => "KEYBINDING_CONFLICT",
            Self::ApplyFailed { .. } => "APPLY_FAILED",
            Self::DeadManNotFound { .. } => "DEADMAN_TX_NOT_FOUND",
            Self::TxNotFound { .. } => "TX_NOT_FOUND",
            Self::TxNotReversible { .. } => "TX_NOT_REVERSIBLE",
            Self::SkillNotFound { .. } => "SKILL_NOT_FOUND",
            Self::InvalidSkillName { .. } => "INVALID_SKILL_NAME",
            Self::ActionNotRegistered { .. } => "ACTION_NOT_REGISTERED",
            Self::ActionFailed { .. } => "ACTION_FAILED",
            Self::Storage(_) => "STORAGE_ERROR",
            Self::Io(_) => "IO_ERROR",
            Self::Json(_) => "JSON_ERROR",
        }
    }
}
