//! Zero-token persisted Skill recipes (`apps/<app>/skills/<name>.json`, `0600`).
//!
//! Security invariants (`sovereign.dual-iceberg.v1` §0.5, §4.1 & §5.2):
//! - Skill filenames strictly pass [`validate_skill_name`] (zero path traversal).
//! - Stored strictly inside `apps/<app>/skills/<name>.json` (`0600` atomic write).
//! - Replaying a Skill costs 0 LLM tokens, yet still passes through `ConfigBus` + `ConfirmGate`
//!   so R2/R3 confirmation gates can never be bypassed by saving a high-risk skill.

use crate::confirm::ConfigOp;
use crate::error::ConfigError;
use crate::scope::{validate_skill_name, AppId, AppScope};
use serde::{Deserialize, Serialize};
use sovereign_brain_core::epoch_now_ms;
use sovereign_proto::validate_no_duplicate_keys;
use std::fs;

/// Canonical schema identifier for `apps/<app>/skills/<name>.json`.
pub const SKILL_SCHEMA: &str = "sovereign.dual-iceberg.skill.v1";

/// Maximum permitted file size for a single skill JSON file (128 KiB).
pub const MAX_SKILL_FILE_BYTES: u64 = 128 * 1024;

/// Zero-token reusable recipe composed of configuration operations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SkillSpec {
    pub schema: String,
    pub app: AppId,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub ops: Vec<ConfigOp>,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}

/// Per-app skill store strictly confined to `apps/<app>/skills/`.
#[derive(Debug, Clone)]
pub struct SkillStore {
    scope: AppScope,
}

impl SkillStore {
    pub fn new(scope: AppScope) -> Self {
        Self { scope }
    }

    /// Saves or updates a skill recipe atomically (`0600`).
    pub fn save(
        &self,
        name: &str,
        description: impl Into<String>,
        ops: Vec<ConfigOp>,
    ) -> Result<SkillSpec, ConfigError> {
        let safe_name = validate_skill_name(name)?;
        if ops.is_empty() {
            return Err(ConfigError::ValidationFailed {
                key: "ops".to_string(),
                reason: "skill must contain at least one operation".to_string(),
            });
        }
        let path = self.scope.skill_path(&safe_name)?;
        let now = epoch_now_ms();
        let created_at_ms = self
            .load(&safe_name)
            .ok()
            .map(|existing| existing.created_at_ms)
            .unwrap_or(now);

        let spec = SkillSpec {
            schema: SKILL_SCHEMA.to_string(),
            app: self.scope.app_id(),
            name: safe_name,
            description: description.into(),
            ops,
            created_at_ms,
            updated_at_ms: now,
        };
        let val = serde_json::to_value(&spec)?;
        let mut bytes = serde_json::to_vec_pretty(&val)?;
        bytes.push(b'\n');
        self.scope.write_scoped_0600(&path, &bytes)?;
        Ok(spec)
    }

    /// Loads a skill recipe by safe name.
    pub fn load(&self, name: &str) -> Result<SkillSpec, ConfigError> {
        let safe_name = validate_skill_name(name)?;
        let path = self.scope.skill_path(&safe_name)?;
        let Some(raw) = self.scope.read_scoped_0600(&path, MAX_SKILL_FILE_BYTES)? else {
            return Err(ConfigError::SkillNotFound { name: safe_name });
        };
        let text = std::str::from_utf8(&raw).map_err(|e| ConfigError::ValidationFailed {
            key: format!("skills/{safe_name}.json"),
            reason: format!("not valid UTF-8: {e}"),
        })?;
        validate_no_duplicate_keys(text).map_err(|e| ConfigError::ValidationFailed {
            key: format!("skills/{safe_name}.json"),
            reason: format!("duplicate/malformed JSON key: {e}"),
        })?;
        let spec: SkillSpec =
            serde_json::from_value(serde_json::from_str::<serde_json::Value>(text)?)?;
        Ok(spec)
    }

    /// Lists all saved skill names in deterministic sorted order.
    pub fn list(&self) -> Result<Vec<SkillSpec>, ConfigError> {
        let dir = self.scope.skills_dir();
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let mut names = Vec::new();
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let fname = entry.file_name();
            let Some(s) = fname.to_str() else {
                continue;
            };
            if let Some(stem) = s.strip_suffix(".json") {
                if validate_skill_name(stem).is_ok() {
                    names.push(stem.to_string());
                }
            }
        }
        names.sort_unstable();
        let mut out = Vec::with_capacity(names.len());
        for n in names {
            if let Ok(spec) = self.load(&n) {
                out.push(spec);
            }
        }
        Ok(out)
    }
}
