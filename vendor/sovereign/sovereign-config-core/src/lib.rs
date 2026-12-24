//! `sovereign-config-core`: lightweight, zero-new-dependency unified foundation for
//! `sovereign.dual-iceberg.v1` shared across `ori`, `emo`, `flx`, `mgo`, `sen`, and `jvs`.

#![forbid(unsafe_code)]

pub mod audit;
pub mod bus;
pub mod confirm;
pub mod engine;
pub mod error;
pub mod keybindings;
pub mod schema;
pub mod scope;
pub mod skills;

pub use audit::{
    clear_log_ops_hash, is_sensitive_key_name, redact_config_map, redact_sensitive_value,
    redact_text_secrets, AuditEntry, AuditFilter, AuditLog, AuditStatus, MAX_AUDIT_BYTES,
    MAX_AUDIT_ENTRIES,
};
pub use bus::{
    restore_to_ops_hash, undo_tx_ops_hash, ApplyReceipt, ApplySubscriber, ConfigBus,
    ConfigSnapshot, OverrideMeta, PendingDeadManSwitch, PendingUndoToast, PersistedTtlEntry,
    RedactedConfigSnapshot, SnapshotCell, UndoConfigReceipt, MAX_TTL_FILE_BYTES,
    SNAPSHOT_EXPORT_SCHEMA, TTL_STORE_SCHEMA, UNDO_TOAST_TTL_MS,
};
pub use confirm::{
    build_preview_batch, canonical_action_hash, canonical_json_value, canonical_ops_hash, Actor,
    ActorKind, ApprovalRecord, ConfigOp, ConfirmGate, LocalConfirmToken, PreviewBatch,
    PreviewDiffItem, DEFAULT_CONFIRM_TOKEN_TTL_SEC,
};
pub use engine::{ActionHandler, ActionInvokeReceipt, DualIcebergEngine, SkillRunReceipt};
pub use error::ConfigError;
pub use keybindings::{
    keybinding_ops_hash, ConflictLayer, KeyChord, KeyScope, KeybindingApplyFn,
    KeybindingConflictInfo, KeybindingEntry, KeybindingManager, KeybindingSetReceipt,
    KEYBINDINGS_SCHEMA, MAX_KEYBINDINGS_FILE_BYTES, OS_RESERVED_CHORDS,
};
pub use schema::{
    ApplyMode, CapabilityKind, CapabilitySpec, ConfigSchema, IcebergTier, RiskLevel,
    SchemaValidationReport, SearchHit, ValueType,
};
pub use scope::{
    explicit_sync_ops_hash, sync_theme_language_explicit, validate_skill_name, AppId, AppScope,
    ExplicitPrefsSyncReceipt,
};
pub use skills::{SkillSpec, SkillStore, MAX_SKILL_FILE_BYTES, SKILL_SCHEMA};
