//! Capability 1: Own-device `sovereign.brain.v1` config & encrypted key-slot E2EE CRDT sync
//! store and device registry (compact `Vec`-backed to avoid `VecMap` monomorphization bloat).

use zeroize::Zeroize;

use crate::safety::Actor;

use super::guard::{validate_strict_brain_slug, validate_trimmed_non_empty};
use super::sync_types::{
    BrainCrdtEntry, BrainDeviceKind, BrainDeviceRecord, BrainHlc, BrainSyncPayload,
    BrainSyncStatusView, MAX_BRAIN_DEVICES,
};
use super::{
    BRAIN_OWNER_TAG_CTX, BRAIN_SCHEMA_V1, BRAIN_SYNC_MAC_PREFIX, BrainError, hex_encode_32,
};

/// LWW-Element-Set CRDT store & device revocation ledger for `sovereign.brain.v1`.
#[derive(Clone)]
pub struct BrainSyncStore {
    pub(crate) owner_actor: String,
    pub(crate) local_device_id: String,
    pub(crate) mac_key: [u8; 32],
    pub(crate) sync_epoch: u64,
    pub(crate) last_physical_ms: u64,
    pub(crate) last_logical: u32,
    pub(crate) devices: Vec<BrainDeviceRecord>,
    pub(crate) entries: Vec<BrainCrdtEntry>,
}

impl std::fmt::Debug for BrainSyncStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BrainSyncStore")
            .field("owner_actor", &self.owner_actor)
            .field("local_device_id", &self.local_device_id)
            .field("mac_key", &"[REDACTED]")
            .field("sync_epoch", &self.sync_epoch)
            .field("devices", &self.devices.len())
            .field("entries", &self.entries.len())
            .finish()
    }
}

impl Drop for BrainSyncStore {
    fn drop(&mut self) {
        self.mac_key.zeroize();
    }
}

impl BrainSyncStore {
    #[inline(never)]
    pub fn new(
        owner_actor: impl Into<String>,
        local_device_id: impl Into<String>,
        master_secret: &[u8; 32],
        initial_ms: u64,
    ) -> Result<Self, BrainError> {
        let owner_actor = owner_actor.into();
        let local_device_id = local_device_id.into();
        validate_trimmed_non_empty("owner_actor", &owner_actor, 128)?;
        validate_strict_brain_slug("local_device_id", &local_device_id)?;
        let mac_key = blake3::derive_key(BRAIN_SYNC_MAC_PREFIX, master_secret);
        let devices = vec![BrainDeviceRecord {
            device_id: local_device_id.clone(),
            kind: BrainDeviceKind::Primary,
            parent_device_id: None,
            online: true,
            revoked: false,
            registered_epoch: 1,
            revoked_epoch: None,
        }];
        Ok(Self {
            owner_actor,
            local_device_id,
            mac_key,
            sync_epoch: 1,
            last_physical_ms: initial_ms,
            last_logical: 0,
            devices,
            entries: Vec::new(),
        })
    }

    pub fn sync_epoch(&self) -> u64 {
        self.sync_epoch
    }
    pub fn owner_actor(&self) -> &str {
        &self.owner_actor
    }
    pub fn local_device_id(&self) -> &str {
        &self.local_device_id
    }
    pub fn mac_key(&self) -> &[u8; 32] {
        &self.mac_key
    }
    pub fn owner_tag(&self) -> [u8; 32] {
        blake3::derive_key(BRAIN_OWNER_TAG_CTX, self.owner_actor.as_bytes())
    }
    pub fn get_device(&self, device_id: &str) -> Option<&BrainDeviceRecord> {
        self.devices.iter().find(|d| d.device_id == device_id)
    }
    pub(crate) fn get_device_mut(&mut self, device_id: &str) -> Option<&mut BrainDeviceRecord> {
        self.devices.iter_mut().find(|d| d.device_id == device_id)
    }
    pub fn is_device_revoked(&self, device_id: &str) -> bool {
        self.get_device(device_id).is_some_and(|d| d.revoked)
    }
    pub fn get_live(&self, key: &str) -> Option<&BrainCrdtEntry> {
        self.entries.iter().find(|e| e.key == key && !e.deleted)
    }

    #[inline(never)]
    pub fn register_device(
        &mut self,
        device_id: &str,
        kind: BrainDeviceKind,
        parent_device_id: Option<&str>,
        actor: &Actor,
    ) -> Result<BrainDeviceRecord, BrainError> {
        if !actor.is_human() {
            return Err(BrainError::HumanOnly("device.register"));
        }
        validate_strict_brain_slug("device_id", device_id)?;
        if let Some(existing) = self.get_device(device_id)
            && existing.revoked
        {
            return Err(BrainError::DeviceRevoked(
                existing.revoked_epoch.unwrap_or(self.sync_epoch),
            ));
        }
        let parent = match (kind, parent_device_id) {
            (BrainDeviceKind::Wearable, Some(pid)) => {
                validate_strict_brain_slug("parent_device_id", pid)?;
                let p = self.get_device(pid).ok_or(BrainError::DeviceNotFound)?;
                if p.revoked || p.kind != BrainDeviceKind::Primary {
                    return Err(BrainError::WearableParentUnavailable);
                }
                Some(pid.to_string())
            }
            (BrainDeviceKind::Wearable, None) | (BrainDeviceKind::Primary, Some(_)) => {
                return Err(BrainError::InvalidArgument("parent_device_id"));
            }
            (BrainDeviceKind::Primary, None) => None,
        };
        let rec = BrainDeviceRecord {
            device_id: device_id.to_string(),
            kind,
            parent_device_id: parent,
            online: true,
            revoked: false,
            registered_epoch: self.sync_epoch,
            revoked_epoch: None,
        };
        if let Some(slot) = self.get_device_mut(device_id) {
            *slot = rec.clone();
        } else {
            if self.devices.len() >= MAX_BRAIN_DEVICES {
                return Err(BrainError::CapacityExceeded("devices"));
            }
            self.devices.push(rec.clone());
        }
        Ok(rec)
    }

    pub fn set_device_online(&mut self, device_id: &str, online: bool) -> Result<(), BrainError> {
        let ep = self.sync_epoch;
        let dev = self
            .get_device_mut(device_id)
            .ok_or(BrainError::DeviceNotFound)?;
        if dev.revoked {
            return Err(BrainError::DeviceRevoked(dev.revoked_epoch.unwrap_or(ep)));
        }
        dev.online = online;
        Ok(())
    }

    /// Ensure a wearable and its parent primary device are both active, non-revoked, and online.
    #[inline(never)]
    pub fn verify_wearable_parent_active(
        &self,
        wearable_id: &str,
        expected_parent_id: &str,
    ) -> Result<(), BrainError> {
        let w = self
            .get_device(wearable_id)
            .ok_or(BrainError::DeviceNotFound)?;
        if w.revoked {
            return Err(BrainError::DeviceRevoked(
                w.revoked_epoch.unwrap_or(self.sync_epoch),
            ));
        }
        if w.kind != BrainDeviceKind::Wearable
            || w.parent_device_id.as_deref() != Some(expected_parent_id)
        {
            return Err(BrainError::WearableParentUnavailable);
        }
        let p = self
            .get_device(expected_parent_id)
            .ok_or(BrainError::WearableParentUnavailable)?;
        if p.revoked {
            return Err(BrainError::DeviceRevoked(
                p.revoked_epoch.unwrap_or(self.sync_epoch),
            ));
        }
        if !p.online {
            return Err(BrainError::WearableParentUnavailable);
        }
        Ok(())
    }

    pub(crate) fn require_active_device(
        &self,
        device_id: &str,
    ) -> Result<&BrainDeviceRecord, BrainError> {
        let dev = self
            .get_device(device_id)
            .ok_or(BrainError::DeviceNotFound)?;
        if dev.revoked {
            return Err(BrainError::DeviceRevoked(
                dev.revoked_epoch.unwrap_or(self.sync_epoch),
            ));
        }
        Ok(dev)
    }

    pub(crate) fn tick_hlc(&mut self, device_id: &str, now_ms: u64) -> BrainHlc {
        if now_ms > self.last_physical_ms {
            self.last_physical_ms = now_ms;
            self.last_logical = 0;
        } else {
            self.last_logical = self.last_logical.saturating_add(1);
        }
        BrainHlc::new(self.last_physical_ms, self.last_logical, device_id)
    }

    pub fn status_view(&self) -> BrainSyncStatusView {
        let (mut active, mut revoked, mut wearables) = (0usize, 0usize, 0usize);
        let mut revoked_ids = Vec::new();
        for d in &self.devices {
            if d.revoked {
                revoked += 1;
                revoked_ids.push(d.device_id.clone());
            } else {
                active += 1;
            }
            if d.kind == BrainDeviceKind::Wearable {
                wearables += 1;
            }
        }
        let live_entries = self.entries.iter().filter(|e| !e.deleted).count();
        let encrypted_key_slots = self
            .entries
            .iter()
            .filter(|e| {
                !e.deleted && matches!(e.payload, BrainSyncPayload::EncryptedKeySlot { .. })
            })
            .count();
        BrainSyncStatusView {
            schema_version: BRAIN_SCHEMA_V1,
            owner_actor: self.owner_actor.clone(),
            owner_tag_hex: hex_encode_32(&self.owner_tag()),
            sync_epoch: self.sync_epoch,
            active_devices: active,
            revoked_devices: revoked,
            wearable_devices: wearables,
            live_entries,
            encrypted_key_slots,
            revoked_device_ids: revoked_ids,
        }
    }
}
