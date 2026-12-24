//! Value types, zeroize-on-drop bearer tokens, and redacted views for `sovereign.brain.v1` leases.

use std::fmt;

use constant_time_eq::constant_time_eq;
use serde_json::Value;
use zeroize::Zeroize;

use super::{BRAIN_LEASE_FINGERPRINT_CTX, BRAIN_LEASE_VERIFIER_CTX, hex_encode_32};

pub const MAX_BRAIN_LEASES: usize = 256;
pub const MAX_BRAIN_LEASE_CALLS: u32 = 100_000;
pub const MAX_BRAIN_LEASE_TTL_SECS: u64 = 86_400;
pub const MAX_BRAIN_ALLOWED_MODELS: usize = 64;
pub const DEFAULT_BRAIN_RATE_LIMIT_PER_MIN: u32 = 60;
pub const MAX_BRAIN_RATE_LIMIT_PER_MIN: u32 = 1_000;
pub const MAX_BRAIN_AUDIT_ENTRIES: usize = 256;

/// Lease class controlling sandbox, zero-key, SSRF allowlist, and wearable relay invariants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrainLeaseKind {
    OwnDeviceProxy,
    PureInferenceSandbox,
    ZeroKeyApiProxy,
    PrivateBotBridge,
    WearableRelay,
}

impl BrainLeaseKind {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "own_device_proxy" => Some(Self::OwnDeviceProxy),
            "pure_inference_sandbox" => Some(Self::PureInferenceSandbox),
            "zero_key_api_proxy" => Some(Self::ZeroKeyApiProxy),
            "private_bot_bridge" => Some(Self::PrivateBotBridge),
            "wearable_relay" => Some(Self::WearableRelay),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OwnDeviceProxy => "own_device_proxy",
            Self::PureInferenceSandbox => "pure_inference_sandbox",
            Self::ZeroKeyApiProxy => "zero_key_api_proxy",
            Self::PrivateBotBridge => "private_bot_bridge",
            Self::WearableRelay => "wearable_relay",
        }
    }
}

/// Zeroize-on-drop bearer token returned once at lease issuance; `Debug` always redacts.
#[derive(Clone)]
pub struct BrainLeaseToken(String);

impl PartialEq for BrainLeaseToken {
    fn eq(&self, other: &Self) -> bool {
        constant_time_eq(self.0.as_bytes(), other.0.as_bytes())
    }
}

impl Eq for BrainLeaseToken {}

impl BrainLeaseToken {
    pub fn from_raw(raw: String) -> Self {
        Self(raw)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn derive_verifier(raw_token: &str) -> [u8; 32] {
        blake3::derive_key(BRAIN_LEASE_VERIFIER_CTX, raw_token.as_bytes())
    }

    pub fn derive_fingerprint_hex(raw_token: &str) -> String {
        let digest = blake3::derive_key(BRAIN_LEASE_FINGERPRINT_CTX, raw_token.as_bytes());
        hex_encode_32(&digest)
    }

    pub fn scrub(&mut self) -> bool {
        self.0.zeroize();
        self.0.as_bytes().iter().all(|&b| b == 0)
    }
}

impl fmt::Debug for BrainLeaseToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BrainLeaseToken([REDACTED])")
    }
}

impl Drop for BrainLeaseToken {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

/// Parameters for issuing a new `sovereign.brain.v1` ephemeral lease.
#[derive(Debug, Clone)]
pub struct BrainLeaseSpec {
    pub kind: BrainLeaseKind,
    pub subject_id: String,
    pub device_id: Option<String>,
    pub parent_device_id: Option<String>,
    pub allowed_models: Vec<String>,
    pub allowed_targets: Vec<String>,
    pub max_calls: u32,
    pub ttl_secs: u64,
    pub rate_limit_per_min: Option<u32>,
    pub pure_inference_no_tools: Option<bool>,
    pub api_slot_id: Option<String>,
    pub circle_id: Option<String>,
}

/// Internal lease record storing ONLY the BLAKE3 verifier (never raw bearer token).
#[derive(Clone)]
pub struct BrainLeaseRecord {
    pub lease_id: String,
    pub kind: BrainLeaseKind,
    pub subject_id: String,
    pub device_id: Option<String>,
    pub parent_device_id: Option<String>,
    pub circle_id: Option<String>,
    pub api_slot_id: Option<String>,
    pub allowed_models: Vec<String>,
    pub allowed_targets: Vec<String>,
    pub pure_inference_no_tools: bool,
    pub zero_key_only: bool,
    pub max_calls: u32,
    pub calls_used: u32,
    pub rate_limit_per_min: u32,
    pub(crate) rate_window_start_ms: u64,
    pub(crate) rate_window_count: u32,
    pub issued_at_ms: u64,
    pub expires_at_ms: u64,
    pub last_seen_ms: u64,
    pub issued_epoch: u64,
    pub revoked: bool,
    pub revoke_reason: Option<String>,
    pub token_fingerprint: String,
    pub(crate) token_verifier: [u8; 32],
}

impl fmt::Debug for BrainLeaseRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BrainLeaseRecord")
            .field("lease_id", &self.lease_id)
            .field("kind", &self.kind)
            .field("token_fingerprint", &self.token_fingerprint)
            .field("token_verifier", &"[REDACTED]")
            .field("revoked", &self.revoked)
            .finish()
    }
}

impl Drop for BrainLeaseRecord {
    fn drop(&mut self) {
        self.token_verifier.zeroize();
    }
}

/// Redacted public view of a lease (never exposes bearer token or verifier).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrainLeaseView {
    pub lease_id: String,
    pub kind: BrainLeaseKind,
    pub subject_id: String,
    pub device_id: Option<String>,
    pub parent_device_id: Option<String>,
    pub circle_id: Option<String>,
    pub api_slot_id: Option<String>,
    pub allowed_models: Vec<String>,
    pub allowed_targets: Vec<String>,
    pub pure_inference_no_tools: bool,
    pub zero_key_only: bool,
    pub max_calls: u32,
    pub calls_used: u32,
    pub remaining_calls: u32,
    pub rate_limit_per_min: u32,
    pub issued_at_ms: u64,
    pub expires_at_ms: u64,
    pub issued_epoch: u64,
    pub revoked: bool,
    pub token_fingerprint: String,
}

impl BrainLeaseView {
    #[inline(never)]
    pub fn to_json(&self) -> Value {
        crate::cjson!({
            "lease_id": self.lease_id,
            "kind": self.kind.as_str(),
            "subject_id": self.subject_id,
            "device_id": self.device_id,
            "parent_device_id": self.parent_device_id,
            "circle_id": self.circle_id,
            "api_slot_id": self.api_slot_id,
            "allowed_models": self.allowed_models,
            "allowed_targets": self.allowed_targets,
            "pure_inference_no_tools": self.pure_inference_no_tools,
            "zero_key_only": self.zero_key_only,
            "max_calls": self.max_calls,
            "calls_used": self.calls_used,
            "remaining_calls": self.remaining_calls,
            "rate_limit_per_min": self.rate_limit_per_min,
            "issued_at_ms": self.issued_at_ms,
            "expires_at_ms": self.expires_at_ms,
            "issued_epoch": self.issued_epoch,
            "revoked": self.revoked,
            "token_fingerprint": self.token_fingerprint,
        })
    }
}

impl BrainLeaseRecord {
    pub fn to_view(&self) -> BrainLeaseView {
        BrainLeaseView {
            lease_id: self.lease_id.clone(),
            kind: self.kind,
            subject_id: self.subject_id.clone(),
            device_id: self.device_id.clone(),
            parent_device_id: self.parent_device_id.clone(),
            circle_id: self.circle_id.clone(),
            api_slot_id: self.api_slot_id.clone(),
            allowed_models: self.allowed_models.clone(),
            allowed_targets: self.allowed_targets.clone(),
            pure_inference_no_tools: self.pure_inference_no_tools,
            zero_key_only: self.zero_key_only,
            max_calls: self.max_calls,
            calls_used: self.calls_used,
            remaining_calls: self.max_calls.saturating_sub(self.calls_used),
            rate_limit_per_min: self.rate_limit_per_min,
            issued_at_ms: self.issued_at_ms,
            expires_at_ms: self.expires_at_ms,
            issued_epoch: self.issued_epoch,
            revoked: self.revoked,
            token_fingerprint: self.token_fingerprint.clone(),
        }
    }
}

/// One-time return payload when issuing a lease.
#[derive(Debug)]
pub struct BrainLeaseIssueOutcome {
    pub lease: BrainLeaseView,
    pub token: BrainLeaseToken,
}

/// Runtime request verified against an active lease token.
#[derive(Debug, Clone, Default)]
pub struct BrainLeaseVerifyRequest {
    pub model: Option<String>,
    pub target_url: Option<String>,
    pub request_tools: bool,
    pub request_shell: bool,
    pub request_filesystem: bool,
    pub request_raw_key: bool,
    pub consume: bool,
}

/// Deterministic zero-key multi-hop relay plan for wearables (watchOS/Wear OS/HarmonyOS Watch).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WearableRelayPlan {
    pub wearable_device_id: String,
    pub parent_device_id: String,
    pub hops: Vec<String>,
    pub zero_key_enforced: bool,
    pub fallback_hop: String,
}

impl WearableRelayPlan {
    #[inline(never)]
    pub fn to_json(&self) -> Value {
        crate::cjson!({
            "wearable_device_id": self.wearable_device_id,
            "parent_device_id": self.parent_device_id,
            "hops": self.hops,
            "zero_key_enforced": self.zero_key_enforced,
            "fallback_hop": self.fallback_hop,
        })
    }
}

/// Successful verification outcome (never contains raw upstream secrets or bearer token).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrainLeaseVerifyOutcome {
    pub valid: bool,
    pub lease_id: String,
    pub kind: BrainLeaseKind,
    pub remaining_calls: u32,
    pub expires_at_ms: u64,
    pub pure_inference_no_tools: bool,
    pub zero_key_only: bool,
    pub canonical_bot_target: Option<String>,
    pub upstream_slot_id: Option<String>,
    pub wearable_relay: Option<WearableRelayPlan>,
}

impl BrainLeaseVerifyOutcome {
    #[inline(never)]
    pub fn to_json(&self) -> Value {
        let relay = self
            .wearable_relay
            .as_ref()
            .map_or(Value::Null, WearableRelayPlan::to_json);
        crate::cjson!({
            "valid": self.valid,
            "lease_id": self.lease_id,
            "kind": self.kind.as_str(),
            "remaining_calls": self.remaining_calls,
            "expires_at_ms": self.expires_at_ms,
            "pure_inference_no_tools": self.pure_inference_no_tools,
            "zero_key_only": self.zero_key_only,
            "canonical_bot_target": self.canonical_bot_target,
            "upstream_slot_id": self.upstream_slot_id,
            "wearable_relay": relay,
        })
    }
}

/// Bounded per-lease audit entry (never stores secrets or raw tokens).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrainLeaseAuditEntry {
    pub lease_id: String,
    pub action: &'static str,
    pub detail: String,
    pub at_ms: u64,
}
