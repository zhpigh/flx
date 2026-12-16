//! Zero-relay-plaintext E2EE entry-level CRDT sync channel for `ori` (Phase 1/4).
//!
//! Covers `ori`'s three sovereign namespaces (`clipboard_history`, `personal_lexicon`,
//! `sovereign_vault`) with LWW-Element-Set + Hybrid Logical Clock (HLC) conflict-free merge,
//! ChaCha20-Poly1305 AEAD + BLAKE3 keyed MAC + monotonic epoch anti-replay, `owner_actor`
//! tenant isolation, and 0ms human pause/revoke preemption over AI writes.

pub mod frame;
pub mod hlc;
pub mod store;
pub mod vault;

pub use frame::{
    ORI_FRAME_DOMAIN_PREFIX, ORI_MAC_DOMAIN_PREFIX, ORI_SYNC_SCHEMA_V1, OriSyncChannel,
    OriSyncFrame, OriSyncKey, OriSyncStats, derive_keyed_owner_tag, derive_owner_tag,
};
pub use hlc::{DEFAULT_MAX_CLOCK_DRIFT_MS, HlcClock, HlcTimestamp};
pub use store::{
    OriCrdtDelta, OriCrdtEntry, OriCrdtStore, OriEntryPayload, OriNamespace, OriStoreSnapshot,
    SyncActorRole,
};
pub use vault::{VaultCiphertext, VaultSecretBytes};

use thiserror::Error;

/// Maximum serialized plaintext delta size inside a single E2EE sync frame (1 MiB).
pub const MAX_ORI_SYNC_FRAME_BYTES: usize = 1024 * 1024;

/// Maximum entry key length in bytes.
pub const MAX_ORI_ENTRY_KEY_BYTES: usize = 256;

/// Stable error enum for `ori` CRDT sync operations.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum OriSyncError {
    #[error("invalid entry key: {0}")]
    InvalidEntryKey(String),
    #[error("invalid actor or owner identifier: {0}")]
    InvalidActor(String),
    #[error("sovereign_vault requires E2EE ciphertext payload; plaintext rejected")]
    VaultPlaintextForbidden,
    #[error("payload exceeds maximum size limit")]
    PayloadTooLarge,
    #[error("HLC physical clock drift exceeds allowed bound")]
    ClockDriftExceeded,
    #[error("AI sync writes are currently paused by human preemption")]
    HumanPaused,
    #[error("only a human actor may pause, resume, or preempt AI sync writes")]
    HumanPreemptionRequired,
    #[error("cross-tenant owner_actor mismatch")]
    CrossTenantViolation,
    #[error("frame MAC verification failed")]
    MacVerificationFailed,
    #[error("frame AEAD decryption failed")]
    AeadDecryptionFailed,
    #[error("frame encryption failed")]
    AeadEncryptionFailed,
    #[error("stale or rolled-back sync epoch")]
    StaleEpoch,
    #[error("replayed or duplicate sync sequence number")]
    ReplayDetected,
    #[error("malformed sync frame wire payload: {0}")]
    MalformedFrame(String),
    #[error("unsupported schema version: {0}")]
    UnsupportedSchema(String),
    #[error("CSPRNG failure")]
    RngFailure,
}

impl OriSyncError {
    /// Machine-stable error code aligned with `contracts/ori-crdt-sync-vectors.json`.
    pub const fn error_code(&self) -> &'static str {
        match self {
            Self::InvalidEntryKey(_) => "ori_sync_invalid_entry_key",
            Self::InvalidActor(_) => "ori_sync_invalid_actor",
            Self::VaultPlaintextForbidden => "ori_sync_vault_plaintext_forbidden",
            Self::PayloadTooLarge => "ori_sync_payload_too_large",
            Self::ClockDriftExceeded => "ori_sync_clock_drift_exceeded",
            Self::HumanPaused => "ori_sync_human_paused",
            Self::HumanPreemptionRequired => "ori_sync_human_preemption_required",
            Self::CrossTenantViolation => "ori_sync_cross_tenant_violation",
            Self::MacVerificationFailed => "ori_sync_mac_verification_failed",
            Self::AeadDecryptionFailed => "ori_sync_aead_decryption_failed",
            Self::AeadEncryptionFailed => "ori_sync_aead_encryption_failed",
            Self::StaleEpoch => "ori_sync_stale_epoch",
            Self::ReplayDetected => "ori_sync_replay_detected",
            Self::MalformedFrame(_) => "ori_sync_malformed_frame",
            Self::UnsupportedSchema(_) => "ori_sync_unsupported_schema",
            Self::RngFailure => "ori_sync_rng_failure",
        }
    }
}
