//! Entry-level LWW-Element-Set CRDT store for `ori` (`clipboard_history`, `personal_lexicon`,
//! `sovereign_vault`) with mandatory vault E2EE + `zeroize` scrubbing and 0ms human preemption.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::vault::VaultCiphertext;
use super::{HlcClock, HlcTimestamp, MAX_ORI_ENTRY_KEY_BYTES, OriSyncError};

/// Three sovereign namespaces synchronized for `ori` Phase 1/4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OriNamespace {
    ClipboardHistory,
    PersonalLexicon,
    SovereignVault,
}

impl OriNamespace {
    pub const ALL: [Self; 3] = [
        Self::ClipboardHistory,
        Self::PersonalLexicon,
        Self::SovereignVault,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ClipboardHistory => "clipboard_history",
            Self::PersonalLexicon => "personal_lexicon",
            Self::SovereignVault => "sovereign_vault",
        }
    }
}

/// Dual equal-rights actor role with human preemption authority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyncActorRole {
    Human,
    Ai,
}

/// Typed entry payload enforcing ciphertext-only invariant for `sovereign_vault`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OriEntryPayload {
    Utf8Text { value: String },
    VaultEncrypted { envelope: VaultCiphertext },
    Tombstone,
}

/// Entry-level LWW-Element-Set CRDT record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriCrdtEntry {
    pub namespace: OriNamespace,
    pub key: String,
    pub payload: OriEntryPayload,
    pub hlc: HlcTimestamp,
    pub actor_role: SyncActorRole,
    pub actor_id: String,
    pub deleted: bool,
    pub human_preempted: bool,
}

impl OriCrdtEntry {
    pub fn validate(&self) -> Result<(), OriSyncError> {
        if self.key.is_empty() || self.key.len() > MAX_ORI_ENTRY_KEY_BYTES {
            return Err(OriSyncError::InvalidEntryKey(
                "key must be 1..=256 bytes".into(),
            ));
        }
        if self.actor_id.trim().is_empty() {
            return Err(OriSyncError::InvalidActor(
                "actor_id cannot be empty".into(),
            ));
        }
        if self.human_preempted && self.actor_role != SyncActorRole::Human {
            return Err(OriSyncError::HumanPreemptionRequired);
        }
        match (self.namespace, &self.payload, self.deleted) {
            (OriNamespace::SovereignVault, OriEntryPayload::Utf8Text { .. }, _) => {
                Err(OriSyncError::VaultPlaintextForbidden)
            }
            (OriNamespace::SovereignVault, OriEntryPayload::VaultEncrypted { envelope }, false)
                if envelope.ciphertext.len() < 16 =>
            {
                Err(OriSyncError::VaultPlaintextForbidden)
            }
            (_, OriEntryPayload::Tombstone, false) => Err(OriSyncError::MalformedFrame(
                "tombstone payload must set deleted=true".into(),
            )),
            _ => Ok(()),
        }
    }
}

/// Batch of CRDT entries transmitted inside one E2EE `OriSyncFrame`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriCrdtDelta {
    pub owner_actor: String,
    pub entries: Vec<OriCrdtEntry>,
}

/// Read-only status snapshot of the local `OriCrdtStore`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriStoreSnapshot {
    pub owner_actor: String,
    pub ai_paused: bool,
    pub pause_generation: u64,
    pub live_entries: usize,
    pub tombstone_entries: usize,
    pub human_preemptions: u64,
}

/// LWW-Element-Set CRDT store with HLC ordering and 0ms human pause/revoke preemption.
#[derive(Debug, Clone)]
pub struct OriCrdtStore {
    owner_actor: String,
    clock: HlcClock,
    entries: BTreeMap<(OriNamespace, String), OriCrdtEntry>,
    ai_paused: bool,
    pause_generation: u64,
    human_preemptions: u64,
}

impl OriCrdtStore {
    pub fn new(
        owner_actor: impl Into<String>,
        node_id: impl Into<String>,
        initial_ms: u64,
    ) -> Result<Self, OriSyncError> {
        let owner_actor = owner_actor.into();
        if owner_actor.trim().is_empty() || owner_actor.len() > 128 {
            return Err(OriSyncError::InvalidActor(
                "owner_actor must be 1..=128 chars".into(),
            ));
        }
        Ok(Self {
            owner_actor,
            clock: HlcClock::new(node_id, initial_ms)?,
            entries: BTreeMap::new(),
            ai_paused: false,
            pause_generation: 0,
            human_preemptions: 0,
        })
    }

    pub fn owner_actor(&self) -> &str {
        &self.owner_actor
    }

    pub fn is_ai_paused(&self) -> bool {
        self.ai_paused
    }

    /// 0ms human preemption: immediately pause all AI writes while human writes stay active.
    pub fn pause_ai_sync(&mut self, role: SyncActorRole) -> Result<u64, OriSyncError> {
        if role != SyncActorRole::Human {
            return Err(OriSyncError::HumanPreemptionRequired);
        }
        self.ai_paused = true;
        self.pause_generation = self.pause_generation.saturating_add(1);
        self.human_preemptions = self.human_preemptions.saturating_add(1);
        Ok(self.pause_generation)
    }

    /// Resume AI writes under explicit human control.
    pub fn resume_ai_sync(&mut self, role: SyncActorRole) -> Result<(), OriSyncError> {
        if role != SyncActorRole::Human {
            return Err(OriSyncError::HumanPreemptionRequired);
        }
        self.ai_paused = false;
        Ok(())
    }

    /// Local entry upsert (clipboard, lexicon, or encrypted vault item).
    pub fn put(
        &mut self,
        namespace: OriNamespace,
        key: impl Into<String>,
        payload: OriEntryPayload,
        role: SyncActorRole,
        actor_id: impl Into<String>,
        now_ms: u64,
    ) -> Result<OriCrdtEntry, OriSyncError> {
        if role == SyncActorRole::Ai && self.ai_paused {
            return Err(OriSyncError::HumanPaused);
        }
        let deleted = matches!(payload, OriEntryPayload::Tombstone);
        let entry = OriCrdtEntry {
            namespace,
            key: key.into(),
            payload,
            hlc: self.clock.tick(now_ms),
            actor_role: role,
            actor_id: actor_id.into(),
            deleted,
            human_preempted: false,
        };
        entry.validate()?;
        self.merge_entry_internal(entry.clone());
        Ok(entry)
    }

    /// 0ms human revoke/tombstone of any entry (immediately preempts AI entries).
    pub fn revoke_entry(
        &mut self,
        namespace: OriNamespace,
        key: impl Into<String>,
        role: SyncActorRole,
        actor_id: impl Into<String>,
        now_ms: u64,
    ) -> Result<OriCrdtEntry, OriSyncError> {
        if role == SyncActorRole::Ai && self.ai_paused {
            return Err(OriSyncError::HumanPaused);
        }
        let is_human = role == SyncActorRole::Human;
        if is_human {
            self.human_preemptions = self.human_preemptions.saturating_add(1);
        }
        let entry = OriCrdtEntry {
            namespace,
            key: key.into(),
            payload: OriEntryPayload::Tombstone,
            hlc: self.clock.tick(now_ms),
            actor_role: role,
            actor_id: actor_id.into(),
            deleted: true,
            human_preempted: is_human,
        };
        entry.validate()?;
        self.merge_entry_internal(entry.clone());
        Ok(entry)
    }

    /// Merge a remote CRDT delta into the local LWW-Element-Set (commutative & idempotent).
    pub fn merge_delta(
        &mut self,
        delta: &OriCrdtDelta,
        now_ms: u64,
    ) -> Result<usize, OriSyncError> {
        if delta.owner_actor != self.owner_actor {
            return Err(OriSyncError::CrossTenantViolation);
        }
        let mut next_clock = self.clock.clone();
        for entry in &delta.entries {
            entry.validate()?;
            if entry.actor_role == SyncActorRole::Ai && self.ai_paused {
                return Err(OriSyncError::HumanPaused);
            }
            next_clock.observe(&entry.hlc, now_ms)?;
        }
        self.clock = next_clock;
        let mut applied = 0usize;
        for entry in &delta.entries {
            if self.merge_entry_internal(entry.clone()) {
                applied += 1;
            }
        }
        Ok(applied)
    }

    fn merge_entry_internal(&mut self, incoming: OriCrdtEntry) -> bool {
        let map_key = (incoming.namespace, incoming.key.clone());
        let replace = match self.entries.get(&map_key) {
            None => true,
            Some(existing) => incoming_wins(existing, &incoming),
        };
        if replace {
            self.entries.insert(map_key, incoming);
        }
        replace
    }

    pub fn get_live(&self, namespace: OriNamespace, key: &str) -> Option<&OriCrdtEntry> {
        self.entries
            .get(&(namespace, key.to_string()))
            .filter(|e| !e.deleted)
    }

    pub fn get_raw(&self, namespace: OriNamespace, key: &str) -> Option<&OriCrdtEntry> {
        self.entries.get(&(namespace, key.to_string()))
    }

    pub fn export_full_delta(&self) -> OriCrdtDelta {
        OriCrdtDelta {
            owner_actor: self.owner_actor.clone(),
            entries: self.entries.values().cloned().collect(),
        }
    }

    pub fn snapshot(&self) -> OriStoreSnapshot {
        let live_entries = self.entries.values().filter(|e| !e.deleted).count();
        let tombstone_entries = self.entries.len().saturating_sub(live_entries);
        OriStoreSnapshot {
            owner_actor: self.owner_actor.clone(),
            ai_paused: self.ai_paused,
            pause_generation: self.pause_generation,
            live_entries,
            tombstone_entries,
            human_preemptions: self.human_preemptions,
        }
    }
}

fn incoming_wins(existing: &OriCrdtEntry, incoming: &OriCrdtEntry) -> bool {
    // Human preemption invariant (commutative across merge order):
    // An AI entry can NEVER overwrite a human-preempted entry, even with a higher HLC;
    // only a subsequent Human write may supersede a human-preempted entry.
    if existing.human_preempted && incoming.actor_role == SyncActorRole::Ai {
        return false;
    }
    if incoming.human_preempted && existing.actor_role == SyncActorRole::Ai {
        return true;
    }
    match incoming.hlc.cmp(&existing.hlc) {
        Ordering::Greater => true,
        Ordering::Less => false,
        Ordering::Equal => {
            if incoming.human_preempted != existing.human_preempted {
                return incoming.human_preempted;
            }
            if incoming.actor_role != existing.actor_role {
                return incoming.actor_role == SyncActorRole::Human;
            }
            if incoming.deleted != existing.deleted {
                return incoming.deleted;
            }
            incoming.actor_id > existing.actor_id
        }
    }
}
