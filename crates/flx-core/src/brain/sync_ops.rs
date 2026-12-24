//! CRDT merge, pull filtering, and one-click lost-device revocation (with wearable cascade)
//! for `BrainSyncStore`.

use std::cmp::Ordering;

use crate::compact_sort;
use crate::safety::Actor;

use super::BrainError;
use super::guard::{validate_strict_brain_slug, validate_trimmed_non_empty};
use super::sync::BrainSyncStore;
use super::sync_types::{
    BrainCrdtEntry, BrainDeviceKind, BrainDeviceRecord, BrainSyncPayload,
    DEFAULT_BRAIN_MAX_CLOCK_DRIFT_MS, DeviceRevokeReceipt, MAX_BRAIN_DEVICES,
    MAX_BRAIN_SYNC_ENTRIES, is_key_slot_key,
};

impl BrainSyncStore {
    /// Upsert a local config bundle or encrypted key slot into the CRDT store.
    #[inline(never)]
    pub fn put_entry(
        &mut self,
        device_id: &str,
        key: impl Into<String>,
        payload: BrainSyncPayload,
        now_ms: u64,
    ) -> Result<BrainCrdtEntry, BrainError> {
        let is_wearable = self.require_active_device(device_id)?.kind == BrainDeviceKind::Wearable;
        let key = key.into();
        if is_wearable
            && (matches!(payload, BrainSyncPayload::EncryptedKeySlot { .. })
                || is_key_slot_key(&key))
        {
            return Err(BrainError::WearableKeyInjectionForbidden);
        }
        if !self.entries.iter().any(|e| e.key == key)
            && self.entries.len() >= MAX_BRAIN_SYNC_ENTRIES
        {
            return Err(BrainError::CapacityExceeded("sync_entries"));
        }
        let deleted = matches!(payload, BrainSyncPayload::Tombstone);
        let entry = BrainCrdtEntry {
            key,
            payload,
            hlc: self.tick_hlc(device_id, now_ms),
            epoch: self.sync_epoch,
            deleted,
        };
        entry.validate(&self.mac_key, &self.owner_actor)?;
        self.merge_one(entry.clone());
        Ok(entry)
    }

    /// Merge remote CRDT entries from `sender_device_id`; fail-closed on revoked device or stale epoch.
    #[inline(never)]
    pub fn merge_remote_entries(
        &mut self,
        sender_device_id: &str,
        sender_epoch: u64,
        incoming: &[BrainCrdtEntry],
        now_ms: u64,
    ) -> Result<usize, BrainError> {
        let sender_is_wearable =
            self.require_active_device(sender_device_id)?.kind == BrainDeviceKind::Wearable;
        if sender_epoch < self.sync_epoch {
            return Err(BrainError::StaleSyncEpoch {
                provided: sender_epoch,
                current: self.sync_epoch,
            });
        }
        let mut new_count = 0usize;
        for (idx, e) in incoming.iter().enumerate() {
            if e.epoch < self.sync_epoch {
                return Err(BrainError::StaleSyncEpoch {
                    provided: e.epoch,
                    current: self.sync_epoch,
                });
            }
            if e.hlc.physical_ms > now_ms.saturating_add(DEFAULT_BRAIN_MAX_CLOCK_DRIFT_MS) {
                return Err(BrainError::ClockDriftExceeded);
            }
            if self.is_device_revoked(&e.hlc.device_id) {
                return Err(BrainError::DeviceRevoked(self.sync_epoch));
            }
            let author_is_wearable = self
                .get_device(&e.hlc.device_id)
                .is_some_and(|d| d.kind == BrainDeviceKind::Wearable);
            if (sender_is_wearable || author_is_wearable)
                && (matches!(e.payload, BrainSyncPayload::EncryptedKeySlot { .. })
                    || is_key_slot_key(&e.key))
            {
                return Err(BrainError::WearableKeyInjectionForbidden);
            }
            if let BrainSyncPayload::EncryptedKeySlot { ref envelope } = e.payload {
                if envelope.key_epoch < self.sync_epoch {
                    return Err(BrainError::StaleSyncEpoch {
                        provided: envelope.key_epoch,
                        current: self.sync_epoch,
                    });
                }
                if envelope.key_epoch != e.epoch {
                    return Err(BrainError::StaleSyncEpoch {
                        provided: envelope.key_epoch,
                        current: e.epoch,
                    });
                }
            }
            e.validate(&self.mac_key, &self.owner_actor)?;
            let exists = self.entries.iter().any(|cur| cur.key == e.key)
                || incoming[..idx].iter().any(|prev| prev.key == e.key);
            if !exists {
                if self.entries.len() + new_count >= MAX_BRAIN_SYNC_ENTRIES {
                    return Err(BrainError::CapacityExceeded("sync_entries"));
                }
                new_count += 1;
            }
        }
        let mut applied = 0usize;
        for e in incoming {
            if e.hlc.physical_ms > self.last_physical_ms {
                self.last_physical_ms = e.hlc.physical_ms;
                self.last_logical = e.hlc.logical.saturating_add(1);
            }
            if self.merge_one(e.clone()) {
                applied += 1;
            }
        }
        Ok(applied)
    }

    /// Pull entries authorized for `device_id` (rejects revoked/stale; strips key slots for wearables).
    #[inline(never)]
    pub fn pull_for_device(
        &self,
        device_id: &str,
        device_epoch: u64,
    ) -> Result<Vec<BrainCrdtEntry>, BrainError> {
        let is_wearable = self.require_active_device(device_id)?.kind == BrainDeviceKind::Wearable;
        if device_epoch < self.sync_epoch {
            return Err(BrainError::StaleSyncEpoch {
                provided: device_epoch,
                current: self.sync_epoch,
            });
        }
        Ok(self
            .entries
            .iter()
            .filter(|e| {
                !(is_wearable && matches!(e.payload, BrainSyncPayload::EncryptedKeySlot { .. }))
            })
            .cloned()
            .collect())
    }

    /// One-click lost-device revocation: increments `sync_epoch`, revokes device, cascades
    /// revocation to child wearables, and returns encrypted key slots that should be rotated.
    #[inline(never)]
    pub fn revoke_device(
        &mut self,
        device_id: &str,
        reason: &str,
        actor: &Actor,
    ) -> Result<DeviceRevokeReceipt, BrainError> {
        if !actor.is_human() {
            return Err(BrainError::HumanOnly("brain.device.revoke"));
        }
        validate_strict_brain_slug("device_id", device_id)?;
        validate_trimmed_non_empty("reason", reason, 256)?;
        if self.get_device(device_id).is_none() {
            if self.devices.len() >= MAX_BRAIN_DEVICES {
                return Err(BrainError::CapacityExceeded("devices"));
            }
            self.devices.push(BrainDeviceRecord {
                device_id: device_id.to_string(),
                kind: BrainDeviceKind::Primary,
                parent_device_id: None,
                online: false,
                revoked: false,
                registered_epoch: self.sync_epoch,
                revoked_epoch: None,
            });
        }
        self.sync_epoch = self.sync_epoch.saturating_add(1);
        let new_epoch = self.sync_epoch;
        if let Some(dev) = self.get_device_mut(device_id) {
            dev.revoked = true;
            dev.online = false;
            dev.revoked_epoch = Some(new_epoch);
        }
        let mut cascaded_wearables = Vec::new();
        for d in &mut self.devices {
            if d.kind == BrainDeviceKind::Wearable
                && d.parent_device_id.as_deref() == Some(device_id)
                && !d.revoked
            {
                d.revoked = true;
                d.online = false;
                d.revoked_epoch = Some(new_epoch);
                cascaded_wearables.push(d.device_id.clone());
            }
        }
        compact_sort(&mut cascaded_wearables);
        let mut key_slots_to_rotate: Vec<String> = self
            .entries
            .iter()
            .filter(|e| {
                !e.deleted && matches!(e.payload, BrainSyncPayload::EncryptedKeySlot { .. })
            })
            .map(|e| e.key.clone())
            .collect();
        compact_sort(&mut key_slots_to_rotate);
        Ok(DeviceRevokeReceipt {
            device_id: device_id.to_string(),
            new_epoch,
            cascaded_wearables,
            key_slots_to_rotate,
            reason: reason.to_string(),
        })
    }

    pub(crate) fn merge_one(&mut self, incoming: BrainCrdtEntry) -> bool {
        if let Some(existing) = self.entries.iter_mut().find(|e| e.key == incoming.key) {
            let replace = match incoming.hlc.cmp(&existing.hlc) {
                Ordering::Greater => true,
                Ordering::Less => false,
                Ordering::Equal => incoming.deleted && !existing.deleted,
            };
            if replace {
                *existing = incoming;
            }
            replace
        } else {
            self.entries.push(incoming);
            true
        }
    }
}
