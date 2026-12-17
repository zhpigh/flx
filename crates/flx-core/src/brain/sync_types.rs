//! Value types, HLC ordering, and encrypted key-slot envelope for `sovereign.brain.v1` sync.

use std::cmp::Ordering;

use constant_time_eq::constant_time_eq;
use serde_json::Value;

use super::guard::{validate_strict_brain_slug, validate_trimmed_non_empty};
use super::{BRAIN_KEY_SLOT_DOMAIN_PREFIX, BRAIN_SCHEMA_V1, BrainError};

pub const DEFAULT_BRAIN_MAX_CLOCK_DRIFT_MS: u64 = 60_000;
pub const MAX_BRAIN_DEVICES: usize = 64;
pub const MAX_BRAIN_SYNC_ENTRIES: usize = 512;
pub(crate) const MIN_KEY_SLOT_CIPHERTEXT_BYTES: usize = 16;
pub(crate) const KEY_SLOT_PREFIX: &str = "key_slot:";

/// Deterministic Hybrid Logical Clock timestamp aligned with `ori_crdt_sync::HlcTimestamp`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct BrainHlc {
    pub physical_ms: u64,
    pub logical: u32,
    pub device_id: String,
}

impl BrainHlc {
    pub fn new(physical_ms: u64, logical: u32, device_id: impl Into<String>) -> Self {
        Self {
            physical_ms,
            logical,
            device_id: device_id.into(),
        }
    }

    pub fn to_canonical_string(&self) -> String {
        format!("{}:{}:{}", self.physical_ms, self.logical, self.device_id)
    }
}

impl Ord for BrainHlc {
    fn cmp(&self, other: &Self) -> Ordering {
        self.physical_ms
            .cmp(&other.physical_ms)
            .then_with(|| self.logical.cmp(&other.logical))
            .then_with(|| self.device_id.cmp(&other.device_id))
    }
}

impl PartialOrd for BrainHlc {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Device trust class in the owner's personal neural mesh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrainDeviceKind {
    Primary,
    Wearable,
}

/// Registered device state tracked by `BrainSyncStore`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrainDeviceRecord {
    pub device_id: String,
    pub kind: BrainDeviceKind,
    pub parent_device_id: Option<String>,
    pub online: bool,
    pub revoked: bool,
    pub registered_epoch: u64,
    pub revoked_epoch: Option<u64>,
}

/// Ciphertext-only encrypted key-slot envelope with BLAKE3 domain-separated MAC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrainKeySlotEnvelope {
    pub key_epoch: u64,
    pub nonce: [u8; 12],
    pub ciphertext: Vec<u8>,
    pub blake3_mac: [u8; 32],
}

impl BrainKeySlotEnvelope {
    /// Compute deterministic domain-separated BLAKE3 MAC for an encrypted key slot.
    #[inline(never)]
    pub fn compute_mac(
        mac_key: &[u8; 32],
        owner_actor: &str,
        slot_key: &str,
        key_epoch: u64,
        nonce: &[u8; 12],
        ciphertext: &[u8],
    ) -> [u8; 32] {
        let mut h = blake3::Hasher::new_keyed(mac_key);
        h.update(BRAIN_KEY_SLOT_DOMAIN_PREFIX.as_bytes());
        h.update(BRAIN_SCHEMA_V1.as_bytes());
        h.update(&(owner_actor.len() as u32).to_be_bytes());
        h.update(owner_actor.as_bytes());
        h.update(&(slot_key.len() as u32).to_be_bytes());
        h.update(slot_key.as_bytes());
        h.update(&key_epoch.to_be_bytes());
        h.update(nonce);
        h.update(&(ciphertext.len() as u64).to_be_bytes());
        h.update(ciphertext);
        *h.finalize().as_bytes()
    }

    #[inline(never)]
    pub fn from_sealed(
        mac_key: &[u8; 32],
        owner_actor: &str,
        slot_key: &str,
        key_epoch: u64,
        nonce: [u8; 12],
        ciphertext: Vec<u8>,
    ) -> Result<Self, BrainError> {
        if ciphertext.len() < MIN_KEY_SLOT_CIPHERTEXT_BYTES {
            return Err(BrainError::KeySlotPlaintextForbidden);
        }
        let blake3_mac = Self::compute_mac(
            mac_key,
            owner_actor,
            slot_key,
            key_epoch,
            &nonce,
            &ciphertext,
        );
        Ok(Self {
            key_epoch,
            nonce,
            ciphertext,
            blake3_mac,
        })
    }

    #[inline(never)]
    pub fn verify(
        &self,
        mac_key: &[u8; 32],
        owner_actor: &str,
        slot_key: &str,
    ) -> Result<(), BrainError> {
        if self.ciphertext.len() < MIN_KEY_SLOT_CIPHERTEXT_BYTES {
            return Err(BrainError::KeySlotPlaintextForbidden);
        }
        let expected = Self::compute_mac(
            mac_key,
            owner_actor,
            slot_key,
            self.key_epoch,
            &self.nonce,
            &self.ciphertext,
        );
        if !constant_time_eq(&self.blake3_mac, &expected) {
            return Err(BrainError::KeySlotMacMismatch);
        }
        Ok(())
    }
}

/// Typed CRDT entry payload enforcing ciphertext-only invariant for `key_slot:*` entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrainSyncPayload {
    ConfigBundle { config_json: String },
    EncryptedKeySlot { envelope: BrainKeySlotEnvelope },
    Tombstone,
}

/// Entry-level LWW-Element-Set CRDT record for `sovereign.brain.v1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrainCrdtEntry {
    pub key: String,
    pub payload: BrainSyncPayload,
    pub hlc: BrainHlc,
    pub epoch: u64,
    pub deleted: bool,
}

pub(crate) fn is_key_slot_key(key: &str) -> bool {
    key.as_bytes()
        .get(..KEY_SLOT_PREFIX.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(KEY_SLOT_PREFIX.as_bytes()))
}

impl BrainCrdtEntry {
    pub fn validate(&self, mac_key: &[u8; 32], owner_actor: &str) -> Result<(), BrainError> {
        validate_trimmed_non_empty("key", &self.key, 128)?;
        validate_strict_brain_slug("device_id", &self.hlc.device_id)?;
        let is_key_slot = is_key_slot_key(&self.key);
        match (&self.payload, self.deleted) {
            (BrainSyncPayload::ConfigBundle { .. }, _) if is_key_slot => {
                Err(BrainError::KeySlotPlaintextForbidden)
            }
            (BrainSyncPayload::ConfigBundle { .. }, false) => Ok(()),
            (BrainSyncPayload::EncryptedKeySlot { envelope }, false) => {
                if envelope.key_epoch != self.epoch {
                    return Err(BrainError::StaleSyncEpoch {
                        provided: envelope.key_epoch,
                        current: self.epoch,
                    });
                }
                envelope.verify(mac_key, owner_actor, &self.key)
            }
            (BrainSyncPayload::Tombstone, true) => Ok(()),
            (BrainSyncPayload::Tombstone, false)
            | (BrainSyncPayload::ConfigBundle { .. }, true)
            | (BrainSyncPayload::EncryptedKeySlot { .. }, true) => {
                Err(BrainError::InvalidArgument("deleted"))
            }
        }
    }
}

/// Receipt emitted by one-click lost-device revocation (`brain.device.revoke`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceRevokeReceipt {
    pub device_id: String,
    pub new_epoch: u64,
    pub cascaded_wearables: Vec<String>,
    pub key_slots_to_rotate: Vec<String>,
    pub reason: String,
}

impl DeviceRevokeReceipt {
    #[inline(never)]
    pub fn to_json(&self) -> Value {
        crate::cjson!({
            "device_id": self.device_id,
            "new_epoch": self.new_epoch,
            "cascaded_wearables": self.cascaded_wearables,
            "key_slots_to_rotate": self.key_slots_to_rotate,
            "reason": self.reason,
        })
    }
}

/// Read-only status summary returned by `brain.sync.status`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrainSyncStatusView {
    pub schema_version: &'static str,
    pub owner_actor: String,
    pub owner_tag_hex: String,
    pub sync_epoch: u64,
    pub active_devices: usize,
    pub revoked_devices: usize,
    pub wearable_devices: usize,
    pub live_entries: usize,
    pub encrypted_key_slots: usize,
    pub revoked_device_ids: Vec<String>,
}

impl BrainSyncStatusView {
    #[inline(never)]
    pub fn to_json(&self) -> Value {
        crate::cjson!({
            "schema_version": self.schema_version,
            "owner_actor": self.owner_actor,
            "owner_tag_hex": self.owner_tag_hex,
            "sync_epoch": self.sync_epoch,
            "active_devices": self.active_devices,
            "revoked_devices": self.revoked_devices,
            "wearable_devices": self.wearable_devices,
            "live_entries": self.live_entries,
            "encrypted_key_slots": self.encrypted_key_slots,
            "revoked_device_ids": self.revoked_device_ids,
        })
    }
}
