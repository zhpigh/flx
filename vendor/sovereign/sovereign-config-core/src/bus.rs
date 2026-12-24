//! Lock-free-read snapshot bus, 4-tier hot apply, two-phase rollback, 15s Dead-Man's Switch,
//! 5s AI Undo Toast, restart-persistent `ttl_sec`, Time Machine `restore_to`, and redacted
//! snapshot export/import (`sovereign.dual-iceberg.v1` §4.1–§4.3, §4.8, §4.9).

use crate::audit::{
    is_sensitive_key_name, redact_config_map, redact_sensitive_value, redact_text_secrets,
    AuditEntry, AuditLog, AuditStatus,
};
use crate::confirm::{
    build_preview_batch, canonical_action_hash, canonical_ops_hash, Actor, ActorKind, ConfigOp,
    ConfirmGate, PreviewBatch,
};
use crate::error::ConfigError;
use crate::schema::{ApplyMode, CapabilityKind, ConfigSchema, RiskLevel};
use crate::scope::{AppId, AppScope};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sovereign_brain_core::{
    epoch_now_ms, fill_csprng, quarantine_corrupt_file_0600, MAX_APP_CONFIG_FILE_BYTES,
    SOVEREIGN_APP_CONFIG_SCHEMA,
};
use sovereign_proto::{validate_no_duplicate_keys, REDACTED_MARKER};
use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Instant;

/// Maximum permitted size for `apps/<app>/ttl.json` (128 KiB).
pub const MAX_TTL_FILE_BYTES: u64 = 128 * 1024;

/// Default AI low-risk undo toast window (5 seconds).
pub const UNDO_TOAST_TTL_MS: u64 = 5_000;

/// Schema identifier for `apps/<app>/ttl.json`.
pub const TTL_STORE_SCHEMA: &str = "sovereign.dual-iceberg.ttl.v1";

/// Schema identifier for exported redacted config snapshots.
pub const SNAPSHOT_EXPORT_SCHEMA: &str = "sovereign.dual-iceberg.snapshot.v1";

/// Canonical content hash binding a local confirmation token to a `tx.undo` revert.
pub fn undo_tx_ops_hash(app: AppId, tx_id: &str, revert_ops: &[ConfigOp]) -> String {
    canonical_action_hash(
        app,
        "tx.undo",
        &json!({
            "tx_id": tx_id,
            "revert_ops": revert_ops,
        }),
    )
}

/// Canonical content hash binding a local confirmation token to a `tx.restore_to` Time Machine revert.
pub fn restore_to_ops_hash(app: AppId, target_tx_id: &str, revert_ops: &[ConfigOp]) -> String {
    canonical_action_hash(
        app,
        "tx.restore_to",
        &json!({
            "target_tx_id": target_tx_id,
            "revert_ops": revert_ops,
        }),
    )
}

/// Metadata stored alongside each deviation from schema default (powers L2 "Customized" UI).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverrideMeta {
    pub value: Value,
    pub updated_by: String,
    pub reason: String,
    pub updated_at_ms: u64,
    pub tx_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct StoredOverrideMeta {
    pub updated_by: String,
    pub reason: String,
    pub updated_at_ms: u64,
    pub tx_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct ConfigFileDoc {
    schema: String,
    app: AppId,
    updated_at_ms: u64,
    #[serde(default)]
    values: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    meta: BTreeMap<String, StoredOverrideMeta>,
}

/// Immutable point-in-time snapshot of an app's effective configuration & deviations.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigSnapshot {
    pub version: u64,
    pub app: AppId,
    /// Complete effective values (schema defaults merged with active overrides).
    pub effective: BTreeMap<String, Value>,
    /// Strictly deviation-only items (empty when every value equals schema default).
    pub overrides: BTreeMap<String, OverrideMeta>,
}

impl ConfigSnapshot {
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.effective.get(key)
    }

    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.effective.get(key).and_then(Value::as_str)
    }

    pub fn get_bool(&self, key: &str) -> Option<bool> {
        self.effective.get(key).and_then(Value::as_bool)
    }

    pub fn is_modified(&self, key: &str) -> bool {
        self.overrides.contains_key(key)
    }
}

/// Pure-std ultra-fast (`< 1 µs`) snapshot cell backed by `RwLock<Arc<ConfigSnapshot>>` + `AtomicU64`.
#[derive(Debug)]
pub struct SnapshotCell {
    inner: RwLock<Arc<ConfigSnapshot>>,
    version: AtomicU64,
}

impl SnapshotCell {
    pub fn new(initial: ConfigSnapshot) -> Self {
        let ver = initial.version;
        Self {
            inner: RwLock::new(Arc::new(initial)),
            version: AtomicU64::new(ver),
        }
    }

    /// Loads the latest immutable snapshot (`Arc` clone under brief uncontended read lock).
    #[inline]
    pub fn load(&self) -> Arc<ConfigSnapshot> {
        Arc::clone(&self.inner.read().expect("snapshot cell read lock poisoned"))
    }

    /// Lock-free monotonic version read (`AtomicU64::load`).
    #[inline]
    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Acquire)
    }

    /// Atomically publishes a new snapshot and advances the monotonic version counter.
    pub fn store(&self, next: Arc<ConfigSnapshot>) {
        let ver = next.version;
        let mut guard = self
            .inner
            .write()
            .expect("snapshot cell write lock poisoned");
        *guard = next;
        self.version.store(ver, Ordering::Release);
    }
}

/// Hot-apply subscriber callback invoked with `(old_snapshot, new_snapshot)`.
/// Returning `Err(reason)` triggers automatic two-phase rollback of disk, memory, and prior hooks.
pub type ApplySubscriber =
    Arc<dyn Fn(&ConfigSnapshot, &ConfigSnapshot) -> Result<(), String> + Send + Sync>;

/// Pending 15-second Dead-Man's Switch entry awaiting explicit confirmation before `deadline_ms`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PendingDeadManSwitch {
    pub tx_id: String,
    pub deadline_ms: u64,
    pub confirm_window_sec: u32,
    pub keys: Vec<String>,
    pub revert_ops: Vec<ConfigOp>,
    pub summary: String,
}

/// Ephemeral 5-second Undo Toast emitted after AI performs an `R0`/`R1` config mutation (`§4.9`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingUndoToast {
    pub tx_id: String,
    pub summary: String,
    pub created_at_ms: u64,
    pub expires_at_ms: u64,
}

/// Restart-persistent temporary config entry stored in `apps/<app>/ttl.json` (`0600`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PersistedTtlEntry {
    pub tx_id: String,
    pub keys: Vec<String>,
    pub revert_ops: Vec<ConfigOp>,
    pub created_at_ms: u64,
    pub expires_at_ms: u64,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct TtlFileDoc {
    schema: String,
    app: AppId,
    entries: Vec<PersistedTtlEntry>,
}

/// Receipt returned after committing a configuration transaction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApplyReceipt {
    pub tx_id: String,
    pub trace_id: String,
    pub version: u64,
    pub apply_mode: ApplyMode,
    pub highest_risk: RiskLevel,
    pub latency_ms: f64,
    pub changed_keys: Vec<String>,
    pub deadman: Option<PendingDeadManSwitch>,
    pub undo_toast: Option<PendingUndoToast>,
    pub ttl_expires_at_ms: Option<u64>,
    pub summary: String,
}

/// Receipt returned by `tx.undo` or Time Machine `tx.restore_to`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UndoConfigReceipt {
    pub undo_tx_id: String,
    pub target_tx_id: String,
    pub restored_keys: Vec<String>,
    pub version: u64,
    pub latency_ms: f64,
    pub is_time_machine: bool,
}

/// Redacted deviation-only configuration snapshot for export/share/migration (`§4.9`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RedactedConfigSnapshot {
    pub schema: String,
    pub app: AppId,
    pub exported_at_ms: u64,
    pub modified_count: usize,
    pub values: BTreeMap<String, Value>,
}

/// Reactive configuration bus unifying disk persistence, `< 1 µs` snapshot reads, 4-tier hot apply,
/// rollback, Dead-Man's Switch, Undo Toast, restart-persistent TTL, and audit/undo history.
pub struct ConfigBus {
    scope: AppScope,
    schema: Arc<ConfigSchema>,
    snapshot: SnapshotCell,
    subscribers: RwLock<Vec<ApplySubscriber>>,
    confirm_gate: Arc<ConfirmGate>,
    audit_log: AuditLog,
    pending_deadman: RwLock<BTreeMap<String, PendingDeadManSwitch>>,
    undo_toasts: RwLock<Vec<PendingUndoToast>>,
    tx_seq: AtomicU64,
}

impl ConfigBus {
    /// Opens a [`ConfigBus`], validates `schema` statically, loads existing `apps/<app>/config.json`
    /// (if present), and reaps any already-expired persistent `ttl.json` entries from before restart.
    pub fn open(
        scope: AppScope,
        schema: ConfigSchema,
        confirm_gate: Arc<ConfirmGate>,
    ) -> Result<Self, ConfigError> {
        schema.validate()?;
        if schema.app() != scope.app_id() {
            return Err(ConfigError::SchemaValidation {
                reason: format!(
                    "schema app {} does not match scope app {}",
                    schema.app(),
                    scope.app_id()
                ),
            });
        }

        let audit_log = AuditLog::new(scope.clone());
        let doc = load_config_doc(&scope)?;
        let initial_snap = build_snapshot(1, &schema, &doc);

        let bus = Self {
            scope,
            schema: Arc::new(schema),
            snapshot: SnapshotCell::new(initial_snap),
            subscribers: RwLock::new(Vec::new()),
            confirm_gate,
            audit_log,
            pending_deadman: RwLock::new(BTreeMap::new()),
            undo_toasts: RwLock::new(Vec::new()),
            tx_seq: AtomicU64::new(1),
        };

        // Reap any expired TTL entries immediately on startup (non-expired continue counting).
        let _ = bus.reap_expired_ttls(epoch_now_ms());
        Ok(bus)
    }

    pub fn scope(&self) -> &AppScope {
        &self.scope
    }

    pub fn schema(&self) -> &ConfigSchema {
        &self.schema
    }

    pub fn confirm_gate(&self) -> &Arc<ConfirmGate> {
        &self.confirm_gate
    }

    pub fn audit_log(&self) -> &AuditLog {
        &self.audit_log
    }

    /// Ultra-fast (`< 1 µs`) immutable snapshot read.
    #[inline]
    pub fn snapshot(&self) -> Arc<ConfigSnapshot> {
        self.snapshot.load()
    }

    /// Lock-free monotonic snapshot version read.
    #[inline]
    pub fn version(&self) -> u64 {
        self.snapshot.version()
    }

    /// Registers a hot-apply subscriber callback invoked on every transaction.
    pub fn subscribe(&self, sub: ApplySubscriber) {
        self.subscribers
            .write()
            .expect("subscribers lock poisoned")
            .push(sub);
    }

    /// Returns only items currently deviating from schema default (L2 "Customized"),
    /// with mandatory secret redaction across sensitive keys, secret literals, and `reason`.
    pub fn list_modified(&self) -> BTreeMap<String, OverrideMeta> {
        let snap = self.snapshot();
        let sensitive = self.sensitive_key_set();
        snap.overrides
            .iter()
            .map(|(k, meta)| (k.clone(), self.redact_override_meta(k, meta, &sensitive)))
            .collect()
    }

    /// Dry-run validates `ops` and produces a merged human-readable [`PreviewBatch`] (zero disk writes).
    pub fn preview(&self, ops: &[ConfigOp]) -> Result<PreviewBatch, ConfigError> {
        let snap = self.snapshot();
        build_preview_batch(&self.schema, &snap.effective, ops)
    }

    /// Applies `ops` atomically with dry-run validation, R0–R3 confirmation, `0600` disk persistence,
    /// subscriber hot-apply + automatic failure rollback, Dead-Man's Switch, and Undo Toast.
    pub fn apply_ops(
        &self,
        ops: &[ConfigOp],
        reason: &str,
        actor: &Actor,
        remote_confirm_flag: bool,
        confirm_token: Option<&str>,
    ) -> Result<ApplyReceipt, ConfigError> {
        self.apply_ops_at(
            ops,
            reason,
            actor,
            remote_confirm_flag,
            confirm_token,
            epoch_now_ms(),
            None,
        )
    }

    /// Applies `ops` temporarily for `ttl_sec` seconds, persisting expiry to `apps/<app>/ttl.json`
    /// (`0600`) so restarts continue the countdown or immediately revert if expired while offline.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_temp_at(
        &self,
        ops: &[ConfigOp],
        ttl_sec: u64,
        reason: &str,
        actor: &Actor,
        remote_confirm_flag: bool,
        confirm_token: Option<&str>,
        now_ms: u64,
    ) -> Result<ApplyReceipt, ConfigError> {
        if ttl_sec == 0 {
            return Err(ConfigError::ValidationFailed {
                key: "ttl_sec".to_string(),
                reason: "ttl_sec must be greater than 0".to_string(),
            });
        }
        self.apply_ops_at(
            ops,
            reason,
            actor,
            remote_confirm_flag,
            confirm_token,
            now_ms,
            Some(ttl_sec),
        )
    }

    /// Deterministic-timestamp core transaction commit pipeline.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_ops_at(
        &self,
        ops: &[ConfigOp],
        reason: &str,
        actor: &Actor,
        remote_confirm_flag: bool,
        confirm_token: Option<&str>,
        now_ms: u64,
        ttl_sec: Option<u64>,
    ) -> Result<ApplyReceipt, ConfigError> {
        let started = Instant::now();
        let old_snap = self.snapshot();

        // Phase 1: Dry-run schema & type validation (zero disk writes on failure).
        let preview = build_preview_batch(&self.schema, &old_snap.effective, ops)?;

        // Phase 2: R0-R3 confirmation gate (hard rejects AI self-sign; verifies one-shot token).
        let ops_hash = canonical_ops_hash(self.scope.app_id(), ops);
        let approval = match self.confirm_gate.authorize(
            actor,
            preview.highest_risk,
            &ops_hash,
            remote_confirm_flag,
            confirm_token,
            now_ms,
        ) {
            Ok(a) => a,
            Err(err) => {
                // Record denied high-risk attempts in audit log for visibility.
                let denied_id = self.next_tx_id(now_ms);
                let _ = self.audit_log.append(AuditEntry {
                    ts: now_ms,
                    id: denied_id.clone(),
                    app: self.scope.app_id(),
                    actor_kind: actor.kind,
                    actor_detail: actor.detail.clone(),
                    kind: "config".to_string(),
                    action: "config.apply".to_string(),
                    summary: format!("拒绝配置变更（{}）：{err}", preview.highest_risk),
                    risk: preview.highest_risk,
                    approval: "denied".to_string(),
                    before: Value::Object(serde_json::Map::new()),
                    after: Value::Object(serde_json::Map::new()),
                    status: AuditStatus::Denied,
                    latency_ms: started.elapsed().as_secs_f64() * 1000.0,
                    reversible: false,
                    trace_id: denied_id,
                    restore_to: None,
                });
                return Err(err);
            }
        };

        let tx_id = self.next_tx_id(now_ms);
        let trace_id = tx_id.clone();

        // Build candidate document & snapshot + before/after/revert records.
        let old_doc = doc_from_snapshot(&old_snap, now_ms);
        let mut new_doc = old_doc.clone();
        new_doc.updated_at_ms = now_ms;

        let mut before_map = BTreeMap::new();
        let mut after_map = BTreeMap::new();
        let mut revert_ops = Vec::with_capacity(ops.len());
        let mut changed_keys = Vec::with_capacity(ops.len());
        let reason_str = if reason.trim().is_empty() {
            "config update".to_string()
        } else {
            reason.trim().to_string()
        };

        for op in ops {
            let key = op.key();
            let spec = self.schema.get(key).expect("validated by preview");
            let prev_val = old_snap
                .effective
                .get(key)
                .cloned()
                .unwrap_or_else(|| spec.default.clone());
            let next_val = match op {
                ConfigOp::Set { value, .. } => value.clone(),
                ConfigOp::Reset { .. } => spec.default.clone(),
            };

            if !before_map.contains_key(key) {
                before_map.insert(key.to_string(), prev_val.clone());
                let rev = if prev_val == spec.default {
                    ConfigOp::reset(key)
                } else {
                    ConfigOp::set(key, prev_val)
                };
                revert_ops.push(rev);
                changed_keys.push(key.to_string());
            }
            after_map.insert(key.to_string(), next_val.clone());

            // Strictly store ONLY deviations from schema default!
            if next_val == spec.default {
                new_doc.values.remove(key);
                new_doc.meta.remove(key);
            } else {
                new_doc.values.insert(key.to_string(), next_val);
                new_doc.meta.insert(
                    key.to_string(),
                    StoredOverrideMeta {
                        updated_by: actor.display_label(),
                        reason: reason_str.clone(),
                        updated_at_ms: now_ms,
                        tx_id: tx_id.clone(),
                    },
                );
            }
        }

        let new_version = old_snap.version.saturating_add(1);
        let new_snap = Arc::new(build_snapshot(new_version, &self.schema, &new_doc));

        // Phase 3: Invoke hot-apply subscribers FIRST; on failure, roll back prior handles with zero disk write.
        let subs: Vec<ApplySubscriber> = self
            .subscribers
            .read()
            .expect("subscribers lock poisoned")
            .clone();
        for (idx, sub) in subs.iter().enumerate() {
            if let Err(err_msg) = sub(&old_snap, &new_snap) {
                for prev_sub in subs[..=idx].iter().rev() {
                    let _ = prev_sub(&new_snap, &old_snap);
                }
                let sensitive = self.sensitive_key_set();
                let _ = self.audit_log.append(AuditEntry {
                    ts: now_ms,
                    id: tx_id.clone(),
                    app: self.scope.app_id(),
                    actor_kind: actor.kind,
                    actor_detail: actor.detail.clone(),
                    kind: "config".to_string(),
                    action: "config.apply".to_string(),
                    summary: format!("热生效失败并已自动回滚旧值：{err_msg}"),
                    risk: preview.highest_risk,
                    approval: approval.mode,
                    before: Value::Object(
                        redact_config_map(&before_map, &sensitive)
                            .into_iter()
                            .collect(),
                    ),
                    after: Value::Object(
                        redact_config_map(&after_map, &sensitive)
                            .into_iter()
                            .collect(),
                    ),
                    status: AuditStatus::RolledBack,
                    latency_ms: started.elapsed().as_secs_f64() * 1000.0,
                    reversible: false,
                    trace_id,
                    restore_to: None,
                });
                return Err(ConfigError::ApplyFailed { reason: err_msg });
            }
        }

        // Phase 4: Publish immutable Arc<ConfigSnapshot> into SnapshotCell (<1us reads see it immediately).
        self.snapshot.store(Arc::clone(&new_snap));
        let latency_ms = started.elapsed().as_secs_f64() * 1000.0;

        // Phase 5: Atomic 0600 disk persistence; if persistence fails, roll back memory + subscribers!
        if let Err(disk_err) = save_config_doc(&self.scope, &new_doc) {
            self.snapshot.store(Arc::clone(&old_snap));
            for prev_sub in subs.iter().rev() {
                let _ = prev_sub(&new_snap, &old_snap);
            }
            return Err(disk_err);
        }
        let sensitive = self.sensitive_key_set();
        // Filter out unchanged no-op keys (before == after) so audit.jsonl never records bogus identical diffs.
        let mut diff_before = BTreeMap::new();
        let mut diff_after = BTreeMap::new();
        for (k, a_val) in &after_map {
            let b_val = before_map.get(k);
            if b_val != Some(a_val) {
                if let Some(bv) = b_val {
                    diff_before.insert(k.clone(), bv.clone());
                }
                diff_after.insert(k.clone(), a_val.clone());
            }
        }
        let before_val = Value::Object(
            redact_config_map(&diff_before, &sensitive)
                .into_iter()
                .collect(),
        );
        let after_val = Value::Object(
            redact_config_map(&diff_after, &sensitive)
                .into_iter()
                .collect(),
        );
        let summary = format!("{}（原因：{}）", preview.human_summary, reason_str);

        // Phase 6: Append audit entry ONLY when at least one key actually changed (never log before == after).
        if !diff_after.is_empty() {
            self.audit_log.append(AuditEntry {
                ts: now_ms,
                id: tx_id.clone(),
                app: self.scope.app_id(),
                actor_kind: actor.kind,
                actor_detail: actor.detail.clone(),
                kind: "config".to_string(),
                action: if ttl_sec.is_some() {
                    "config.apply_temp".to_string()
                } else {
                    "config.apply".to_string()
                },
                summary: summary.clone(),
                risk: preview.highest_risk,
                approval: approval.mode,
                before: before_val,
                after: after_val,
                status: AuditStatus::Ok,
                latency_ms,
                reversible: preview.reversible,
                trace_id: trace_id.clone(),
                restore_to: None,
            })?;
        }

        // Phase 7: Dead-Man's Switch registration if any key declares confirm_window_sec > 0.
        let deadman = if preview.deadman_confirm_window_sec > 0 {
            let entry = PendingDeadManSwitch {
                tx_id: tx_id.clone(),
                deadline_ms: now_ms.saturating_add(
                    (preview.deadman_confirm_window_sec as u64).saturating_mul(1000),
                ),
                confirm_window_sec: preview.deadman_confirm_window_sec,
                keys: changed_keys.clone(),
                revert_ops: revert_ops.clone(),
                summary: summary.clone(),
            };
            self.pending_deadman
                .write()
                .expect("deadman lock poisoned")
                .insert(tx_id.clone(), entry.clone());
            Some(entry)
        } else {
            None
        };

        // Phase 8: 5-second Undo Toast when AI performs R0/R1 config mutation (§4.9 #2).
        let undo_toast = if actor.kind == ActorKind::Ai && preview.highest_risk <= RiskLevel::R1 {
            let toast = PendingUndoToast {
                tx_id: tx_id.clone(),
                summary: format!("AI 已改好：{}", changed_keys.join(", ")),
                created_at_ms: now_ms,
                expires_at_ms: now_ms.saturating_add(UNDO_TOAST_TTL_MS),
            };
            let mut toasts = self.undo_toasts.write().expect("undo_toasts lock poisoned");
            toasts.retain(|t| t.expires_at_ms > now_ms);
            toasts.push(toast.clone());
            Some(toast)
        } else {
            None
        };

        // Phase 9: Persist temporary TTL entry to apps/<app>/ttl.json if ttl_sec was specified.
        let ttl_expires_at_ms = if let Some(secs) = ttl_sec {
            let expires_at = now_ms.saturating_add(secs.saturating_mul(1000));
            let mut ttl_doc = load_ttl_doc(&self.scope)?;
            ttl_doc.entries.push(PersistedTtlEntry {
                tx_id: tx_id.clone(),
                keys: changed_keys.clone(),
                revert_ops,
                created_at_ms: now_ms,
                expires_at_ms: expires_at,
                reason: reason_str,
            });
            save_ttl_doc(&self.scope, &ttl_doc)?;
            Some(expires_at)
        } else {
            None
        };

        Ok(ApplyReceipt {
            tx_id,
            trace_id,
            version: new_version,
            apply_mode: preview.effective_apply_mode,
            highest_risk: preview.highest_risk,
            latency_ms,
            changed_keys,
            deadman,
            undo_toast,
            ttl_expires_at_ms,
            summary,
        })
    }

    /// Confirms a pending Dead-Man's Switch transaction so it will NOT be auto-rolled back.
    pub fn confirm_pending_tx(&self, tx_id: &str) -> Result<PendingDeadManSwitch, ConfigError> {
        self.pending_deadman
            .write()
            .expect("deadman lock poisoned")
            .remove(tx_id)
            .ok_or_else(|| ConfigError::DeadManNotFound {
                tx_id: tx_id.to_string(),
            })
    }

    /// Lists currently pending unconfirmed Dead-Man's Switch transactions.
    pub fn pending_deadman_switches(&self) -> Vec<PendingDeadManSwitch> {
        self.pending_deadman
            .read()
            .expect("deadman lock poisoned")
            .values()
            .cloned()
            .collect()
    }

    /// Reaps all expired unconfirmed Dead-Man's Switch transactions (`deadline_ms <= now_ms`),
    /// automatically rolling back their values and recording `system:rollback` audit entries.
    pub fn reap_expired_deadman_switches(&self, now_ms: u64) -> Result<Vec<String>, ConfigError> {
        let expired: Vec<PendingDeadManSwitch> = {
            let mut guard = self.pending_deadman.write().expect("deadman lock poisoned");
            let due_ids: Vec<String> = guard
                .iter()
                .filter(|(_, v)| v.deadline_ms <= now_ms)
                .map(|(k, _)| k.clone())
                .collect();
            let mut list = Vec::with_capacity(due_ids.len());
            for id in due_ids {
                if let Some(item) = guard.remove(&id) {
                    list.push(item);
                }
            }
            list
        };

        let mut rolled_back = Vec::with_capacity(expired.len());
        let sys_actor = Actor::system("rollback");
        for item in expired {
            let revert_risk = self.ops_max_risk(&item.revert_ops);
            self.apply_internal_revert(
                &item.revert_ops,
                &sys_actor,
                "deadman.auto_rollback",
                &format!("15 秒防失联保险超时未确认，已自动回滚事务 {}", item.tx_id),
                revert_risk,
                "system_safety_revert",
                Some(item.tx_id.clone()),
                now_ms,
            )?;
            rolled_back.push(item.tx_id);
        }
        Ok(rolled_back)
    }

    /// Returns currently active (non-expired) 5-second AI Undo Toasts at `now_ms`.
    pub fn active_undo_toasts(&self, now_ms: u64) -> Vec<PendingUndoToast> {
        let mut guard = self.undo_toasts.write().expect("undo_toasts lock poisoned");
        guard.retain(|t| t.expires_at_ms > now_ms);
        guard.clone()
    }

    /// Lists all active restart-persistent TTL entries currently in `apps/<app>/ttl.json`.
    pub fn list_active_ttls(&self) -> Result<Vec<PersistedTtlEntry>, ConfigError> {
        Ok(load_ttl_doc(&self.scope)?.entries)
    }

    /// Reaps all expired persistent TTL entries (`expires_at_ms <= now_ms`), reverting each to its
    /// original value with `actor: system:ttl_revert` and preserving still-active countdowns.
    pub fn reap_expired_ttls(&self, now_ms: u64) -> Result<Vec<String>, ConfigError> {
        let ttl_doc = load_ttl_doc(&self.scope)?;
        if ttl_doc.entries.is_empty() {
            return Ok(Vec::new());
        }

        let mut expired = Vec::new();
        let mut active = Vec::new();
        for entry in ttl_doc.entries {
            if entry.expires_at_ms <= now_ms {
                expired.push(entry);
            } else {
                active.push(entry);
            }
        }
        if expired.is_empty() {
            return Ok(Vec::new());
        }

        let sys_actor = Actor::system("ttl_revert");
        let mut reverted_ids = Vec::with_capacity(expired.len());
        // Revert newest expired entries first to maintain clean reverse-order semantics.
        for item in expired.into_iter().rev() {
            let revert_risk = self.ops_max_risk(&item.revert_ops);
            self.apply_internal_revert(
                &item.revert_ops,
                &sys_actor,
                "ttl.auto_revert",
                &format!(
                    "临时生效到期自动还原（原事务 {}，原因：{}）",
                    item.tx_id, item.reason
                ),
                revert_risk,
                "system_safety_revert",
                Some(item.tx_id.clone()),
                now_ms,
            )?;
            reverted_ids.push(item.tx_id);
        }

        save_ttl_doc(
            &self.scope,
            &TtlFileDoc {
                schema: TTL_STORE_SCHEMA.to_string(),
                app: self.scope.app_id(),
                entries: active,
            },
        )?;

        Ok(reverted_ids)
    }

    /// Undoes a single reversible configuration transaction by `tx_id`.
    ///
    /// Enforces [`ConfirmGate`] for AI callers whenever the real `max_risk >= R2`.
    pub fn undo_tx(&self, tx_id: &str, actor: &Actor) -> Result<UndoConfigReceipt, ConfigError> {
        self.undo_tx_with_confirm(tx_id, actor, false, None)
    }

    /// Undoes a single reversible configuration transaction by `tx_id`, enforcing [`ConfirmGate`]
    /// for AI callers whenever `max_risk >= R2` (computed from both the Schema `risk_level` of every
    /// restored key and the original audited transaction `risk`).
    pub fn undo_tx_with_confirm(
        &self,
        tx_id: &str,
        actor: &Actor,
        remote_confirm_flag: bool,
        confirm_token: Option<&str>,
    ) -> Result<UndoConfigReceipt, ConfigError> {
        let started = Instant::now();
        let Some(entry) = self.audit_log.find_by_id(tx_id)? else {
            return Err(ConfigError::TxNotFound {
                tx_id: tx_id.to_string(),
            });
        };
        if !entry.reversible || entry.status != AuditStatus::Ok {
            return Err(ConfigError::TxNotReversible {
                tx_id: tx_id.to_string(),
                reason: "transaction is marked non-reversible or did not commit".to_string(),
            });
        }
        let revert_ops = self.revert_ops_from_before_json(&entry.before)?;
        if revert_ops.is_empty() {
            return Err(ConfigError::TxNotReversible {
                tx_id: tx_id.to_string(),
                reason: "transaction has no restorable config values".to_string(),
            });
        }

        let max_risk = entry.risk.max(self.ops_max_risk(&revert_ops));
        let now_ms = epoch_now_ms();
        let approval_mode = self.authorize_revert_actor(
            actor,
            max_risk,
            "tx.undo",
            &undo_tx_ops_hash(self.scope.app_id(), tx_id, &revert_ops),
            remote_confirm_flag,
            confirm_token,
            &format!("撤销事务 {tx_id}"),
            None,
            now_ms,
        )?;

        let (undo_tx_id, version, restored_keys) = self.apply_internal_revert(
            &revert_ops,
            actor,
            "tx.undo",
            &format!("撤销事务 {tx_id}"),
            max_risk,
            &approval_mode,
            None,
            now_ms,
        )?;

        // Dismiss matching undo toast & deadman entry if any.
        self.pending_deadman
            .write()
            .expect("deadman lock poisoned")
            .remove(tx_id);
        self.undo_toasts
            .write()
            .expect("undo_toasts lock poisoned")
            .retain(|t| t.tx_id != tx_id);

        Ok(UndoConfigReceipt {
            undo_tx_id,
            target_tx_id: tx_id.to_string(),
            restored_keys,
            version,
            latency_ms: started.elapsed().as_secs_f64() * 1000.0,
            is_time_machine: false,
        })
    }

    /// Time Machine (`§4.9` #1): restores configuration to the exact state immediately after
    /// `target_tx_id` by compensating all subsequent reversible config transactions in reverse order,
    /// and appends a single `undo` audit log entry carrying `restore_to: Some(target_tx_id)`.
    ///
    /// Enforces [`ConfirmGate`] for AI callers whenever the real `max_risk >= R2`.
    pub fn restore_to(
        &self,
        target_tx_id: &str,
        actor: &Actor,
    ) -> Result<UndoConfigReceipt, ConfigError> {
        self.restore_to_with_confirm(target_tx_id, actor, false, None)
    }

    /// Time Machine (`§4.9` #1) with explicit confirmation parameters for AI `R2/R3` protection.
    pub fn restore_to_with_confirm(
        &self,
        target_tx_id: &str,
        actor: &Actor,
        remote_confirm_flag: bool,
        confirm_token: Option<&str>,
    ) -> Result<UndoConfigReceipt, ConfigError> {
        let started = Instant::now();
        let all = self.audit_log.read_all()?;
        let Some(target_pos) = all.iter().rposition(|e| e.id == target_tx_id) else {
            return Err(ConfigError::TxNotFound {
                tx_id: target_tx_id.to_string(),
            });
        };

        // Replay `before` maps of all subsequent reversible config/undo transactions in reverse order,
        // tracking the true highest risk across both compensated audit entries and schema specs.
        let mut target_values: BTreeMap<String, Value> = BTreeMap::new();
        let mut max_risk = RiskLevel::R0;
        for entry in all[target_pos + 1..].iter().rev() {
            if entry.status != AuditStatus::Ok || !entry.reversible {
                continue;
            }
            if !matches!(entry.kind.as_str(), "config" | "undo") {
                continue;
            }
            let mut contributed = false;
            if let Some(obj) = entry.before.as_object() {
                for (k, v) in obj {
                    if let Some(spec) = self.schema.get(k) {
                        if (spec.sensitive || is_sensitive_key_name(k))
                            && v.as_str() == Some(REDACTED_MARKER)
                        {
                            continue;
                        }
                        if spec.kind == CapabilityKind::Config && spec.validate_value(v).is_ok() {
                            target_values.insert(k.clone(), v.clone());
                            max_risk = max_risk.max(spec.risk_level);
                            contributed = true;
                        }
                    }
                }
            }
            if contributed {
                max_risk = max_risk.max(entry.risk);
            }
        }

        let mut revert_ops = Vec::with_capacity(target_values.len());
        for (k, v) in target_values {
            let spec = self.schema.get(&k).expect("checked above");
            max_risk = max_risk.max(spec.risk_level);
            if v == spec.default {
                revert_ops.push(ConfigOp::reset(k));
            } else {
                revert_ops.push(ConfigOp::set(k, v));
            }
        }

        let now_ms = epoch_now_ms();
        let summary = format!("时间机器：已恢复到事务 {target_tx_id} 时的状态");
        let approval_mode = self.authorize_revert_actor(
            actor,
            max_risk,
            "tx.restore_to",
            &restore_to_ops_hash(self.scope.app_id(), target_tx_id, &revert_ops),
            remote_confirm_flag,
            confirm_token,
            &summary,
            Some(target_tx_id.to_string()),
            now_ms,
        )?;

        let (undo_tx_id, version, restored_keys) = self.apply_internal_revert(
            &revert_ops,
            actor,
            "tx.restore_to",
            &summary,
            max_risk,
            &approval_mode,
            Some(target_tx_id.to_string()),
            now_ms,
        )?;

        Ok(UndoConfigReceipt {
            undo_tx_id,
            target_tx_id: target_tx_id.to_string(),
            restored_keys,
            version,
            latency_ms: started.elapsed().as_secs_f64() * 1000.0,
            is_time_machine: true,
        })
    }

    /// Exports ONLY deviation-from-default items with mandatory secret redaction (zero secrets!).
    pub fn export_snapshot(&self) -> RedactedConfigSnapshot {
        let snap = self.snapshot();
        let raw_map: BTreeMap<String, Value> = snap
            .overrides
            .iter()
            .map(|(k, meta)| (k.clone(), meta.value.clone()))
            .collect();
        let sensitive = self.sensitive_key_set();
        let values = redact_config_map(&raw_map, &sensitive);
        RedactedConfigSnapshot {
            schema: SNAPSHOT_EXPORT_SCHEMA.to_string(),
            app: self.scope.app_id(),
            exported_at_ms: epoch_now_ms(),
            modified_count: values.len(),
            values,
        }
    }

    /// Imports a previously exported JSON snapshot after schema validation and R0–R3 risk confirmation.
    pub fn import_snapshot(
        &self,
        raw_json: &str,
        actor: &Actor,
        remote_confirm_flag: bool,
        confirm_token: Option<&str>,
    ) -> Result<ApplyReceipt, ConfigError> {
        validate_no_duplicate_keys(raw_json).map_err(|e| ConfigError::ValidationFailed {
            key: "snapshot".to_string(),
            reason: format!("duplicate/malformed JSON key: {e}"),
        })?;
        let parsed: RedactedConfigSnapshot =
            serde_json::from_value(serde_json::from_str::<serde_json::Value>(raw_json)?)?;
        if parsed.app != self.scope.app_id() {
            return Err(ConfigError::CrossAppWriteForbidden {
                owner: self.scope.app_id().to_string(),
                path: format!("snapshot belongs to app {}", parsed.app),
            });
        }

        let sensitive = self.sensitive_key_set();
        let mut ops = Vec::new();
        for (k, v) in parsed.values {
            // Skip redacted secret placeholders on sensitive keys so clean roundtrip works without
            // overwriting real secrets with "[REDACTED]".
            if (sensitive.contains(&k) || is_sensitive_key_name(&k))
                && v.as_str() == Some(REDACTED_MARKER)
            {
                continue;
            }
            ops.push(ConfigOp::set(k, v));
        }

        self.apply_ops(
            &ops,
            "import redacted config snapshot",
            actor,
            remote_confirm_flag,
            confirm_token,
        )
    }

    fn ops_max_risk(&self, ops: &[ConfigOp]) -> RiskLevel {
        ops.iter()
            .filter_map(|op| self.schema.get(op.key()).map(|s| s.risk_level))
            .max()
            .unwrap_or(RiskLevel::R0)
    }

    #[allow(clippy::too_many_arguments)]
    fn authorize_revert_actor(
        &self,
        actor: &Actor,
        max_risk: RiskLevel,
        action: &str,
        ops_hash: &str,
        remote_confirm_flag: bool,
        confirm_token: Option<&str>,
        summary: &str,
        restore_to: Option<String>,
        now_ms: u64,
    ) -> Result<String, ConfigError> {
        match actor.kind {
            ActorKind::Human => Ok(if restore_to.is_some() {
                "human_time_machine".to_string()
            } else {
                "human_undo".to_string()
            }),
            ActorKind::System => {
                if max_risk >= RiskLevel::R3 {
                    let rec = self.confirm_gate.authorize(
                        actor,
                        max_risk,
                        ops_hash,
                        remote_confirm_flag,
                        confirm_token,
                        now_ms,
                    )?;
                    Ok(rec.mode)
                } else {
                    Ok("system_safety_revert".to_string())
                }
            }
            ActorKind::Ai => {
                if max_risk < RiskLevel::R2 {
                    return Ok(if max_risk == RiskLevel::R0 {
                        "auto_r0".to_string()
                    } else {
                        "auto_r1_reversible".to_string()
                    });
                }
                match self.confirm_gate.authorize(
                    actor,
                    max_risk,
                    ops_hash,
                    remote_confirm_flag,
                    confirm_token,
                    now_ms,
                ) {
                    Ok(rec) => Ok(rec.mode),
                    Err(err) => {
                        let tx_id = self.next_tx_id(now_ms);
                        let _ = self.audit_log.append(AuditEntry {
                            ts: now_ms,
                            id: tx_id.clone(),
                            app: self.scope.app_id(),
                            actor_kind: actor.kind,
                            actor_detail: actor.detail.clone(),
                            kind: "undo".to_string(),
                            action: action.to_string(),
                            summary: format!("已拒绝：{summary}（{}）", err.code()),
                            risk: max_risk,
                            approval: format!("denied:{}", err.code()),
                            before: Value::Object(serde_json::Map::new()),
                            after: Value::Object(serde_json::Map::new()),
                            status: AuditStatus::Denied,
                            latency_ms: 0.0,
                            reversible: false,
                            trace_id: tx_id,
                            restore_to,
                        });
                        Err(err)
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_internal_revert(
        &self,
        revert_ops: &[ConfigOp],
        actor: &Actor,
        action: &str,
        summary: &str,
        risk: RiskLevel,
        approval: &str,
        restore_to: Option<String>,
        now_ms: u64,
    ) -> Result<(String, u64, Vec<String>), ConfigError> {
        let started = Instant::now();
        let old_snap = self.snapshot();
        let tx_id = self.next_tx_id(now_ms);
        let old_doc = doc_from_snapshot(&old_snap, now_ms);
        let mut new_doc = old_doc.clone();
        new_doc.updated_at_ms = now_ms;

        let mut before_map = BTreeMap::new();
        let mut after_map = BTreeMap::new();
        let mut restored_keys = Vec::with_capacity(revert_ops.len());

        for op in revert_ops {
            let key = op.key();
            let Some(spec) = self.schema.get(key) else {
                continue;
            };
            let prev_val = old_snap
                .effective
                .get(key)
                .cloned()
                .unwrap_or_else(|| spec.default.clone());
            let next_val = match op {
                ConfigOp::Set { value, .. } => {
                    spec.validate_value(value)?;
                    value.clone()
                }
                ConfigOp::Reset { .. } => spec.default.clone(),
            };
            before_map.insert(key.to_string(), prev_val);
            after_map.insert(key.to_string(), next_val.clone());
            restored_keys.push(key.to_string());

            if next_val == spec.default {
                new_doc.values.remove(key);
                new_doc.meta.remove(key);
            } else {
                new_doc.values.insert(key.to_string(), next_val);
                new_doc.meta.insert(
                    key.to_string(),
                    StoredOverrideMeta {
                        updated_by: actor.display_label(),
                        reason: summary.to_string(),
                        updated_at_ms: now_ms,
                        tx_id: tx_id.clone(),
                    },
                );
            }
        }

        let new_version = old_snap.version.saturating_add(1);
        let new_snap = Arc::new(build_snapshot(new_version, &self.schema, &new_doc));
        save_config_doc(&self.scope, &new_doc)?;

        let subs: Vec<ApplySubscriber> = self
            .subscribers
            .read()
            .expect("subscribers lock poisoned")
            .clone();
        for (idx, sub) in subs.iter().enumerate() {
            if let Err(err_msg) = sub(&old_snap, &new_snap) {
                let _ = save_config_doc(&self.scope, &old_doc);
                for prev_sub in subs[..=idx].iter().rev() {
                    let _ = prev_sub(&new_snap, &old_snap);
                }
                return Err(ConfigError::ApplyFailed { reason: err_msg });
            }
        }

        self.snapshot.store(new_snap);

        let sensitive = self.sensitive_key_set();
        self.audit_log.append(AuditEntry {
            ts: now_ms,
            id: tx_id.clone(),
            app: self.scope.app_id(),
            actor_kind: actor.kind,
            actor_detail: actor.detail.clone(),
            kind: "undo".to_string(),
            action: action.to_string(),
            summary: summary.to_string(),
            risk,
            approval: approval.to_string(),
            before: Value::Object(
                redact_config_map(&before_map, &sensitive)
                    .into_iter()
                    .collect(),
            ),
            after: Value::Object(
                redact_config_map(&after_map, &sensitive)
                    .into_iter()
                    .collect(),
            ),
            status: AuditStatus::Ok,
            latency_ms: started.elapsed().as_secs_f64() * 1000.0,
            reversible: true,
            trace_id: tx_id.clone(),
            restore_to,
        })?;

        Ok((tx_id, new_version, restored_keys))
    }

    fn revert_ops_from_before_json(&self, before: &Value) -> Result<Vec<ConfigOp>, ConfigError> {
        let Some(obj) = before.as_object() else {
            return Ok(Vec::new());
        };
        let mut ops = Vec::with_capacity(obj.len());
        for (k, v) in obj {
            let Some(spec) = self.schema.get(k) else {
                continue;
            };
            if spec.kind != CapabilityKind::Config {
                continue;
            }
            if (spec.sensitive || is_sensitive_key_name(k)) && v.as_str() == Some(REDACTED_MARKER) {
                continue;
            }
            if v == &spec.default {
                ops.push(ConfigOp::reset(k));
            } else {
                spec.validate_value(v)?;
                ops.push(ConfigOp::set(k, v.clone()));
            }
        }
        Ok(ops)
    }

    fn sensitive_key_set(&self) -> HashSet<String> {
        self.schema
            .specs()
            .iter()
            .filter(|s| s.sensitive)
            .map(|s| s.key.clone())
            .collect()
    }

    fn next_tx_id(&self, now_ms: u64) -> String {
        let seq = self.tx_seq.fetch_add(1, Ordering::Relaxed);
        let mut rnd = [0u8; 4];
        let _ = fill_csprng(&mut rnd);
        format!(
            "tx-{}-{now_ms}-{seq}-{}",
            self.scope.app_id(),
            hex::encode(rnd)
        )
    }

    /// Helper to audit an `action.invoke` execution.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_action_audit(
        &self,
        actor: &Actor,
        key: &str,
        risk: RiskLevel,
        approval: &str,
        params: &Value,
        result: &Value,
        status: AuditStatus,
        latency_ms: f64,
    ) -> Result<String, ConfigError> {
        let now_ms = epoch_now_ms();
        let tx_id = self.next_tx_id(now_ms);
        self.audit_log.append(AuditEntry {
            ts: now_ms,
            id: tx_id.clone(),
            app: self.scope.app_id(),
            actor_kind: actor.kind,
            actor_detail: actor.detail.clone(),
            kind: "action".to_string(),
            action: format!("action.invoke:{key}"),
            summary: format!("调用动作 {key}"),
            risk,
            approval: approval.to_string(),
            before: redact_sensitive_value(params),
            after: redact_sensitive_value(result),
            status,
            latency_ms,
            reversible: false,
            trace_id: tx_id.clone(),
            restore_to: None,
        })?;
        Ok(tx_id)
    }

    fn redact_override_meta(
        &self,
        key: &str,
        meta: &OverrideMeta,
        sensitive: &HashSet<String>,
    ) -> OverrideMeta {
        let is_sensitive = sensitive.contains(key) || is_sensitive_key_name(key);
        let value = if is_sensitive {
            match &meta.value {
                Value::Null => Value::Null,
                Value::String(s) if s.is_empty() => Value::String(String::new()),
                _ => Value::String(REDACTED_MARKER.to_string()),
            }
        } else {
            redact_sensitive_value(&meta.value)
        };
        OverrideMeta {
            value,
            updated_by: redact_text_secrets(&meta.updated_by),
            reason: redact_text_secrets(&meta.reason),
            updated_at_ms: meta.updated_at_ms,
            tx_id: meta.tx_id.clone(),
        }
    }

    /// Helper to build a full capability description JSON object with current value & modified flag,
    /// enforcing mandatory secret redaction on `current`, `default`, and `override_meta`.
    pub fn describe_keys(&self, keys: &[String]) -> Result<Vec<Value>, ConfigError> {
        let snap = self.snapshot();
        let sensitive = self.sensitive_key_set();
        let mut out = Vec::with_capacity(keys.len());
        for k in keys {
            let spec = self
                .schema
                .get(k)
                .ok_or_else(|| ConfigError::UnknownKey { key: k.clone() })?;
            let is_sensitive = spec.sensitive || is_sensitive_key_name(k);
            let current = snap
                .effective
                .get(k)
                .cloned()
                .unwrap_or_else(|| spec.default.clone());
            let current_display = if is_sensitive {
                match &current {
                    Value::Null => Value::Null,
                    Value::String(s) if s.is_empty() => Value::String(String::new()),
                    _ => Value::String(REDACTED_MARKER.to_string()),
                }
            } else {
                redact_sensitive_value(&current)
            };
            let default_display = if is_sensitive {
                match &spec.default {
                    Value::Null => Value::Null,
                    Value::String(s) if s.is_empty() => Value::String(String::new()),
                    _ => Value::String(REDACTED_MARKER.to_string()),
                }
            } else {
                redact_sensitive_value(&spec.default)
            };
            let override_meta = snap
                .overrides
                .get(k)
                .map(|m| self.redact_override_meta(k, m, &sensitive));
            out.push(json!({
                "key": spec.key,
                "domain": spec.domain,
                "kind": spec.kind,
                "tier": spec.tier,
                "value_type": spec.value_type,
                "enum_values": spec.enum_values,
                "min": spec.min,
                "max": spec.max,
                "default": default_display,
                "default_rationale": spec.default_rationale,
                "current": current_display,
                "modified": snap.overrides.contains_key(k),
                "override_meta": override_meta,
                "apply_mode": spec.apply_mode,
                "restart_reason": spec.restart_reason,
                "risk_level": spec.risk_level,
                "confirm_window_sec": spec.confirm_window_sec,
                "label_key": spec.label_key,
                "desc_key": spec.desc_key,
                "keywords": spec.keywords,
            }));
        }
        Ok(out)
    }
}

fn load_config_doc(scope: &AppScope) -> Result<ConfigFileDoc, ConfigError> {
    let default_doc = || ConfigFileDoc {
        schema: SOVEREIGN_APP_CONFIG_SCHEMA.to_string(),
        app: scope.app_id(),
        updated_at_ms: 0,
        values: BTreeMap::new(),
        meta: BTreeMap::new(),
    };
    let path = scope.config_path();
    let Some(raw) = scope.read_scoped_0600(&path, MAX_APP_CONFIG_FILE_BYTES)? else {
        return Ok(default_doc());
    };
    let parsed = (|| -> Result<ConfigFileDoc, ConfigError> {
        let text = std::str::from_utf8(&raw).map_err(|e| ConfigError::ValidationFailed {
            key: "config.json".to_string(),
            reason: format!("not valid UTF-8: {e}"),
        })?;
        validate_no_duplicate_keys(text).map_err(|e| ConfigError::ValidationFailed {
            key: "config.json".to_string(),
            reason: format!("duplicate/malformed JSON key: {e}"),
        })?;
        let doc: ConfigFileDoc =
            serde_json::from_value(serde_json::from_str::<serde_json::Value>(text)?)?;
        Ok(doc)
    })();
    match parsed {
        Ok(doc) => Ok(doc),
        Err(_) => {
            let _ = quarantine_corrupt_file_0600(&path);
            Ok(default_doc())
        }
    }
}

fn save_config_doc(scope: &AppScope, doc: &ConfigFileDoc) -> Result<(), ConfigError> {
    let val = serde_json::to_value(doc)?;
    let mut bytes = serde_json::to_vec_pretty(&val)?;
    bytes.push(b'\n');
    scope.write_scoped_0600(&scope.config_path(), &bytes)
}

fn build_snapshot(version: u64, schema: &ConfigSchema, doc: &ConfigFileDoc) -> ConfigSnapshot {
    let mut effective = BTreeMap::new();
    let mut overrides = BTreeMap::new();

    for spec in schema.specs() {
        if spec.kind != CapabilityKind::Config {
            continue;
        }
        effective.insert(spec.key.clone(), spec.default.clone());
        if let Some(val) = doc.values.get(&spec.key) {
            if spec.validate_value(val).is_ok() && val != &spec.default {
                effective.insert(spec.key.clone(), val.clone());
                let meta = doc.meta.get(&spec.key);
                overrides.insert(
                    spec.key.clone(),
                    OverrideMeta {
                        value: val.clone(),
                        updated_by: meta
                            .map(|m| m.updated_by.clone())
                            .unwrap_or_else(|| "human:file".to_string()),
                        reason: meta
                            .map(|m| m.reason.clone())
                            .unwrap_or_else(|| "loaded from config.json".to_string()),
                        updated_at_ms: meta.map(|m| m.updated_at_ms).unwrap_or(doc.updated_at_ms),
                        tx_id: meta.map(|m| m.tx_id.clone()).unwrap_or_default(),
                    },
                );
            }
        }
    }

    ConfigSnapshot {
        version,
        app: schema.app(),
        effective,
        overrides,
    }
}

fn doc_from_snapshot(snap: &ConfigSnapshot, now_ms: u64) -> ConfigFileDoc {
    let mut values = BTreeMap::new();
    let mut meta = BTreeMap::new();
    for (k, m) in &snap.overrides {
        values.insert(k.clone(), m.value.clone());
        meta.insert(
            k.clone(),
            StoredOverrideMeta {
                updated_by: m.updated_by.clone(),
                reason: m.reason.clone(),
                updated_at_ms: m.updated_at_ms,
                tx_id: m.tx_id.clone(),
            },
        );
    }
    ConfigFileDoc {
        schema: SOVEREIGN_APP_CONFIG_SCHEMA.to_string(),
        app: snap.app,
        updated_at_ms: now_ms,
        values,
        meta,
    }
}

fn load_ttl_doc(scope: &AppScope) -> Result<TtlFileDoc, ConfigError> {
    let default_doc = || TtlFileDoc {
        schema: TTL_STORE_SCHEMA.to_string(),
        app: scope.app_id(),
        entries: Vec::new(),
    };
    let path = scope.ttl_path();
    let Some(raw) = scope.read_scoped_0600(&path, MAX_TTL_FILE_BYTES)? else {
        return Ok(default_doc());
    };
    let parsed = (|| -> Result<TtlFileDoc, ConfigError> {
        let text = std::str::from_utf8(&raw).map_err(|e| ConfigError::ValidationFailed {
            key: "ttl.json".to_string(),
            reason: format!("not valid UTF-8: {e}"),
        })?;
        validate_no_duplicate_keys(text).map_err(|e| ConfigError::ValidationFailed {
            key: "ttl.json".to_string(),
            reason: format!("duplicate/malformed JSON key: {e}"),
        })?;
        let doc: TtlFileDoc =
            serde_json::from_value(serde_json::from_str::<serde_json::Value>(text)?)?;
        Ok(doc)
    })();
    match parsed {
        Ok(doc) => Ok(doc),
        Err(_) => {
            let _ = quarantine_corrupt_file_0600(&path);
            Ok(default_doc())
        }
    }
}

fn save_ttl_doc(scope: &AppScope, doc: &TtlFileDoc) -> Result<(), ConfigError> {
    let val = serde_json::to_value(doc)?;
    let mut bytes = serde_json::to_vec_pretty(&val)?;
    bytes.push(b'\n');
    scope.write_scoped_0600(&scope.ttl_path(), &bytes)
}
