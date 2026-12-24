//! Unified Dual-Iceberg protocol engine (`sovereign.dual-iceberg.v1` §5.2).
//!
//! [`DualIcebergEngine`] exposes all 13 standard method groups used identically by native UI,
//! `⌘K`, AI console, CLI, MCP, and Skills:
//! 1. `capability.search(query, kind?)`
//! 2. `capability.describe(keys[])`
//! 3. `config.list_modified()`
//! 4. `config.preview(ops[])`
//! 5. `config.apply(ops[], reason, actor, remote_confirm, token?)`
//! 6. `config.apply_temp(ops[], ttl_sec, reason, actor, remote_confirm, token?)`
//! 7. `config.export_snapshot()` / `config.import_snapshot(json, actor, remote_confirm, token?)`
//! 8. `action.invoke(key, params, actor, remote_confirm, token?)`
//! 9. `tx.history(limit, filter?)`
//! 10. `tx.undo(tx_id, actor)`
//! 11. `tx.restore_to(tx_id, actor)`
//! 12. `skill.save(name, description, ops)` / `skill.run(name, actor, remote_confirm, token?)`
//! 13. `keybinding.set(action_or_skill, chord, scope, actor, remote_confirm, token?)` /
//!     `keybinding.conflicts(chord, scope)`

use crate::audit::{AuditEntry, AuditFilter, AuditStatus};
use crate::bus::{
    ApplyReceipt, ApplySubscriber, ConfigBus, ConfigSnapshot, OverrideMeta, PendingDeadManSwitch,
    PendingUndoToast, PersistedTtlEntry, RedactedConfigSnapshot, UndoConfigReceipt,
};
use crate::confirm::{
    canonical_action_hash, Actor, ConfigOp, ConfirmGate, LocalConfirmToken, PreviewBatch,
};
use crate::error::ConfigError;
use crate::keybindings::{
    KeyScope, KeybindingApplyFn, KeybindingConflictInfo, KeybindingEntry, KeybindingManager,
    KeybindingSetReceipt,
};
use crate::schema::{CapabilityKind, ConfigSchema, RiskLevel, SearchHit};
use crate::scope::AppScope;
use crate::skills::{SkillSpec, SkillStore};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sovereign_brain_core::epoch_now_ms;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, RwLock};
use std::time::Instant;

/// Pluggable handler callback for `use` / `control` capabilities invoked via `action.invoke`.
pub type ActionHandler = Arc<dyn Fn(&Value) -> Result<Value, String> + Send + Sync>;

/// Receipt returned by `action.invoke`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionInvokeReceipt {
    pub tx_id: String,
    pub key: String,
    pub kind: CapabilityKind,
    pub risk: RiskLevel,
    pub latency_ms: f64,
    pub result: Value,
}

/// Receipt returned by `skill.run` (0-token replay routed through [`ConfigBus`] + [`ConfirmGate`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkillRunReceipt {
    pub skill_name: String,
    pub tokens_used: u64,
    pub apply: ApplyReceipt,
}

/// Unified entry point combining [`ConfigBus`], [`KeybindingManager`], [`SkillStore`],
/// [`ConfirmGate`], and action handler registry.
pub struct DualIcebergEngine {
    bus: ConfigBus,
    keybindings: KeybindingManager,
    skills: SkillStore,
    actions: RwLock<HashMap<String, ActionHandler>>,
}

impl DualIcebergEngine {
    /// Opens a [`DualIcebergEngine`] for a single isolated [`AppScope`] and validated [`ConfigSchema`].
    pub fn open(scope: AppScope, schema: ConfigSchema) -> Result<Self, ConfigError> {
        let confirm_gate = Arc::new(ConfirmGate::new());
        let bus = ConfigBus::open(scope.clone(), schema, confirm_gate)?;
        let keybindings = KeybindingManager::new(scope.clone());
        let skills = SkillStore::new(scope);
        Ok(Self {
            bus,
            keybindings,
            skills,
            actions: RwLock::new(HashMap::new()),
        })
    }

    pub fn bus(&self) -> &ConfigBus {
        &self.bus
    }

    pub fn scope(&self) -> &AppScope {
        self.bus.scope()
    }

    pub fn schema(&self) -> &ConfigSchema {
        self.bus.schema()
    }

    pub fn confirm_gate(&self) -> &Arc<ConfirmGate> {
        self.bus.confirm_gate()
    }

    pub fn snapshot(&self) -> Arc<ConfigSnapshot> {
        self.bus.snapshot()
    }

    pub fn subscribe(&self, sub: ApplySubscriber) {
        self.bus.subscribe(sub);
    }

    pub fn set_keybinding_hook(&self, hook: KeybindingApplyFn) {
        self.keybindings.set_apply_hook(hook);
    }

    /// Registers a runtime handler for a `use` or `control` capability key.
    pub fn register_action(&self, key: impl Into<String>, handler: ActionHandler) {
        self.actions
            .write()
            .expect("actions lock poisoned")
            .insert(key.into(), handler);
    }

    /// Issues a one-shot local UI confirmation token bound to `ops_hash`.
    pub fn issue_local_confirm_token(
        &self,
        ops_hash: impl Into<String>,
        risk: RiskLevel,
        ttl_sec: u64,
    ) -> Result<LocalConfirmToken, ConfigError> {
        self.bus
            .confirm_gate()
            .issue_local_confirm_token(ops_hash, risk, ttl_sec)
    }

    // ------------------------------------------------------------------------
    // 1. capability.search(query, kind?)
    // ------------------------------------------------------------------------
    pub fn capability_search(
        &self,
        query: &str,
        kind: Option<CapabilityKind>,
        limit: Option<usize>,
    ) -> Vec<SearchHit> {
        self.bus.schema().search(query, kind, limit.unwrap_or(8))
    }

    // ------------------------------------------------------------------------
    // 2. capability.describe(keys[])
    // ------------------------------------------------------------------------
    pub fn capability_describe(&self, keys: &[String]) -> Result<Vec<Value>, ConfigError> {
        self.bus.describe_keys(keys)
    }

    // ------------------------------------------------------------------------
    // 3. config.list_modified()
    // ------------------------------------------------------------------------
    pub fn config_list_modified(&self) -> BTreeMap<String, OverrideMeta> {
        self.bus.list_modified()
    }

    // ------------------------------------------------------------------------
    // 4. config.preview(ops[])
    // ------------------------------------------------------------------------
    pub fn config_preview(&self, ops: &[ConfigOp]) -> Result<PreviewBatch, ConfigError> {
        self.bus.preview(ops)
    }

    // ------------------------------------------------------------------------
    // 5. config.apply(ops[], reason, actor, remote_confirm, token?)
    // ------------------------------------------------------------------------
    pub fn config_apply(
        &self,
        ops: &[ConfigOp],
        reason: &str,
        actor: &Actor,
        remote_confirm_flag: bool,
        confirm_token: Option<&str>,
    ) -> Result<ApplyReceipt, ConfigError> {
        self.bus
            .apply_ops(ops, reason, actor, remote_confirm_flag, confirm_token)
    }

    // ------------------------------------------------------------------------
    // 6. config.apply_temp(ops[], ttl_sec, reason, actor, remote_confirm, token?)
    // ------------------------------------------------------------------------
    #[allow(clippy::too_many_arguments)]
    pub fn config_apply_temp(
        &self,
        ops: &[ConfigOp],
        ttl_sec: u64,
        reason: &str,
        actor: &Actor,
        remote_confirm_flag: bool,
        confirm_token: Option<&str>,
    ) -> Result<ApplyReceipt, ConfigError> {
        self.bus.apply_temp_at(
            ops,
            ttl_sec,
            reason,
            actor,
            remote_confirm_flag,
            confirm_token,
            epoch_now_ms(),
        )
    }

    // ------------------------------------------------------------------------
    // 7. config.export_snapshot() / config.import_snapshot(...)
    // ------------------------------------------------------------------------
    pub fn config_export_snapshot(&self) -> RedactedConfigSnapshot {
        self.bus.export_snapshot()
    }

    pub fn config_import_snapshot(
        &self,
        raw_json: &str,
        actor: &Actor,
        remote_confirm_flag: bool,
        confirm_token: Option<&str>,
    ) -> Result<ApplyReceipt, ConfigError> {
        self.bus
            .import_snapshot(raw_json, actor, remote_confirm_flag, confirm_token)
    }

    // ------------------------------------------------------------------------
    // 8. action.invoke(key, params, actor, remote_confirm, token?)
    // ------------------------------------------------------------------------
    pub fn action_invoke(
        &self,
        key: &str,
        params: &Value,
        actor: &Actor,
        remote_confirm_flag: bool,
        confirm_token: Option<&str>,
    ) -> Result<ActionInvokeReceipt, ConfigError> {
        let started = Instant::now();
        let spec = self
            .bus
            .schema()
            .get(key)
            .ok_or_else(|| ConfigError::UnknownKey {
                key: key.to_string(),
            })?;
        if spec.kind == CapabilityKind::Config {
            return Err(ConfigError::ValidationFailed {
                key: key.to_string(),
                reason: "capability kind is config; use config.apply instead".to_string(),
            });
        }

        let ops_hash = canonical_action_hash(self.scope().app_id(), key, params);
        let approval = self.bus.confirm_gate().authorize(
            actor,
            spec.risk_level,
            &ops_hash,
            remote_confirm_flag,
            confirm_token,
            epoch_now_ms(),
        )?;

        let handler = self
            .actions
            .read()
            .expect("actions lock poisoned")
            .get(key)
            .cloned()
            .ok_or_else(|| ConfigError::ActionNotRegistered {
                key: key.to_string(),
            })?;

        match handler(params) {
            Ok(result) => {
                let latency_ms = started.elapsed().as_secs_f64() * 1000.0;
                let tx_id = self.bus.record_action_audit(
                    actor,
                    key,
                    spec.risk_level,
                    &approval.mode,
                    params,
                    &result,
                    AuditStatus::Ok,
                    latency_ms,
                )?;
                Ok(ActionInvokeReceipt {
                    tx_id,
                    key: key.to_string(),
                    kind: spec.kind,
                    risk: spec.risk_level,
                    latency_ms,
                    result,
                })
            }
            Err(reason) => {
                let latency_ms = started.elapsed().as_secs_f64() * 1000.0;
                let _ = self.bus.record_action_audit(
                    actor,
                    key,
                    spec.risk_level,
                    &approval.mode,
                    params,
                    &serde_json::json!({ "error": reason }),
                    AuditStatus::Failed,
                    latency_ms,
                );
                Err(ConfigError::ActionFailed {
                    key: key.to_string(),
                    reason,
                })
            }
        }
    }

    // ------------------------------------------------------------------------
    // 9. tx.history(limit, filter?)
    // ------------------------------------------------------------------------
    pub fn tx_history(
        &self,
        limit: Option<usize>,
        filter: Option<AuditFilter>,
    ) -> Result<Vec<AuditEntry>, ConfigError> {
        let mut f = filter.unwrap_or_default();
        if limit.is_some() {
            f.limit = limit;
        }
        self.bus.audit_log().query(&f)
    }

    // ------------------------------------------------------------------------
    // 10. tx.undo(tx_id, actor, remote_confirm?, token?)
    // ------------------------------------------------------------------------
    pub fn tx_undo(&self, tx_id: &str, actor: &Actor) -> Result<UndoConfigReceipt, ConfigError> {
        self.bus.undo_tx(tx_id, actor)
    }

    pub fn tx_undo_with_confirm(
        &self,
        tx_id: &str,
        actor: &Actor,
        remote_confirm_flag: bool,
        confirm_token: Option<&str>,
    ) -> Result<UndoConfigReceipt, ConfigError> {
        self.bus
            .undo_tx_with_confirm(tx_id, actor, remote_confirm_flag, confirm_token)
    }

    // ------------------------------------------------------------------------
    // 11. tx.restore_to(tx_id, actor, remote_confirm?, token?)
    // ------------------------------------------------------------------------
    pub fn tx_restore_to(
        &self,
        tx_id: &str,
        actor: &Actor,
    ) -> Result<UndoConfigReceipt, ConfigError> {
        self.bus.restore_to(tx_id, actor)
    }

    pub fn tx_restore_to_with_confirm(
        &self,
        tx_id: &str,
        actor: &Actor,
        remote_confirm_flag: bool,
        confirm_token: Option<&str>,
    ) -> Result<UndoConfigReceipt, ConfigError> {
        self.bus
            .restore_to_with_confirm(tx_id, actor, remote_confirm_flag, confirm_token)
    }

    // ------------------------------------------------------------------------
    // 12. skill.save(name, description, ops) / skill.run(name, actor, ...)
    // ------------------------------------------------------------------------
    pub fn skill_save(
        &self,
        name: &str,
        description: &str,
        ops: Vec<ConfigOp>,
    ) -> Result<SkillSpec, ConfigError> {
        // Validate every op against current Schema before persisting!
        let _ = self.bus.preview(&ops)?;
        self.skills.save(name, description, ops)
    }

    pub fn skill_list(&self) -> Result<Vec<SkillSpec>, ConfigError> {
        self.skills.list()
    }

    pub fn skill_run(
        &self,
        name: &str,
        actor: &Actor,
        remote_confirm_flag: bool,
        confirm_token: Option<&str>,
    ) -> Result<SkillRunReceipt, ConfigError> {
        let skill = self.skills.load(name)?;
        let apply = self.bus.apply_ops(
            &skill.ops,
            &format!("skill.run:{} (by={})", skill.name, actor.display_label()),
            actor,
            remote_confirm_flag,
            confirm_token,
        )?;
        Ok(SkillRunReceipt {
            skill_name: skill.name,
            tokens_used: 0,
            apply,
        })
    }

    // ------------------------------------------------------------------------
    // 13. keybinding.set(...) / keybinding.conflicts(...)
    // ------------------------------------------------------------------------
    #[allow(clippy::too_many_arguments)]
    pub fn keybinding_set(
        &self,
        action_or_skill: &str,
        chord: &str,
        scope: KeyScope,
        core_wake: bool,
        actor: &Actor,
        remote_confirm_flag: bool,
        confirm_token: Option<&str>,
    ) -> Result<KeybindingSetReceipt, ConfigError> {
        self.keybindings.set_binding(
            action_or_skill,
            chord,
            scope,
            core_wake,
            actor,
            self.bus.confirm_gate(),
            self.bus.audit_log(),
            remote_confirm_flag,
            confirm_token,
        )
    }

    pub fn keybinding_conflicts(
        &self,
        chord: &str,
        scope: KeyScope,
    ) -> Result<Vec<KeybindingConflictInfo>, ConfigError> {
        self.keybindings.detect_conflicts(chord, scope, None)
    }

    pub fn keybinding_list(&self) -> Result<BTreeMap<String, KeybindingEntry>, ConfigError> {
        self.keybindings.list()
    }

    // ------------------------------------------------------------------------
    // Maintenance & Safety Helpers
    // ------------------------------------------------------------------------
    pub fn confirm_deadman(&self, tx_id: &str) -> Result<PendingDeadManSwitch, ConfigError> {
        self.bus.confirm_pending_tx(tx_id)
    }

    pub fn reap_expired_deadman(&self, now_ms: u64) -> Result<Vec<String>, ConfigError> {
        self.bus.reap_expired_deadman_switches(now_ms)
    }

    pub fn reap_expired_ttls(&self, now_ms: u64) -> Result<Vec<String>, ConfigError> {
        self.bus.reap_expired_ttls(now_ms)
    }

    pub fn active_undo_toasts(&self, now_ms: u64) -> Vec<PendingUndoToast> {
        self.bus.active_undo_toasts(now_ms)
    }

    pub fn list_active_ttls(&self) -> Result<Vec<PersistedTtlEntry>, ConfigError> {
        self.bus.list_active_ttls()
    }

    pub fn clear_audit_log(
        &self,
        actor: &Actor,
        remote_confirm_flag: bool,
        confirm_token: Option<&str>,
    ) -> Result<(), ConfigError> {
        self.bus.audit_log().clear_log(
            actor,
            self.bus.confirm_gate(),
            remote_confirm_flag,
            confirm_token,
        )
    }
}
