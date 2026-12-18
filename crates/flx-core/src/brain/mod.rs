//! Wave 46 `sovereign.brain.v1` L1 cross-device neural-mesh foundation for `flx`.

pub mod guard;
pub mod lease;
pub mod lease_types;
mod lease_verify;
pub mod router;
mod router_tables;
pub mod sovereign_bridge;
pub mod sync;
mod sync_ops;
pub mod sync_types;
#[cfg(test)]
mod tests_wave47;

use std::fmt;

pub use guard::{
    MAX_BRAIN_ALLOWED_TARGETS, MAX_BRAIN_TARGET_LEN, UpstreamSecretSlot, validate_allowed_targets,
    validate_bot_target, validate_strict_brain_slug, validate_trimmed_non_empty,
};
pub use lease::BrainLeaseManager;
pub use lease_types::{
    BrainLeaseAuditEntry, BrainLeaseIssueOutcome, BrainLeaseKind, BrainLeaseRecord, BrainLeaseSpec,
    BrainLeaseToken, BrainLeaseVerifyOutcome, BrainLeaseVerifyRequest, BrainLeaseView,
    DEFAULT_BRAIN_RATE_LIMIT_PER_MIN, MAX_BRAIN_ALLOWED_MODELS, MAX_BRAIN_AUDIT_ENTRIES,
    MAX_BRAIN_LEASE_CALLS, MAX_BRAIN_LEASE_TTL_SECS, MAX_BRAIN_LEASES,
    MAX_BRAIN_RATE_LIMIT_PER_MIN, WearableRelayPlan,
};
pub use router::{
    BrainModelRouter, BrainProviderRegion, BrainRouteDecision, BrainRouteMode, BrainRouteQuery,
    BrainRouteTarget,
};
pub use sovereign_bridge::{
    BrainConfig as SovereignBrainConfig, BrainEndpoint as SovereignBrainEndpoint,
    BrainKind as SovereignBrainKind, BrainResolution as SovereignBrainResolution,
    BrainRouter as SovereignBrainRouter, BrainStore as SovereignBrainStore,
    BudgetLedger as SovereignBudgetLedger, BudgetPolicy as SovereignBudgetPolicy,
    Capability as SovereignBrainCapability, CloudPreset, CloudProtocol, FileVault, LocalScanReport,
    LocalScanner, ResolveRequest as SovereignResolveRequest, ScanOptions, SecretString,
    SecretVault, SharedBrainStatusSummary, SovereignBrainError, cloud_presets,
    ensure_dir_0700 as sovereign_ensure_dir_0700, epoch_now_ms as sovereign_epoch_now_ms,
    find_cloud_preset, is_loopback_url as sovereign_is_loopback_url, open_shared_brain_store,
    open_shared_brain_store_in, read_file_0600 as sovereign_read_file_0600,
    resolve_sovereign_config_dir, summarize_shared_brain_store, validate_safe_cloud_url,
    write_atomic_0600 as sovereign_write_atomic_0600,
};
pub use sync::BrainSyncStore;
pub use sync_types::{
    BrainCrdtEntry, BrainDeviceKind, BrainDeviceRecord, BrainHlc, BrainKeySlotEnvelope,
    BrainSyncPayload, BrainSyncStatusView, DEFAULT_BRAIN_MAX_CLOCK_DRIFT_MS, DeviceRevokeReceipt,
    MAX_BRAIN_DEVICES, MAX_BRAIN_SYNC_ENTRIES,
};

pub use sovereign_brain_core::BRAIN_CONFIG_SCHEMA as BRAIN_SCHEMA_V1;
pub const BRAIN_LEASE_VERIFIER_CTX: &str = "sovereign.brain.v1:lease_verifier";
pub const BRAIN_LEASE_FINGERPRINT_CTX: &str = "sovereign.brain.v1:lease_fingerprint";
pub const BRAIN_OWNER_TAG_CTX: &str = "sovereign.brain.v1:owner_tag";
pub const BRAIN_SYNC_MAC_PREFIX: &str = "sovereign.brain.v1:sync_mac:";
pub const BRAIN_KEY_SLOT_DOMAIN_PREFIX: &str = "sovereign.brain.v1:key_slot:";

/// Zero-drop machine-stable error enum for `sovereign.brain.v1` L1 operations.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BrainError {
    InvalidArgument(&'static str),
    HumanOnly(&'static str),
    DeviceNotFound,
    DeviceRevoked(u64),
    WearableParentUnavailable,
    WearableKeyInjectionForbidden,
    StaleSyncEpoch { provided: u64, current: u64 },
    ClockDriftExceeded,
    ClockRollbackDetected,
    KeySlotPlaintextForbidden,
    KeySlotMacMismatch,
    LeaseNotFound,
    InvalidLeaseToken,
    LeaseRevoked,
    LeaseExpired,
    LeaseQuotaExhausted,
    RateLimitExceeded,
    SandboxToolEscalationDenied,
    KeyExposureForbidden,
    ModelNotAllowed,
    BotTargetSsrfBlocked,
    BotTargetNotAllowed,
    CapacityExceeded(&'static str),
    RngFailure,
}

impl fmt::Debug for BrainError {
    #[inline(never)]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.error_code())
    }
}

impl fmt::Display for BrainError {
    #[inline(never)]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.error_code())
    }
}

impl std::error::Error for BrainError {}

impl BrainError {
    /// Machine-stable error code aligned with `contracts/sovereign-brain-vectors.json`.
    pub const fn error_code(self) -> &'static str {
        match self {
            Self::InvalidArgument(_) => "brain_invalid_argument",
            Self::HumanOnly(_) => "brain_human_only",
            Self::DeviceNotFound => "brain_device_not_found",
            Self::DeviceRevoked(_) => "brain_device_revoked",
            Self::WearableParentUnavailable => "brain_wearable_parent_unavailable",
            Self::WearableKeyInjectionForbidden => "brain_wearable_key_injection_forbidden",
            Self::StaleSyncEpoch { .. } => "brain_stale_sync_epoch",
            Self::ClockDriftExceeded => "brain_clock_drift_exceeded",
            Self::ClockRollbackDetected => "brain_clock_rollback_detected",
            Self::KeySlotPlaintextForbidden => "brain_key_slot_plaintext_forbidden",
            Self::KeySlotMacMismatch => "brain_key_slot_mac_mismatch",
            Self::LeaseNotFound => "brain_lease_not_found",
            Self::InvalidLeaseToken => "brain_invalid_lease_token",
            Self::LeaseRevoked => "brain_lease_revoked",
            Self::LeaseExpired => "brain_lease_expired",
            Self::LeaseQuotaExhausted => "brain_lease_quota_exhausted",
            Self::RateLimitExceeded => "brain_rate_limit_exceeded",
            Self::SandboxToolEscalationDenied => "brain_sandbox_tool_escalation_denied",
            Self::KeyExposureForbidden => "brain_key_exposure_forbidden",
            Self::ModelNotAllowed => "brain_model_not_allowed",
            Self::BotTargetSsrfBlocked => "brain_bot_target_ssrf_blocked",
            Self::BotTargetNotAllowed => "brain_bot_target_not_allowed",
            Self::CapacityExceeded(_) => "brain_capacity_exceeded",
            Self::RngFailure => "brain_rng_failure",
        }
    }
}

#[inline(never)]
pub(crate) fn hex_encode_32(bytes: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}
