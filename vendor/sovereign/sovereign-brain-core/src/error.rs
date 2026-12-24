use sovereign_proto::ProtoError;
use thiserror::Error;

/// Error type for `sovereign-brain-core` (`sovereign.brain.v1`).
#[derive(Debug, Error)]
pub enum BrainError {
    #[error("protocol invariant violated: {0}")]
    Proto(#[from] ProtoError),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON serialization/parsing error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("insecure permissions on {path}: mode={mode:#o}, owner_uid={owner_uid}, expected_uid={expected_uid}")]
    InsecurePermissions {
        path: String,
        mode: u32,
        owner_uid: u32,
        expected_uid: u32,
    },

    #[error("file {path} exceeds maximum allowed size ({size} > {max} bytes)")]
    FileTooLarge { path: String, size: u64, max: u64 },

    #[error(
        "encrypted vault integrity verification failed (tampered or wrong device key): {reason}"
    )]
    VaultTampered { reason: String },

    #[error("invalid argument: {0}")]
    InvalidArgument(String),

    #[error("insecure endpoint URL rejected: {reason}")]
    InsecureUrl { reason: String },

    #[error("changing base_url requires providing a new API key (silent reuse of old vault key is forbidden): {reason}")]
    BaseUrlKeyRebindRequired { reason: String },

    #[error("local-only privacy boundary violated: {reason}")]
    LocalOnlyEgressForbidden { reason: String },

    #[error("fail-closed privacy guard blocked cloud/external endpoint: {reason}")]
    PrivacyBlocked { reason: String },

    #[error("E-Stop latched; all AI brain resolution is blocked")]
    EStopLocked,

    #[error("remote confirmation is forbidden by protocol invariant: {reason}")]
    RemoteConfirmForbidden { reason: String },

    #[error("budget hard cap reached ({scope}): {reason}")]
    BudgetLimitReached { scope: String, reason: String },

    #[error("no capable brain endpoint available: {reason}")]
    NoCapableEndpoint { reason: String },

    #[error("endpoint not found: {0}")]
    EndpointNotFound(String),

    #[error("upstream provider request failed: {reason}")]
    UpstreamError { reason: String },
}

impl BrainError {
    /// Stable machine-readable error code for CLI JSON / MCP / cross-app interop.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Proto(e) => e.code(),
            Self::Io(_) => "IO_ERROR",
            Self::Json(_) => "JSON_ERROR",
            Self::InsecurePermissions { .. } => "INSECURE_PERMISSIONS",
            Self::FileTooLarge { .. } => "FILE_TOO_LARGE",
            Self::VaultTampered { .. } => "VAULT_TAMPERED",
            Self::InvalidArgument(_) => "INVALID_ARGUMENT",
            Self::InsecureUrl { .. } => "INSECURE_URL",
            Self::BaseUrlKeyRebindRequired { .. } => "BASE_URL_KEY_REBIND_REQUIRED",
            Self::LocalOnlyEgressForbidden { .. } => "LOCAL_ONLY_EGRESS_FORBIDDEN",
            Self::PrivacyBlocked { .. } => "PRIVACY_BLOCKED",
            Self::EStopLocked => "ESTOP_LOCKED",
            Self::RemoteConfirmForbidden { .. } => "REMOTE_CONFIRM_FORBIDDEN",
            Self::BudgetLimitReached { .. } => "BUDGET_LIMIT_REACHED",
            Self::NoCapableEndpoint { .. } => "NO_CAPABLE_ENDPOINT",
            Self::EndpointNotFound(_) => "ENDPOINT_NOT_FOUND",
            Self::UpstreamError { .. } => "UPSTREAM_ERROR",
        }
    }
}
