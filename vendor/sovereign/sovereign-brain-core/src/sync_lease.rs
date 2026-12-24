//! Cross-device brain sync envelope (`sovereign.brain.sync.v1`) and zero-key capability lease
//! contract (`sovereign.brain.lease.v1`) aligned with `flx` Wave 46.
//!
//! Pure data structures, SHA-256 HMAC authentication, quota/revocation state machine, and
//! tier-aware redaction. Zero network/TLS dependencies — `flx` owns transport & tunnel encryption.

use crate::error::BrainError;
use crate::prefs::SovereignPrefs;
use crate::store::{
    constant_time_eq, decrypt_vault_blob, encrypt_vault_blob, fill_csprng, generate_lease_id,
    generate_share_code, hex_decode, hex_encode, hkdf_sha256_32, hmac_sha256, read_file_0600,
    resolve_sovereign_config_dir, write_atomic_0600, FileVault, ZeroizingKey,
};
use crate::types::{epoch_now_ms, BrainConfig, BrainKind, Capability, ExternalAgentGuardrail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sovereign_proto::{validate_no_duplicate_keys, MessageOrigin};
use std::collections::BTreeSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

/// Canonical schema for cross-device brain sync envelopes (`flx` Wave 46).
pub const BRAIN_SYNC_SCHEMA: &str = "sovereign.brain.sync.v1";

/// Canonical schema for zero-key capability leases (`flx` Wave 46).
pub const BRAIN_LEASE_SCHEMA: &str = "sovereign.brain.lease.v1";

/// Canonical schema for persisted `~/.config/sovereign/leases.json`.
pub const LEASE_REGISTRY_SCHEMA: &str = "sovereign.brain.leases.v1";

/// Canonical schema for cross-device 0-Token spinal habit & reflex sync bundles (`v1.2`).
pub const SPINAL_SYNC_SCHEMA: &str = "sovereign.spinal.sync.v1";

/// Domain separation label for HMAC-SHA256 signing of `sovereign.spinal.sync.v1` bundles.
pub const SPINAL_SYNC_HMAC_DOMAIN: &[u8] = b"sovereign.spinal.sync.v1.hmac";

/// Domain separation label for Encrypt-then-MAC opaque sync payloads sent over `flx.sock`.
pub const SPINAL_SYNC_ENC_DOMAIN: &[u8] = b"sovereign.spinal.sync.v1.opaque_enc";

/// Deterministic Last-Write-Wins (LWW) logical clock stamp:
/// `(lamport_ts, updated_at_ms, device_id)` total ordering.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LwwStamp {
    #[serde(default)]
    pub lamport_ts: u64,
    #[serde(default)]
    pub updated_at_ms: u64,
    #[serde(default)]
    pub device_id: String,
}

impl LwwStamp {
    pub fn new(lamport_ts: u64, updated_at_ms: u64, device_id: impl Into<String>) -> Self {
        Self {
            lamport_ts,
            updated_at_ms,
            device_id: device_id.into(),
        }
    }

    /// Returns `true` if `self` strictly wins over `other` under deterministic LWW tie-breaking:
    /// 1. Higher logical `lamport_ts`
    /// 2. Higher wall-clock `updated_at_ms`
    /// 3. Lexicographically higher `device_id`
    pub fn beats(&self, other: &Self) -> bool {
        (self.lamport_ts, self.updated_at_ms, self.device_id.as_str())
            > (
                other.lamport_ts,
                other.updated_at_ms,
                other.device_id.as_str(),
            )
    }

    /// Advances a local Lamport clock given an observed remote `lamport_ts`.
    pub fn advance_lamport(local: u64, remote: u64) -> u64 {
        local.max(remote).saturating_add(1)
    }
}

/// Derives a domain-separated 32-byte RAII [`ZeroizingKey`] from an explicit sync secret.
pub fn derive_sync_key(raw_key: &[u8], domain: &[u8]) -> Result<ZeroizingKey, BrainError> {
    if raw_key.is_empty() {
        return Err(BrainError::InvalidArgument(
            "sync signing/encryption key cannot be empty".to_string(),
        ));
    }
    Ok(hkdf_sha256_32(raw_key, b"sovereign.sync.v1.salt", domain))
}

/// Derives a domain-separated 32-byte RAII [`ZeroizingKey`] from the local device `.device.key`
/// without exposing raw key material to callers or logs.
pub fn derive_device_sync_key(
    config_dir: Option<&Path>,
    domain: &[u8],
    create_if_missing: bool,
) -> Result<ZeroizingKey, BrainError> {
    let dir = match config_dir {
        Some(d) => d.to_path_buf(),
        None => resolve_sovereign_config_dir()?,
    };
    let vault = FileVault::in_dir(&dir);
    vault
        .derive_domain_key(domain, create_if_missing)?
        .ok_or_else(|| BrainError::VaultTampered {
            reason: "device sync key missing for spinal sync".to_string(),
        })
}

/// Generates a 128-bit OS CSPRNG lowercase hex nonce (32 hex characters) for anti-replay sync bundles.
pub fn generate_sync_nonce_hex() -> Result<String, BrainError> {
    let mut raw = [0u8; 16];
    fill_csprng(&mut raw)?;
    Ok(hex_encode(&raw))
}

/// Computes a domain-separated hex HMAC-SHA256 authentication tag using a zeroizing derived key.
pub fn sign_sync_hmac_hex(
    raw_key: &[u8],
    domain: &[u8],
    payload: &[u8],
) -> Result<String, BrainError> {
    let derived = derive_sync_key(raw_key, domain)?;
    let tag = hmac_sha256(derived.as_bytes(), payload);
    Ok(hex_encode(&tag))
}

/// Constant-time HMAC-SHA256 verification for cross-device sync envelopes.
pub fn verify_sync_hmac_hex(raw_key: &[u8], domain: &[u8], payload: &[u8], tag_hex: &str) -> bool {
    let Ok(derived) = derive_sync_key(raw_key, domain) else {
        return false;
    };
    let Ok(stored) = hex_decode(tag_hex.trim()) else {
        return false;
    };
    if stored.len() != 32 {
        return false;
    }
    let expected = hmac_sha256(derived.as_bytes(), payload);
    constant_time_eq(&stored, &expected)
}

/// Encrypts a serialized sync bundle into an opaque Encrypt-then-MAC hex blob suitable for
/// zero-knowledge relay over `flx.sock` (`sync.send` / `sync.recv`).
pub fn encrypt_opaque_sync_payload(raw_key: &[u8], plaintext: &[u8]) -> Result<String, BrainError> {
    let enc_key = derive_sync_key(raw_key, SPINAL_SYNC_ENC_DOMAIN)?;
    let blob = encrypt_vault_blob(enc_key.as_bytes(), plaintext)?;
    Ok(hex_encode(&blob))
}

/// Authenticates (constant-time HMAC-SHA256) and decrypts an opaque hex sync payload received
/// from `flx.sock`.
pub fn decrypt_opaque_sync_payload(
    raw_key: &[u8],
    opaque_hex: &str,
) -> Result<Vec<u8>, BrainError> {
    let enc_key = derive_sync_key(raw_key, SPINAL_SYNC_ENC_DOMAIN)?;
    let blob = hex_decode(opaque_hex.trim()).map_err(|_| BrainError::VaultTampered {
        reason: "opaque sync payload is not valid hex".to_string(),
    })?;
    decrypt_vault_blob(enc_key.as_bytes(), &blob)
}

/// Returns `true` if `s` contains any local absolute filesystem path fragment.
pub fn contains_local_path_fragment_str(s: &str) -> bool {
    contains_local_path_fragment(s)
}

/// Maximum permitted size of `leases.json` (256 KiB).
pub const MAX_LEASES_FILE_BYTES: u64 = 256 * 1024;

/// Domain separation label for deriving the lease HMAC key from `.device.key`.
const LEASE_HMAC_DOMAIN: &[u8] = b"sovereign.brain.lease.v1.hmac";

/// Device synchronization & capability-borrowing trust tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceSyncTier {
    /// Primary owned device: encrypted metadata sync across owner's devices.
    PrimaryDevice,
    /// Wearable / companion device: zero-key capability borrowing, NEVER receives persistent API keys.
    WearableZeroKey,
    /// Third-party / guest Q&A sandbox: forced `ReadOnlyQa` with zero file/command permissions.
    ThirdPartySandbox,
}

impl DeviceSyncTier {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::PrimaryDevice => "primary_device",
            Self::WearableZeroKey => "wearable_zero_key",
            Self::ThirdPartySandbox => "third_party_sandbox",
        }
    }

    /// Only `PrimaryDevice` is permitted to synchronize full owner device metadata.
    /// `WearableZeroKey` and `ThirdPartySandbox` NEVER receive persistent API keys or local paths.
    pub const fn allows_persistent_keys(&self) -> bool {
        matches!(self, Self::PrimaryDevice)
    }

    pub const fn allows_local_paths(&self) -> bool {
        matches!(self, Self::PrimaryDevice)
    }

    /// Enforces mandatory guardrail floor for each device tier.
    /// `ThirdPartySandbox` is unconditionally locked to `ExternalAgentGuardrail::ReadOnlyQa`.
    pub const fn enforce_guardrail(
        &self,
        requested: ExternalAgentGuardrail,
    ) -> ExternalAgentGuardrail {
        match self {
            Self::ThirdPartySandbox => ExternalAgentGuardrail::ReadOnlyQa,
            Self::WearableZeroKey => match requested {
                ExternalAgentGuardrail::AuthorizedAuto => {
                    ExternalAgentGuardrail::LocalConfirmRequired
                }
                other => other,
            },
            Self::PrimaryDevice => requested,
        }
    }

    /// Capabilities allowed for a given device tier.
    pub fn allows_capability(&self, cap: Capability) -> bool {
        match self {
            Self::PrimaryDevice => true,
            Self::WearableZeroKey => matches!(
                cap,
                Capability::Chat | Capability::Fast | Capability::Realtime | Capability::Speech
            ),
            Self::ThirdPartySandbox => {
                matches!(
                    cap,
                    Capability::Chat | Capability::Fast | Capability::Speech
                )
            }
        }
    }
}

impl fmt::Display for DeviceSyncTier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for DeviceSyncTier {
    type Err = BrainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "primary" | "primary_device" | "primary-device" => Ok(Self::PrimaryDevice),
            "wearable" | "wearable_zero_key" | "wearable-zero-key" | "zero_key" => {
                Ok(Self::WearableZeroKey)
            }
            "sandbox" | "third_party_sandbox" | "third-party-sandbox" | "guest" => {
                Ok(Self::ThirdPartySandbox)
            }
            other => Err(BrainError::InvalidArgument(format!(
                "unknown device sync tier {other:?}; expected primary_device, wearable_zero_key, or third_party_sandbox"
            ))),
        }
    }
}

/// Zero-key capability lease granted by a primary device to a companion or guest sandbox.
///
/// Security invariants:
/// - Never carries any raw `api_key` or vault material.
/// - `guardrail.forbids_remote_confirm()` is unconditionally `true`.
/// - `ThirdPartySandbox` is locked to `ExternalAgentGuardrail::ReadOnlyQa` with read-only Q&A capabilities only.
/// - Protected by a SHA-256 HMAC tag covering all grant policy fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CapabilityLease {
    #[serde(default = "default_lease_schema")]
    pub schema: String,
    pub lease_id: String,
    pub issuer_device_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grantee_device_id: Option<String>,
    pub grantee_label: String,
    pub tier: DeviceSyncTier,
    pub allowed_capabilities: Vec<Capability>,
    pub max_requests: u64,
    #[serde(default)]
    pub used_requests: u64,
    pub max_cost_usd: f64,
    #[serde(default)]
    pub used_cost_usd: f64,
    pub issued_at_ms: u64,
    pub expires_at_ms: u64,
    #[serde(default)]
    pub revoked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_at_ms: Option<u64>,
    pub guardrail: ExternalAgentGuardrail,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share_code: Option<String>,
    pub hmac_tag: String,
}

fn default_lease_schema() -> String {
    BRAIN_LEASE_SCHEMA.to_string()
}

impl CapabilityLease {
    /// Protocol-level invariant: remote `confirm: true` is ALWAYS forbidden.
    pub const fn forbids_remote_confirm(&self) -> bool {
        self.guardrail.forbids_remote_confirm()
    }

    /// Canonical signing payload covering all immutable grant & policy fields.
    fn canonical_signing_bytes(&self) -> Vec<u8> {
        let mut caps: Vec<&'static str> = self
            .allowed_capabilities
            .iter()
            .map(Capability::as_str)
            .collect();
        caps.sort_unstable();
        caps.dedup();

        let grantee_dev = self.grantee_device_id.as_deref().unwrap_or("");
        let max_cost_bits = self.max_cost_usd.to_bits();
        let mut s = format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{:016x}|{}|{}|{}",
            self.schema,
            self.lease_id,
            self.issuer_device_id,
            grantee_dev,
            self.grantee_label,
            self.tier.as_str(),
            caps.join(","),
            self.max_requests,
            max_cost_bits,
            self.issued_at_ms,
            self.expires_at_ms,
            self.guardrail.as_str(),
        );
        if let Some(ref code) = self.share_code {
            s.push('|');
            s.push_str(code);
        }
        s.into_bytes()
    }

    /// Computes hex-encoded HMAC-SHA256 authentication tag over canonical lease fields.
    pub fn compute_hmac_tag(&self, signing_key: &[u8]) -> String {
        let payload = self.canonical_signing_bytes();
        let tag = hmac_sha256(signing_key, &payload);
        hex_encode(&tag)
    }

    /// Constant-time HMAC-SHA256 verification against `signing_key`.
    pub fn verify_signature(&self, signing_key: &[u8]) -> bool {
        let Ok(stored) = hex_decode(self.hmac_tag.trim()) else {
            return false;
        };
        if stored.len() != 32 {
            return false;
        }
        let payload = self.canonical_signing_bytes();
        let expected = hmac_sha256(signing_key, &payload);
        constant_time_eq(&stored, &expected)
    }

    /// Validates structural, tier, guardrail, and zero-key invariants.
    pub fn validate_invariants(&self) -> Result<(), BrainError> {
        if self.schema != BRAIN_LEASE_SCHEMA {
            return Err(BrainError::InvalidArgument(format!(
                "unsupported lease schema {:?}; expected {:?}",
                self.schema, BRAIN_LEASE_SCHEMA
            )));
        }
        if self.lease_id.trim().is_empty() || self.issuer_device_id.trim().is_empty() {
            return Err(BrainError::InvalidArgument(
                "lease_id and issuer_device_id cannot be empty".to_string(),
            ));
        }
        if self.grantee_label.trim().is_empty() {
            return Err(BrainError::InvalidArgument(
                "grantee_label cannot be empty".to_string(),
            ));
        }
        if !self.forbids_remote_confirm() {
            return Err(BrainError::RemoteConfirmForbidden {
                reason: "capability lease must unconditionally forbid remote confirm".to_string(),
            });
        }
        if self.expires_at_ms <= self.issued_at_ms {
            return Err(BrainError::InvalidArgument(
                "lease expires_at_ms must be strictly greater than issued_at_ms".to_string(),
            ));
        }
        if self.max_requests == 0 || !self.max_cost_usd.is_finite() || self.max_cost_usd < 0.0 {
            return Err(BrainError::InvalidArgument(
                "lease max_requests must be > 0 and max_cost_usd must be finite >= 0".to_string(),
            ));
        }
        if self.allowed_capabilities.is_empty() {
            return Err(BrainError::InvalidArgument(
                "lease must grant at least one capability".to_string(),
            ));
        }
        if self.tier == DeviceSyncTier::ThirdPartySandbox
            && self.guardrail != ExternalAgentGuardrail::ReadOnlyQa
        {
            return Err(BrainError::PrivacyBlocked {
                reason: "third_party_sandbox lease MUST enforce ReadOnlyQa guardrail".to_string(),
            });
        }
        if self.tier == DeviceSyncTier::WearableZeroKey
            && self.guardrail == ExternalAgentGuardrail::AuthorizedAuto
        {
            return Err(BrainError::PrivacyBlocked {
                reason: "wearable_zero_key lease cannot use authorized_auto guardrail".to_string(),
            });
        }
        for cap in &self.allowed_capabilities {
            if !self.tier.allows_capability(*cap) {
                return Err(BrainError::PrivacyBlocked {
                    reason: format!(
                        "capability {:?} is forbidden for device tier {:?}",
                        cap.as_str(),
                        self.tier.as_str()
                    ),
                });
            }
        }
        // Defense-in-depth: ensure grantee_label never smuggles a secret key or local path.
        if looks_like_secret_token(&self.grantee_label) {
            return Err(BrainError::PrivacyBlocked {
                reason: "lease metadata cannot contain secret-like tokens".to_string(),
            });
        }
        Ok(())
    }

    /// Returns `true` if the lease is not revoked and within `[issued_at_ms, expires_at_ms)`.
    pub fn is_active_at(&self, now_ms: u64) -> bool {
        !self.revoked && now_ms >= self.issued_at_ms && now_ms < self.expires_at_ms
    }

    pub fn remaining_requests(&self) -> u64 {
        self.max_requests.saturating_sub(self.used_requests)
    }
}

/// Redacted endpoint summary embedded inside [`SyncEnvelope`].
/// Structurally omits `api_key`, `vault_key_ref`, `binary_path`, and `config_dir_path`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncEndpointView {
    pub id: String,
    pub display_name: String,
    pub kind: BrainKind,
    pub provider: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_model_id: Option<String>,
    pub capabilities: Vec<Capability>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_guardrail: Option<ExternalAgentGuardrail>,
}

/// Cross-device brain sync envelope (`sovereign.brain.sync.v1`) with monotonic LWW revision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncEnvelope {
    #[serde(default = "default_sync_schema")]
    pub schema: String,
    pub revision: u64,
    pub source_device_id: String,
    pub target_tier: DeviceSyncTier,
    pub prefs_digest: String,
    pub brains_digest: String,
    pub exported_at_ms: u64,
    #[serde(default)]
    pub endpoints: Vec<SyncEndpointView>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefs: Option<SovereignPrefs>,
}

fn default_sync_schema() -> String {
    BRAIN_SYNC_SCHEMA.to_string()
}

fn sha256_hex_json<T: Serialize>(value: &T) -> String {
    let bytes = serde_json::to_vec(value).unwrap_or_default();
    hex_encode(&Sha256::digest(&bytes))
}

fn looks_like_secret_token(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    lower.contains("sk-")
        || lower.contains("aiza")
        || lower.contains("ghp_")
        || lower.contains("api_key")
        || lower.contains("secret_key")
        || lower.contains("bearer ")
}

fn contains_local_path_fragment(s: &str) -> bool {
    s.contains("/Users/")
        || s.contains("/home/")
        || s.contains("/Applications/")
        || s.contains("/Library/")
        || s.contains("/private/")
        || s.contains("/var/")
        || s.contains("/tmp/")
        || s.contains("/opt/")
        || s.contains("~/.")
        || s.contains("~/")
        || s.contains("C:\\")
}

fn scrub_display_label(raw: &str, fallback: &str) -> String {
    if contains_local_path_fragment(raw) || looks_like_secret_token(raw) {
        fallback.to_string()
    } else {
        raw.to_string()
    }
}

impl SyncEnvelope {
    /// Builds a `sovereign.brain.sync.v1` envelope from local `BrainConfig` and `SovereignPrefs`.
    /// Never includes raw API keys, vault references, or local filesystem paths.
    pub fn from_brain_and_prefs(
        source_device_id: impl Into<String>,
        brains: &BrainConfig,
        prefs: &SovereignPrefs,
        exported_at_ms: u64,
    ) -> Self {
        let endpoints: Vec<SyncEndpointView> = brains
            .endpoints
            .iter()
            .map(|ep| SyncEndpointView {
                id: ep.id.clone(),
                display_name: scrub_display_label(&ep.display_name, &ep.provider),
                kind: ep.kind,
                provider: ep.provider.clone(),
                enabled: ep.enabled,
                selected_model_id: ep.selected_model_id.clone(),
                capabilities: ep.capabilities.clone(),
                external_guardrail: ep.external_guardrail,
            })
            .collect();

        let prefs_digest = sha256_hex_json(prefs);
        let brains_digest = sha256_hex_json(&endpoints);

        Self {
            schema: BRAIN_SYNC_SCHEMA.to_string(),
            revision: brains.revision,
            source_device_id: source_device_id.into(),
            target_tier: DeviceSyncTier::PrimaryDevice,
            prefs_digest,
            brains_digest,
            exported_at_ms,
            endpoints,
            prefs: Some(prefs.clone()),
        }
    }

    /// Physically strips secrets, vault refs, local paths, and unauthorized capabilities before
    /// serialization for the target [`DeviceSyncTier`].
    pub fn redact_for_tier(&self, tier: &DeviceSyncTier) -> Self {
        let mut out = self.clone();
        out.target_tier = *tier;

        match tier {
            DeviceSyncTier::PrimaryDevice => {
                // Still strip any accidental secret or path tokens in labels.
                for ep in &mut out.endpoints {
                    ep.display_name = scrub_display_label(&ep.display_name, &ep.provider);
                }
            }
            DeviceSyncTier::WearableZeroKey => {
                // Zero-key companion: strip local-only binaries/paths and restrict capabilities.
                out.endpoints = self
                    .endpoints
                    .iter()
                    .filter(|ep| ep.enabled)
                    .filter_map(|ep| {
                        let caps: Vec<Capability> = ep
                            .capabilities
                            .iter()
                            .copied()
                            .filter(|c| tier.allows_capability(*c))
                            .collect();
                        if caps.is_empty() {
                            return None;
                        }
                        Some(SyncEndpointView {
                            id: format!("leased-{}", ep.provider),
                            display_name: scrub_display_label(&ep.display_name, &ep.provider),
                            kind: BrainKind::ExternalAgent,
                            provider: ep.provider.clone(),
                            enabled: true,
                            selected_model_id: ep
                                .selected_model_id
                                .as_deref()
                                .filter(|m| !contains_local_path_fragment(m))
                                .map(ToString::to_string),
                            capabilities: caps,
                            external_guardrail: Some(
                                tier.enforce_guardrail(
                                    ep.external_guardrail
                                        .unwrap_or(ExternalAgentGuardrail::ReadOnlyQa),
                                ),
                            ),
                        })
                    })
                    .collect();
            }
            DeviceSyncTier::ThirdPartySandbox => {
                // Third-party Q&A sandbox: zero owner endpoint names/paths, strictly ReadOnlyQa.
                out.prefs = None;
                out.prefs_digest = sha256_hex_json(&"redacted-sandbox");
                out.endpoints = vec![SyncEndpointView {
                    id: "sandbox-qa-proxy".to_string(),
                    display_name: "Sovereign Q&A Sandbox".to_string(),
                    kind: BrainKind::ExternalAgent,
                    provider: "sovereign-lease".to_string(),
                    enabled: true,
                    selected_model_id: None,
                    capabilities: vec![Capability::Chat, Capability::Fast],
                    external_guardrail: Some(ExternalAgentGuardrail::ReadOnlyQa),
                }];
            }
        }

        // Strip any path fragments from source_device_id on non-primary tiers.
        if !tier.allows_local_paths() && contains_local_path_fragment(&out.source_device_id) {
            out.source_device_id = format!(
                "dev-{}",
                &hex_encode(&Sha256::digest(out.source_device_id.as_bytes()))[..12]
            );
        }

        out.brains_digest = sha256_hex_json(&out.endpoints);
        out
    }

    /// Deterministic LWW conflict resolution: higher `revision` wins, then higher `exported_at_ms`,
    /// then lexicographically higher `source_device_id`.
    pub fn resolve_lww_conflict<'a>(
        local: &'a SyncEnvelope,
        remote: &'a SyncEnvelope,
    ) -> &'a SyncEnvelope {
        if remote.revision != local.revision {
            if remote.revision > local.revision {
                return remote;
            }
            return local;
        }
        if remote.exported_at_ms != local.exported_at_ms {
            if remote.exported_at_ms > local.exported_at_ms {
                return remote;
            }
            return local;
        }
        if remote.source_device_id > local.source_device_id {
            remote
        } else {
            local
        }
    }

    /// Defense-in-depth verification that serialized JSON leaks zero secrets and (for non-primary
    /// tiers) zero local absolute paths.
    pub fn verify_zero_leak(&self) -> Result<(), BrainError> {
        let wire = serde_json::to_string(self)?;
        let lower = wire.to_ascii_lowercase();
        for forbidden in [
            "\"api_key\"",
            "\"vault_key_ref\"",
            "\"secret_key\"",
            "\"binary_path\"",
            "\"config_dir_path\"",
            "sk-",
            "aiza",
            "ghp_",
        ] {
            if lower.contains(forbidden) {
                return Err(BrainError::PrivacyBlocked {
                    reason: format!("sync envelope leaked forbidden token {forbidden:?}"),
                });
            }
        }
        if !self.target_tier.allows_local_paths() && contains_local_path_fragment(&wire) {
            return Err(BrainError::PrivacyBlocked {
                reason: format!(
                    "sync envelope for tier {:?} leaked local filesystem path",
                    self.target_tier.as_str()
                ),
            });
        }
        Ok(())
    }
}

/// Request to issue a new signed [`CapabilityLease`].
#[derive(Debug, Clone)]
pub struct LeaseIssueRequest {
    pub lease_id: Option<String>,
    pub issuer_device_id: String,
    pub grantee_device_id: Option<String>,
    pub grantee_label: String,
    pub tier: DeviceSyncTier,
    pub allowed_capabilities: Vec<Capability>,
    pub max_requests: u64,
    pub max_cost_usd: f64,
    pub ttl_ms: u64,
    pub guardrail: ExternalAgentGuardrail,
    pub now_ms: u64,
}

/// Request to verify and consume one request against an active [`CapabilityLease`].
#[derive(Debug, Clone)]
pub struct LeaseVerifyRequest<'a> {
    pub lease_id: &'a str,
    pub capability: Capability,
    pub estimated_cost_usd: f64,
    pub now_ms: u64,
    pub privacy_local_only: bool,
    pub is_sensitive_context: bool,
    pub origin: MessageOrigin,
    pub raw_payload: Option<&'a str>,
}

/// Persistent document stored atomically with `0600` in `~/.config/sovereign/leases.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LeaseRegistryDoc {
    #[serde(default = "default_registry_schema")]
    pub schema: String,
    #[serde(default = "default_one")]
    pub revision: u64,
    #[serde(default)]
    pub trusted_devices: Vec<String>,
    #[serde(default)]
    pub leases: Vec<CapabilityLease>,
    #[serde(default = "epoch_now_ms")]
    pub updated_at_ms: u64,
}

fn default_registry_schema() -> String {
    LEASE_REGISTRY_SCHEMA.to_string()
}

fn default_one() -> u64 {
    1
}

impl Default for LeaseRegistryDoc {
    fn default() -> Self {
        Self {
            schema: LEASE_REGISTRY_SCHEMA.to_string(),
            revision: 1,
            trusted_devices: Vec::new(),
            leases: Vec::new(),
            updated_at_ms: epoch_now_ms(),
        }
    }
}

/// Aggregated share/sync lease summary for UI dashboards and CLI inspection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShareLeaseSummary {
    pub total: usize,
    pub active: usize,
    pub revoked: usize,
    pub expired: usize,
    pub trusted_devices: usize,
    pub leases: Vec<CapabilityLease>,
}

/// Local `0600` lease registry managing issuance, HMAC verification, quota consumption,
/// instant revocation, and trusted device removal (`~/.config/sovereign/leases.json`).
#[derive(Debug, Clone)]
pub struct LeaseRegistry {
    config_dir: Option<PathBuf>,
    leases_path: Option<PathBuf>,
    doc: LeaseRegistryDoc,
}

impl LeaseRegistry {
    /// Opens the default registry at `~/.config/sovereign/leases.json` (or `$SOVEREIGN_CONFIG_DIR`).
    pub fn open_default() -> Result<Self, BrainError> {
        let dir = resolve_sovereign_config_dir()?;
        Self::open_in_dir(dir)
    }

    /// Opens or initializes a lease registry inside `config_dir` (`0600` on save).
    pub fn open_in_dir(config_dir: PathBuf) -> Result<Self, BrainError> {
        let leases_path = config_dir.join("leases.json");
        let doc = if let Some(raw) = read_file_0600(&leases_path, MAX_LEASES_FILE_BYTES)? {
            let text = std::str::from_utf8(&raw).map_err(|_| {
                BrainError::InvalidArgument("leases.json is not valid UTF-8".to_string())
            })?;
            validate_no_duplicate_keys(text)?;
            serde_json::from_value::<LeaseRegistryDoc>(serde_json::from_str::<serde_json::Value>(
                text,
            )?)?
        } else {
            LeaseRegistryDoc::default()
        };
        Ok(Self {
            config_dir: Some(config_dir),
            leases_path: Some(leases_path),
            doc,
        })
    }

    /// Creates an isolated in-memory registry for unit testing.
    pub fn in_memory() -> Self {
        Self {
            config_dir: None,
            leases_path: None,
            doc: LeaseRegistryDoc::default(),
        }
    }

    pub fn leases_path(&self) -> Option<&Path> {
        self.leases_path.as_deref()
    }

    pub fn leases(&self) -> &[CapabilityLease] {
        &self.doc.leases
    }

    pub fn trusted_devices(&self) -> &[String] {
        &self.doc.trusted_devices
    }

    pub fn revision(&self) -> u64 {
        self.doc.revision
    }

    fn resolve_signing_key(
        &self,
        explicit_key: Option<&[u8]>,
        create_if_missing: bool,
    ) -> Result<ZeroizingKey, BrainError> {
        if let Some(k) = explicit_key {
            if k.is_empty() {
                return Err(BrainError::InvalidArgument(
                    "lease signing key cannot be empty".to_string(),
                ));
            }
            return Ok(ZeroizingKey(hmac_sha256(k, LEASE_HMAC_DOMAIN)));
        }
        let Some(ref dir) = self.config_dir else {
            return Err(BrainError::InvalidArgument(
                "in-memory LeaseRegistry requires an explicit signing_key".to_string(),
            ));
        };
        let vault = FileVault::in_dir(dir);
        let derived = vault
            .derive_domain_key(LEASE_HMAC_DOMAIN, create_if_missing)?
            .ok_or_else(|| BrainError::VaultTampered {
                reason: "device signing key missing for lease verification".to_string(),
            })?;
        Ok(derived)
    }

    fn persist_if_backed(&self) -> Result<(), BrainError> {
        if let Some(ref path) = self.leases_path {
            let val = serde_json::to_value(&self.doc)?;
            let bytes = serde_json::to_vec_pretty(&val)?;
            write_atomic_0600(path, &bytes)?;
        }
        Ok(())
    }

    /// Issues and signs a new [`CapabilityLease`], enforcing tier guardrails and persisting `0600`.
    pub fn issue_lease(
        &mut self,
        req: LeaseIssueRequest,
        explicit_signing_key: Option<&[u8]>,
    ) -> Result<CapabilityLease, BrainError> {
        if req.ttl_ms == 0 {
            return Err(BrainError::InvalidArgument(
                "lease ttl_ms must be > 0".to_string(),
            ));
        }
        let enforced_guardrail = req.tier.enforce_guardrail(req.guardrail);
        let mut caps_set = BTreeSet::new();
        for cap in req.allowed_capabilities {
            if !req.tier.allows_capability(cap) {
                return Err(BrainError::PrivacyBlocked {
                    reason: format!(
                        "capability {:?} is not permitted for device tier {:?}",
                        cap.as_str(),
                        req.tier.as_str()
                    ),
                });
            }
            caps_set.insert(cap);
        }
        let allowed_capabilities: Vec<Capability> = caps_set.into_iter().collect();

        let lease_id = match req.lease_id.filter(|id| !id.trim().is_empty()) {
            Some(explicit) => explicit,
            None => generate_lease_id()?,
        };
        let share_code = Some(generate_share_code()?);

        if self.doc.leases.iter().any(|l| l.lease_id == lease_id) {
            return Err(BrainError::InvalidArgument(format!(
                "duplicate lease_id {lease_id:?}"
            )));
        }

        let mut lease = CapabilityLease {
            schema: BRAIN_LEASE_SCHEMA.to_string(),
            lease_id,
            issuer_device_id: req.issuer_device_id,
            grantee_device_id: req.grantee_device_id.clone(),
            grantee_label: req.grantee_label,
            tier: req.tier,
            allowed_capabilities,
            max_requests: req.max_requests,
            used_requests: 0,
            max_cost_usd: req.max_cost_usd,
            used_cost_usd: 0.0,
            issued_at_ms: req.now_ms,
            expires_at_ms: req.now_ms.saturating_add(req.ttl_ms),
            revoked: false,
            revoked_at_ms: None,
            guardrail: enforced_guardrail,
            share_code,
            hmac_tag: String::new(),
        };
        lease.validate_invariants()?;

        let key = self.resolve_signing_key(explicit_signing_key, true)?;
        lease.hmac_tag = lease.compute_hmac_tag(key.as_bytes());
        drop(key);

        if let Some(dev_id) = req.grantee_device_id {
            if !dev_id.trim().is_empty() && !self.doc.trusted_devices.contains(&dev_id) {
                self.doc.trusted_devices.push(dev_id);
            }
        }
        self.doc.leases.push(lease.clone());
        self.doc.revision = self.doc.revision.saturating_add(1);
        self.doc.updated_at_ms = req.now_ms;
        self.persist_if_backed()?;
        Ok(lease)
    }

    /// Verifies signature, invariants, revocation, expiry, privacy, capability, and quota, then
    /// atomically consumes 1 request + `estimated_cost_usd`.
    pub fn verify_and_consume(
        &mut self,
        req: &LeaseVerifyRequest<'_>,
        explicit_signing_key: Option<&[u8]>,
    ) -> Result<CapabilityLease, BrainError> {
        let Some(idx) = self
            .doc
            .leases
            .iter()
            .position(|l| l.lease_id == req.lease_id)
        else {
            return Err(BrainError::EndpointNotFound(format!(
                "lease {}",
                req.lease_id
            )));
        };

        // 0. Reject non-finite or negative cost upfront (blocks NaN/Infinity quota bypass!).
        if !req.estimated_cost_usd.is_finite() || req.estimated_cost_usd < 0.0 {
            return Err(BrainError::InvalidArgument(format!(
                "estimated_cost_usd must be finite and >= 0.0, got {}",
                req.estimated_cost_usd
            )));
        }

        // 1. Validate remote payload against guardrail remote-confirm red line FIRST.
        let guardrail = self.doc.leases[idx].guardrail;
        if let Some(raw) = req.raw_payload {
            guardrail.validate_inbound_payload(req.origin, raw)?;
        }

        // 2. Verify HMAC-SHA256 signature in constant time (rejects ANY field tampering!).
        let key = self.resolve_signing_key(explicit_signing_key, false)?;
        let sig_ok = self.doc.leases[idx].verify_signature(key.as_bytes());
        drop(key);
        if !sig_ok {
            return Err(BrainError::VaultTampered {
                reason: format!("lease {:?} HMAC-SHA256 verification failed", req.lease_id),
            });
        }

        let lease = &mut self.doc.leases[idx];

        // 3. Re-validate structural & tier invariants.
        lease.validate_invariants()?;

        // 4. Instant revocation check.
        if lease.revoked {
            return Err(BrainError::PrivacyBlocked {
                reason: format!("lease {:?} has been revoked", lease.lease_id),
            });
        }

        // 5. Expiration check.
        if req.now_ms < lease.issued_at_ms || req.now_ms >= lease.expires_at_ms {
            return Err(BrainError::BudgetLimitReached {
                scope: "lease_expired".to_string(),
                reason: format!(
                    "lease {:?} expired at {} (now={})",
                    lease.lease_id, lease.expires_at_ms, req.now_ms
                ),
            });
        }

        // 6. Privacy tier check: sensitive context or strict local-only blocks third-party / wearable borrow.
        if (req.privacy_local_only || req.is_sensitive_context)
            && lease.tier != DeviceSyncTier::PrimaryDevice
        {
            return Err(BrainError::PrivacyBlocked {
                reason: format!(
                    "lease {:?} (tier={}) blocked under local_only/sensitive privacy context",
                    lease.lease_id,
                    lease.tier.as_str()
                ),
            });
        }

        // 7. Capability authorization check.
        if !lease.allowed_capabilities.contains(&req.capability)
            || !lease.tier.allows_capability(req.capability)
        {
            return Err(BrainError::PrivacyBlocked {
                reason: format!(
                    "lease {:?} does not permit capability {:?}",
                    lease.lease_id,
                    req.capability.as_str()
                ),
            });
        }

        // 8. Request & cost quota checks.
        if lease.used_requests >= lease.max_requests {
            return Err(BrainError::BudgetLimitReached {
                scope: "lease_requests".to_string(),
                reason: format!(
                    "lease {:?} exhausted request quota ({}/{})",
                    lease.lease_id, lease.used_requests, lease.max_requests
                ),
            });
        }
        let est = req.estimated_cost_usd;
        if lease.used_cost_usd + est > lease.max_cost_usd + 1e-9 {
            return Err(BrainError::BudgetLimitReached {
                scope: "lease_cost".to_string(),
                reason: format!(
                    "lease {:?} exceeded USD cap ({:.4} + {:.4} > {:.4})",
                    lease.lease_id, lease.used_cost_usd, est, lease.max_cost_usd
                ),
            });
        }

        // 9. Consume quota and persist atomically.
        lease.used_requests = lease.used_requests.saturating_add(1);
        lease.used_cost_usd += est;
        let updated = lease.clone();
        self.doc.revision = self.doc.revision.saturating_add(1);
        self.doc.updated_at_ms = req.now_ms;
        self.persist_if_backed()?;
        Ok(updated)
    }

    /// Immediately revokes a lease by ID and atomically persists `0600`.
    pub fn revoke_lease(
        &mut self,
        lease_id: &str,
        now_ms: u64,
    ) -> Result<CapabilityLease, BrainError> {
        let Some(lease) = self.doc.leases.iter_mut().find(|l| l.lease_id == lease_id) else {
            return Err(BrainError::EndpointNotFound(format!("lease {lease_id}")));
        };
        lease.revoked = true;
        lease.revoked_at_ms = Some(now_ms);
        let cloned = lease.clone();
        self.doc.revision = self.doc.revision.saturating_add(1);
        self.doc.updated_at_ms = now_ms;
        self.persist_if_backed()?;
        Ok(cloned)
    }

    /// Removes a trusted device and immediately revokes all leases granted to that device.
    /// Returns the number of leases revoked.
    pub fn remove_trusted_device(
        &mut self,
        device_id: &str,
        now_ms: u64,
    ) -> Result<usize, BrainError> {
        self.doc.trusted_devices.retain(|d| d != device_id);
        let mut revoked_count = 0usize;
        for lease in &mut self.doc.leases {
            if lease.grantee_device_id.as_deref() == Some(device_id) && !lease.revoked {
                lease.revoked = true;
                lease.revoked_at_ms = Some(now_ms);
                revoked_count += 1;
            }
        }
        self.doc.revision = self.doc.revision.saturating_add(1);
        self.doc.updated_at_ms = now_ms;
        self.persist_if_backed()?;
        Ok(revoked_count)
    }

    /// Produces a read-only summary of all active, revoked, and expired share leases at `now_ms`.
    pub fn summarize_leases(&self, now_ms: u64) -> ShareLeaseSummary {
        let mut active = 0usize;
        let mut revoked = 0usize;
        let mut expired = 0usize;
        for lease in &self.doc.leases {
            if lease.revoked {
                revoked += 1;
            } else if lease.is_active_at(now_ms) {
                active += 1;
            } else {
                expired += 1;
            }
        }
        ShareLeaseSummary {
            total: self.doc.leases.len(),
            active,
            revoked,
            expired,
            trusted_devices: self.doc.trusted_devices.len(),
            leases: self.doc.leases.clone(),
        }
    }

    /// Direct mutable handle for tests to verify tamper resistance.
    #[cfg(test)]
    pub(crate) fn leases_mut(&mut self) -> &mut Vec<CapabilityLease> {
        &mut self.doc.leases
    }
}

/// Convenience helper: opens `~/.config/sovereign/leases.json` (or `config_dir`) and issues a signed share lease.
pub fn issue_share_lease(
    config_dir: Option<&Path>,
    req: LeaseIssueRequest,
) -> Result<CapabilityLease, BrainError> {
    let mut reg = match config_dir {
        Some(dir) => LeaseRegistry::open_in_dir(dir.to_path_buf())?,
        None => LeaseRegistry::open_default()?,
    };
    reg.issue_lease(req, None)
}

/// Convenience helper: opens `~/.config/sovereign/leases.json` (or `config_dir`) and revokes `lease_id`.
pub fn revoke_share_lease(
    config_dir: Option<&Path>,
    lease_id: &str,
    now_ms: u64,
) -> Result<CapabilityLease, BrainError> {
    let mut reg = match config_dir {
        Some(dir) => LeaseRegistry::open_in_dir(dir.to_path_buf())?,
        None => LeaseRegistry::open_default()?,
    };
    reg.revoke_lease(lease_id, now_ms)
}

/// Convenience helper: summarizes all persisted share leases at `now_ms`.
pub fn summarize_share_leases(
    config_dir: Option<&Path>,
    now_ms: u64,
) -> Result<ShareLeaseSummary, BrainError> {
    let reg = match config_dir {
        Some(dir) => LeaseRegistry::open_in_dir(dir.to_path_buf())?,
        None => LeaseRegistry::open_default()?,
    };
    Ok(reg.summarize_leases(now_ms))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{AccountSlot, AccountSlotStatus, BrainEndpoint, NetworkRouteMode};
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    fn make_temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "sovereign-sync-lease-test-{label}-{}-{}",
            std::process::id(),
            epoch_now_ms()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        dir
    }

    #[test]
    fn three_tier_leases_hmac_expiry_quota_and_revocation() {
        let key = b"test-master-device-key-32bytes!!";
        let mut reg = LeaseRegistry::in_memory();
        let t0 = 1_700_000_000_000u64;

        // 1. ThirdPartySandbox forces ReadOnlyQa even if AuthorizedAuto was requested.
        let sandbox = reg
            .issue_lease(
                LeaseIssueRequest {
                    lease_id: Some("lease-guest-1".into()),
                    issuer_device_id: "mac-main".into(),
                    grantee_device_id: Some("guest-phone".into()),
                    grantee_label: "Guest Q&A".into(),
                    tier: DeviceSyncTier::ThirdPartySandbox,
                    allowed_capabilities: vec![Capability::Chat, Capability::Fast],
                    max_requests: 2,
                    max_cost_usd: 0.50,
                    ttl_ms: 60_000,
                    guardrail: ExternalAgentGuardrail::AuthorizedAuto,
                    now_ms: t0,
                },
                Some(key),
            )
            .unwrap();
        assert_eq!(sandbox.guardrail, ExternalAgentGuardrail::ReadOnlyQa);
        assert!(sandbox.forbids_remote_confirm());

        // 2. ThirdPartySandbox rejects VisionGui / Delegate capabilities.
        let bad_cap = reg.issue_lease(
            LeaseIssueRequest {
                lease_id: Some("lease-guest-bad".into()),
                issuer_device_id: "mac-main".into(),
                grantee_device_id: None,
                grantee_label: "Guest".into(),
                tier: DeviceSyncTier::ThirdPartySandbox,
                allowed_capabilities: vec![Capability::VisionGui],
                max_requests: 5,
                max_cost_usd: 1.0,
                ttl_ms: 60_000,
                guardrail: ExternalAgentGuardrail::ReadOnlyQa,
                now_ms: t0,
            },
            Some(key),
        );
        assert!(matches!(bad_cap, Err(BrainError::PrivacyBlocked { .. })));

        // 3. WearableZeroKey clamps AuthorizedAuto -> LocalConfirmRequired and allows Chat/Realtime.
        let watch = reg
            .issue_lease(
                LeaseIssueRequest {
                    lease_id: Some("lease-watch-1".into()),
                    issuer_device_id: "mac-main".into(),
                    grantee_device_id: Some("watch-ultra".into()),
                    grantee_label: "Apple Watch".into(),
                    tier: DeviceSyncTier::WearableZeroKey,
                    allowed_capabilities: vec![Capability::Chat, Capability::Realtime],
                    max_requests: 5,
                    max_cost_usd: 2.0,
                    ttl_ms: 120_000,
                    guardrail: ExternalAgentGuardrail::AuthorizedAuto,
                    now_ms: t0,
                },
                Some(key),
            )
            .unwrap();
        assert_eq!(
            watch.guardrail,
            ExternalAgentGuardrail::LocalConfirmRequired
        );
        assert!(watch.forbids_remote_confirm());

        // 4. PrimaryDevice lease allows full capabilities.
        let primary = reg
            .issue_lease(
                LeaseIssueRequest {
                    lease_id: Some("lease-macbook-2".into()),
                    issuer_device_id: "mac-main".into(),
                    grantee_device_id: Some("mac-travel".into()),
                    grantee_label: "MacBook Travel".into(),
                    tier: DeviceSyncTier::PrimaryDevice,
                    allowed_capabilities: vec![Capability::Chat, Capability::VisionGui],
                    max_requests: 10,
                    max_cost_usd: 5.0,
                    ttl_ms: 300_000,
                    guardrail: ExternalAgentGuardrail::LocalConfirmRequired,
                    now_ms: t0,
                },
                Some(key),
            )
            .unwrap();
        assert_eq!(primary.tier, DeviceSyncTier::PrimaryDevice);

        // 5. Remote confirm:true is hard-rejected on verify_and_consume.
        let remote_confirm = reg.verify_and_consume(
            &LeaseVerifyRequest {
                lease_id: "lease-guest-1",
                capability: Capability::Chat,
                estimated_cost_usd: 0.1,
                now_ms: t0 + 1000,
                privacy_local_only: false,
                is_sensitive_context: false,
                origin: MessageOrigin::RemotePeer,
                raw_payload: Some(r#"{"confirm":true}"#),
            },
            Some(key),
        );
        assert!(matches!(
            remote_confirm,
            Err(BrainError::RemoteConfirmForbidden { .. })
        ));

        // 6. Valid consumption succeeds until quota reached.
        let c1 = reg
            .verify_and_consume(
                &LeaseVerifyRequest {
                    lease_id: "lease-guest-1",
                    capability: Capability::Chat,
                    estimated_cost_usd: 0.20,
                    now_ms: t0 + 1000,
                    privacy_local_only: false,
                    is_sensitive_context: false,
                    origin: MessageOrigin::RemotePeer,
                    raw_payload: None,
                },
                Some(key),
            )
            .unwrap();
        assert_eq!(c1.used_requests, 1);

        let c2 = reg
            .verify_and_consume(
                &LeaseVerifyRequest {
                    lease_id: "lease-guest-1",
                    capability: Capability::Fast,
                    estimated_cost_usd: 0.20,
                    now_ms: t0 + 2000,
                    privacy_local_only: false,
                    is_sensitive_context: false,
                    origin: MessageOrigin::RemotePeer,
                    raw_payload: None,
                },
                Some(key),
            )
            .unwrap();
        assert_eq!(c2.used_requests, 2);

        // 7. 3rd request hits quota ceiling.
        let over_quota = reg.verify_and_consume(
            &LeaseVerifyRequest {
                lease_id: "lease-guest-1",
                capability: Capability::Chat,
                estimated_cost_usd: 0.05,
                now_ms: t0 + 3000,
                privacy_local_only: false,
                is_sensitive_context: false,
                origin: MessageOrigin::RemotePeer,
                raw_payload: None,
            },
            Some(key),
        );
        assert!(matches!(
            over_quota,
            Err(BrainError::BudgetLimitReached { .. })
        ));

        // 8. Expired lease is rejected.
        let expired = reg.verify_and_consume(
            &LeaseVerifyRequest {
                lease_id: "lease-watch-1",
                capability: Capability::Chat,
                estimated_cost_usd: 0.05,
                now_ms: t0 + 200_000,
                privacy_local_only: false,
                is_sensitive_context: false,
                origin: MessageOrigin::RemotePeer,
                raw_payload: None,
            },
            Some(key),
        );
        assert!(matches!(
            expired,
            Err(BrainError::BudgetLimitReached { .. })
        ));

        // 9. Privacy local-only blocks wearable borrow.
        let blocked_priv = reg.verify_and_consume(
            &LeaseVerifyRequest {
                lease_id: "lease-watch-1",
                capability: Capability::Chat,
                estimated_cost_usd: 0.05,
                now_ms: t0 + 1000,
                privacy_local_only: true,
                is_sensitive_context: false,
                origin: MessageOrigin::RemotePeer,
                raw_payload: None,
            },
            Some(key),
        );
        assert!(matches!(
            blocked_priv,
            Err(BrainError::PrivacyBlocked { .. })
        ));

        // 10. Instant revocation blocks subsequent requests immediately.
        reg.revoke_lease("lease-watch-1", t0 + 4000).unwrap();
        let after_revoke = reg.verify_and_consume(
            &LeaseVerifyRequest {
                lease_id: "lease-watch-1",
                capability: Capability::Chat,
                estimated_cost_usd: 0.05,
                now_ms: t0 + 5000,
                privacy_local_only: false,
                is_sensitive_context: false,
                origin: MessageOrigin::RemotePeer,
                raw_payload: None,
            },
            Some(key),
        );
        assert!(matches!(
            after_revoke,
            Err(BrainError::PrivacyBlocked { .. })
        ));

        // 11. Tampering with max_requests breaks HMAC verification!
        reg.leases_mut()
            .iter_mut()
            .find(|l| l.lease_id == "lease-macbook-2")
            .unwrap()
            .max_requests = 999_999;
        let tampered = reg.verify_and_consume(
            &LeaseVerifyRequest {
                lease_id: "lease-macbook-2",
                capability: Capability::Chat,
                estimated_cost_usd: 0.05,
                now_ms: t0 + 5000,
                privacy_local_only: false,
                is_sensitive_context: false,
                origin: MessageOrigin::RemotePeer,
                raw_payload: None,
            },
            Some(key),
        );
        assert!(matches!(tampered, Err(BrainError::VaultTampered { .. })));
    }

    #[test]
    fn sync_envelope_redacts_keys_and_paths_for_wearable_and_sandbox() {
        let mut cfg = BrainConfig::empty_cold_start();
        cfg.revision = 7;
        cfg.endpoints.push(BrainEndpoint {
            id: "local-claude".into(),
            display_name: "Claude at /Users/alice/.claude/bin/claude".into(),
            kind: BrainKind::LocalTool,
            provider: "claude".into(),
            brand_icon_id: Some("claude".into()),
            enabled: true,
            base_url: None,
            binary_path: Some("/Users/alice/.local/bin/claude".into()),
            selected_model_id: Some("/Users/alice/models/qwen.gguf".into()),
            models: Vec::new(),
            capabilities: vec![Capability::Chat, Capability::Local, Capability::VisionGui],
            account_slots: vec![AccountSlot {
                slot_id: "slot-1".into(),
                label: "Main".into(),
                config_dir_env: Some("CLAUDE_CONFIG_DIR".into()),
                config_dir_path: Some("/Users/alice/.claude".into()),
                vault_key_ref: Some("claude:slot-1".into()),
                status: AccountSlotStatus::Active,
                failure_count: 0,
                last_used_epoch_ms: None,
            }],
            network_route: NetworkRouteMode::FollowFlxSmart,
            external_guardrail: None,
            installed: true,
            logged_in: true,
        });
        let prefs = SovereignPrefs::default();

        let base = SyncEnvelope::from_brain_and_prefs(
            "/Users/alice/mac-studio",
            &cfg,
            &prefs,
            1_700_000_000_000,
        );

        let wearable = base.redact_for_tier(&DeviceSyncTier::WearableZeroKey);
        wearable.verify_zero_leak().unwrap();
        let w_json = serde_json::to_string(&wearable).unwrap();
        assert!(!w_json.contains("/Users/alice"));
        assert!(!w_json.contains("vault_key_ref"));
        assert!(!w_json.contains("api_key"));
        assert!(!w_json.contains("vision_gui"));

        let sandbox = base.redact_for_tier(&DeviceSyncTier::ThirdPartySandbox);
        sandbox.verify_zero_leak().unwrap();
        let s_json = serde_json::to_string(&sandbox).unwrap();
        assert!(!s_json.contains("/Users/alice"));
        assert!(!s_json.contains("claude"));
        assert_eq!(
            sandbox.endpoints[0].external_guardrail,
            Some(ExternalAgentGuardrail::ReadOnlyQa)
        );

        // LWW conflict resolution prefers higher revision.
        let mut newer = base.clone();
        newer.revision = 8;
        assert_eq!(
            SyncEnvelope::resolve_lww_conflict(&base, &newer).revision,
            8
        );
    }

    #[test]
    fn lease_registry_persists_0600_and_removes_trusted_device() {
        let dir = make_temp_dir("persist");
        let t0 = 1_700_000_100_000u64;
        {
            let mut reg = LeaseRegistry::open_in_dir(dir.clone()).unwrap();
            reg.issue_lease(
                LeaseIssueRequest {
                    lease_id: Some("lease-dev-a".into()),
                    issuer_device_id: "mac-main".into(),
                    grantee_device_id: Some("watch-1".into()),
                    grantee_label: "My Watch".into(),
                    tier: DeviceSyncTier::WearableZeroKey,
                    allowed_capabilities: vec![Capability::Chat],
                    max_requests: 5,
                    max_cost_usd: 1.0,
                    ttl_ms: 60_000,
                    guardrail: ExternalAgentGuardrail::ReadOnlyQa,
                    now_ms: t0,
                },
                None,
            )
            .unwrap();
        }

        let leases_file = dir.join("leases.json");
        let mode = fs::metadata(&leases_file).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode, 0o600);
        let raw = fs::read_to_string(&leases_file).unwrap();
        assert!(!raw.contains("api_key"));

        let mut reloaded = LeaseRegistry::open_in_dir(dir.clone()).unwrap();
        assert_eq!(reloaded.leases().len(), 1);
        assert_eq!(reloaded.trusted_devices(), &["watch-1".to_string()]);

        // Verify with derived device key succeeds.
        reloaded
            .verify_and_consume(
                &LeaseVerifyRequest {
                    lease_id: "lease-dev-a",
                    capability: Capability::Chat,
                    estimated_cost_usd: 0.1,
                    now_ms: t0 + 100,
                    privacy_local_only: false,
                    is_sensitive_context: false,
                    origin: MessageOrigin::RemotePeer,
                    raw_payload: None,
                },
                None,
            )
            .unwrap();

        let revoked = reloaded.remove_trusted_device("watch-1", t0 + 200).unwrap();
        assert_eq!(revoked, 1);
        assert!(reloaded.trusted_devices().is_empty());
        assert!(reloaded.leases()[0].revoked);

        let _ = fs::remove_dir_all(&dir);
    }
}
