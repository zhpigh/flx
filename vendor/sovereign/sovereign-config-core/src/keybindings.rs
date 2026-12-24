//! Unified cross-platform keybindings manager (`sovereign.dual-iceberg.v1` §4.7).
//!
//! - Normalizes cross-platform chords using semantic `Mod` (macOS `⌘` / Win&Linux `Ctrl`).
//! - Three-layer conflict detection before persistence:
//!   1. OS core reserved chords (`Mod+Q`, `Mod+Tab`, `Mod+Space`, `Mod+C`, `Mod+V`, `Mod+X`,
//!      `Mod+A`, `Mod+Z`, `Mod+H`, `Mod+M`) → hard-blocked.
//!   2. Same-app existing bindings → conflict reported; overwriting upgrades risk from `R1` to `R2`.
//!   3. `global` scope ONLY → read-only scan across sibling `~/.config/sovereign/apps/<other>/keybindings.json`
//!      (NEVER modifies other apps!). `app` scope is 100% independent with zero cross-app conflicts.
//! - Callback registration failure automatically rolls back the persisted binding and restores old key.

use crate::audit::{AuditEntry, AuditLog, AuditStatus};
use crate::confirm::{canonical_action_hash, Actor, ConfirmGate};
use crate::error::ConfigError;
use crate::schema::{ApplyMode, RiskLevel};
use crate::scope::{AppId, AppScope};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sovereign_brain_core::{epoch_now_ms, quarantine_corrupt_file_0600, read_file_0600};
use sovereign_proto::validate_no_duplicate_keys;
use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;
use std::sync::{Arc, RwLock};

/// Maximum permitted file size for `keybindings.json` (128 KiB).
pub const MAX_KEYBINDINGS_FILE_BYTES: u64 = 128 * 1024;

/// Canonical schema identifier for `apps/<app>/keybindings.json`.
pub const KEYBINDINGS_SCHEMA: &str = "sovereign.dual-iceberg.keybindings.v1";

/// OS-reserved chords hard-blocked by default (`sovereign.dual-iceberg.v1` §4.7).
pub const OS_RESERVED_CHORDS: &[&str] = &[
    "Mod+Q",
    "Mod+Tab",
    "Mod+Space",
    "Mod+C",
    "Mod+V",
    "Mod+X",
    "Mod+A",
    "Mod+Z",
    "Mod+H",
    "Mod+M",
];

/// Keybinding scope (`app` = instant in-window, `global` = system-wide rebind).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyScope {
    App,
    Global,
}

impl KeyScope {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Global => "global",
        }
    }

    pub const fn apply_mode(&self) -> ApplyMode {
        match self {
            Self::App => ApplyMode::Instant,
            Self::Global => ApplyMode::Rebind,
        }
    }
}

impl FromStr for KeyScope {
    type Err = ConfigError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "app" | "local" | "window" => Ok(Self::App),
            "global" | "system" => Ok(Self::Global),
            other => Err(ConfigError::ValidationFailed {
                key: "scope".to_string(),
                reason: format!("invalid keybinding scope {other:?}; expected app or global"),
            }),
        }
    }
}

/// Normalized cross-platform key chord (`Mod` + `Ctrl` + `Alt` + `Shift` + primary key).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct KeyChord {
    pub mod_key: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: String,
}

impl KeyChord {
    /// Parses and normalizes chord syntax such as `"Mod+K"`, `"⌘K"`, `"Alt+Cmd+G"`, `"⌥⌘M"`.
    pub fn parse(raw: &str) -> Result<Self, ConfigError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(ConfigError::ValidationFailed {
                key: "chord".to_string(),
                reason: "key chord cannot be empty".to_string(),
            });
        }

        // Expand compact macOS glyph prefixes (e.g. "⌥⌘M", "⌘K", "⇧⌘P") into `+`-delimited parts.
        let expanded = trimmed
            .replace('⌘', "Mod+")
            .replace('⌥', "Alt+")
            .replace('⇧', "Shift+")
            .replace('⌃', "Ctrl+");

        let mut mod_key = false;
        let mut ctrl = false;
        let mut alt = false;
        let mut shift = false;
        let mut primary: Option<String> = None;

        for part in expanded.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            match part.to_ascii_lowercase().as_str() {
                "mod" | "cmd" | "command" | "super" | "meta" => mod_key = true,
                "ctrl" | "control" => ctrl = true,
                "alt" | "opt" | "option" => alt = true,
                "shift" => shift = true,
                key_raw => {
                    if primary.is_some() {
                        return Err(ConfigError::ValidationFailed {
                            key: "chord".to_string(),
                            reason: format!(
                                "multiple primary keys in chord {raw:?}; expected exactly one"
                            ),
                        });
                    }
                    primary = Some(normalize_primary_key(key_raw)?);
                }
            }
        }

        let Some(key) = primary else {
            return Err(ConfigError::ValidationFailed {
                key: "chord".to_string(),
                reason: format!("chord {raw:?} is missing a primary key"),
            });
        };

        Ok(Self {
            mod_key,
            ctrl,
            alt,
            shift,
            key,
        })
    }

    /// Canonical string form (deterministic modifier ordering: `Ctrl+Alt+Shift+Mod+<Key>`).
    pub fn canonical(&self) -> String {
        let mut parts = Vec::with_capacity(5);
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        if self.mod_key {
            parts.push("Mod");
        }
        parts.push(self.key.as_str());
        parts.join("+")
    }

    /// Returns `true` if this chord matches one of the hard-blocked OS core shortcuts.
    pub fn is_os_reserved(&self) -> bool {
        let canon = self.canonical();
        OS_RESERVED_CHORDS.contains(&canon.as_str())
    }
}

impl fmt::Display for KeyChord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.canonical())
    }
}

fn normalize_primary_key(raw: &str) -> Result<String, ConfigError> {
    let lower = raw.trim().to_ascii_lowercase();
    let normalized = match lower.as_str() {
        "esc" | "escape" => "Escape".to_string(),
        "tab" => "Tab".to_string(),
        "space" | "spacebar" => "Space".to_string(),
        "enter" | "return" => "Enter".to_string(),
        "backspace" => "Backspace".to_string(),
        "delete" | "del" => "Delete".to_string(),
        "up" | "arrowup" => "Up".to_string(),
        "down" | "arrowdown" => "Down".to_string(),
        "left" | "arrowleft" => "Left".to_string(),
        "right" | "arrowright" => "Right".to_string(),
        "," | "comma" => ",".to_string(),
        "." | "period" => ".".to_string(),
        "/" | "slash" => "/".to_string(),
        s if s.len() == 1 && s.bytes().all(|b| b.is_ascii_alphanumeric()) => s.to_ascii_uppercase(),
        s if s.starts_with('f')
            && s.len() >= 2
            && s.len() <= 3
            && s[1..].parse::<u8>().is_ok_and(|n| (1..=24).contains(&n)) =>
        {
            s.to_ascii_uppercase()
        }
        other => {
            return Err(ConfigError::ValidationFailed {
                key: "chord".to_string(),
                reason: format!("unsupported primary key {other:?}"),
            });
        }
    };
    Ok(normalized)
}

/// Single persisted keybinding entry inside `apps/<app>/keybindings.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeybindingEntry {
    pub action_or_skill: String,
    pub chord: String,
    pub scope: KeyScope,
    #[serde(default)]
    pub core_wake: bool,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct KeybindingsDoc {
    schema: String,
    app: AppId,
    updated_at_ms: u64,
    bindings: BTreeMap<String, KeybindingEntry>,
}

/// Conflict category detected during keybinding validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictLayer {
    OsReserved,
    SameApp,
    CrossAppGlobal,
}

/// Detailed keybinding conflict entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeybindingConflictInfo {
    pub layer: ConflictLayer,
    pub app: Option<AppId>,
    pub existing_action: String,
    pub chord: String,
    pub scope: KeyScope,
    pub detail: String,
}

/// Receipt returned when a keybinding is updated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeybindingSetReceipt {
    pub tx_id: String,
    pub action_or_skill: String,
    pub chord: String,
    pub scope: KeyScope,
    pub risk: RiskLevel,
    pub apply_mode: ApplyMode,
    pub cross_app_conflicts: Vec<KeybindingConflictInfo>,
}

/// Callback executed to bind/rebind a shortcut with the OS or UI layer.
pub type KeybindingApplyFn =
    Arc<dyn Fn(&KeybindingEntry, Option<&KeybindingEntry>) -> Result<(), String> + Send + Sync>;

/// Canonical ops hash for a keybinding mutation (binds local `R2` confirmation token).
pub fn keybinding_ops_hash(
    app: AppId,
    action_or_skill: &str,
    chord: &str,
    scope: KeyScope,
) -> String {
    canonical_action_hash(
        app,
        "keybinding.set",
        &json!({
            "action_or_skill": action_or_skill,
            "chord": chord,
            "scope": scope.as_str(),
        }),
    )
}

/// Per-app keybinding manager with 3-layer conflict detection and automatic failure rollback.
pub struct KeybindingManager {
    scope: AppScope,
    apply_hook: RwLock<Option<KeybindingApplyFn>>,
}

impl KeybindingManager {
    pub fn new(scope: AppScope) -> Self {
        Self {
            scope,
            apply_hook: RwLock::new(None),
        }
    }

    pub fn set_apply_hook(&self, hook: KeybindingApplyFn) {
        *self.apply_hook.write().expect("keybinding hook poisoned") = Some(hook);
    }

    /// Loads current app's keybindings from `apps/<app>/keybindings.json`.
    pub fn list(&self) -> Result<BTreeMap<String, KeybindingEntry>, ConfigError> {
        let doc = self.load_doc()?;
        Ok(doc.bindings)
    }

    fn load_doc(&self) -> Result<KeybindingsDoc, ConfigError> {
        let default_doc = || KeybindingsDoc {
            schema: KEYBINDINGS_SCHEMA.to_string(),
            app: self.scope.app_id(),
            updated_at_ms: 0,
            bindings: BTreeMap::new(),
        };
        let path = self.scope.keybindings_path();
        let Some(raw) = self
            .scope
            .read_scoped_0600(&path, MAX_KEYBINDINGS_FILE_BYTES)?
        else {
            return Ok(default_doc());
        };
        let parsed = (|| -> Result<KeybindingsDoc, ConfigError> {
            let text = std::str::from_utf8(&raw).map_err(|e| ConfigError::ValidationFailed {
                key: "keybindings.json".to_string(),
                reason: format!("not valid UTF-8: {e}"),
            })?;
            validate_no_duplicate_keys(text).map_err(|e| ConfigError::ValidationFailed {
                key: "keybindings.json".to_string(),
                reason: format!("duplicate/malformed JSON key: {e}"),
            })?;
            let doc: KeybindingsDoc =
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

    fn save_doc(&self, doc: &KeybindingsDoc) -> Result<(), ConfigError> {
        let val = serde_json::to_value(doc)?;
        let mut bytes = serde_json::to_vec_pretty(&val)?;
        bytes.push(b'\n');
        self.scope
            .write_scoped_0600(&self.scope.keybindings_path(), &bytes)
    }

    /// Three-layer read-only conflict scanner (`§4.7`):
    /// - Layer 1: OS core reserved chords.
    /// - Layer 2: Same-app existing bindings (for the same or conflicting scope).
    /// - Layer 3: When `scope == KeyScope::Global`, read-only scan of sibling apps'
    ///   `apps/<other>/keybindings.json` for `scope == Global` collisions.
    ///   When `scope == KeyScope::App`, NEVER reports cross-app conflicts!
    pub fn detect_conflicts(
        &self,
        raw_chord: &str,
        scope: KeyScope,
        ignore_action: Option<&str>,
    ) -> Result<Vec<KeybindingConflictInfo>, ConfigError> {
        let parsed = KeyChord::parse(raw_chord)?;
        let canon = parsed.canonical();
        let mut conflicts = Vec::new();

        // Layer 1: OS reserved chords.
        if parsed.is_os_reserved() {
            conflicts.push(KeybindingConflictInfo {
                layer: ConflictLayer::OsReserved,
                app: None,
                existing_action: "os.reserved".to_string(),
                chord: canon.clone(),
                scope,
                detail: format!("系统核心保留快捷键 {canon} 不允许覆盖"),
            });
        }

        // Layer 2: Same-app bindings.
        let own = self.load_doc()?;
        for entry in own.bindings.values() {
            if ignore_action.is_some_and(|a| a == entry.action_or_skill) {
                continue;
            }
            if entry.chord.eq_ignore_ascii_case(&canon) {
                conflicts.push(KeybindingConflictInfo {
                    layer: ConflictLayer::SameApp,
                    app: Some(self.scope.app_id()),
                    existing_action: entry.action_or_skill.clone(),
                    chord: canon.clone(),
                    scope: entry.scope,
                    detail: format!(
                        "本软件已有功能 {} 使用快捷键 {canon}",
                        entry.action_or_skill
                    ),
                });
            }
        }

        // Layer 3: Cross-app global-only read-only scan (strictly zero writes to siblings!).
        if scope == KeyScope::Global {
            for (sibling_app, sibling_path) in self.scope.sibling_keybinding_paths_readonly() {
                let Ok(Some(raw)) = read_file_0600(&sibling_path, MAX_KEYBINDINGS_FILE_BYTES)
                else {
                    continue;
                };
                let Ok(text) = std::str::from_utf8(&raw) else {
                    continue;
                };
                let Ok(val) = serde_json::from_str::<serde_json::Value>(text) else {
                    continue;
                };
                let Ok(sdoc) = serde_json::from_value::<KeybindingsDoc>(val) else {
                    continue;
                };
                for entry in sdoc.bindings.values() {
                    if entry.scope == KeyScope::Global && entry.chord.eq_ignore_ascii_case(&canon) {
                        conflicts.push(KeybindingConflictInfo {
                            layer: ConflictLayer::CrossAppGlobal,
                            app: Some(sibling_app),
                            existing_action: entry.action_or_skill.clone(),
                            chord: canon.clone(),
                            scope: KeyScope::Global,
                            detail: format!(
                                "与 {sibling_app} 的全局快捷键 {} 冲突（仅只读提醒，绝不修改其他软件）",
                                entry.action_or_skill
                            ),
                        });
                    }
                }
            }
        }

        Ok(conflicts)
    }

    /// Sets or updates a keybinding with risk escalation (`R1` default, `R2` on overwrite or
    /// core global wake key replacement), OS-reserved hard block, and automatic rollback on hook failure.
    #[allow(clippy::too_many_arguments)]
    pub fn set_binding(
        &self,
        action_or_skill: &str,
        raw_chord: &str,
        scope: KeyScope,
        core_wake: bool,
        actor: &Actor,
        confirm_gate: &ConfirmGate,
        audit_log: &AuditLog,
        remote_confirm_flag: bool,
        confirm_token: Option<&str>,
    ) -> Result<KeybindingSetReceipt, ConfigError> {
        let start = std::time::Instant::now();
        let action_trimmed = action_or_skill.trim();
        if action_trimmed.is_empty() {
            return Err(ConfigError::ValidationFailed {
                key: "action_or_skill".to_string(),
                reason: "action_or_skill cannot be empty".to_string(),
            });
        }

        let parsed = KeyChord::parse(raw_chord)?;
        let canon = parsed.canonical();

        // Layer 1 hard block: OS reserved shortcuts.
        if parsed.is_os_reserved() {
            return Err(ConfigError::KeybindingConflict {
                chord: canon.clone(),
                reason: format!("OS core reserved shortcut {canon} is blocked"),
            });
        }

        let conflicts = self.detect_conflicts(&canon, scope, Some(action_trimmed))?;
        let cross_app_conflicts: Vec<KeybindingConflictInfo> = conflicts
            .iter()
            .filter(|c| c.layer == ConflictLayer::CrossAppGlobal)
            .cloned()
            .collect();
        let same_app_overwrite = conflicts.iter().any(|c| c.layer == ConflictLayer::SameApp);

        let old_doc = self.load_doc()?;
        let prev_entry = old_doc.bindings.get(action_trimmed).cloned();
        let replacing_core_global = (core_wake && scope == KeyScope::Global)
            || prev_entry
                .as_ref()
                .is_some_and(|e| e.core_wake && e.scope == KeyScope::Global);

        // Risk escalation: ordinary binding = R1; overwriting existing key, cross-app global conflict,
        // or replacing core global wake key = R2.
        let required_risk =
            if same_app_overwrite || !cross_app_conflicts.is_empty() || replacing_core_global {
                RiskLevel::R2
            } else {
                RiskLevel::R1
            };

        let ops_hash = keybinding_ops_hash(self.scope.app_id(), action_trimmed, &canon, scope);
        let now_ms = epoch_now_ms();
        let approval = confirm_gate.authorize(
            actor,
            required_risk,
            &ops_hash,
            remote_confirm_flag,
            confirm_token,
            now_ms,
        )?;

        let new_entry = KeybindingEntry {
            action_or_skill: action_trimmed.to_string(),
            chord: canon.clone(),
            scope,
            core_wake: core_wake || prev_entry.as_ref().is_some_and(|e| e.core_wake),
            updated_at_ms: now_ms,
        };

        let mut new_doc = old_doc.clone();
        // If overwriting another action's chord in the same app, unbind the old colliding action.
        if same_app_overwrite {
            new_doc
                .bindings
                .retain(|k, v| k == action_trimmed || !v.chord.eq_ignore_ascii_case(&canon));
        }
        new_doc
            .bindings
            .insert(action_trimmed.to_string(), new_entry.clone());
        new_doc.updated_at_ms = now_ms;

        // Persist atomically before invoking hook; on hook failure, automatically roll back!
        self.save_doc(&new_doc)?;

        let hook_opt = self
            .apply_hook
            .read()
            .expect("keybinding hook poisoned")
            .clone();
        if let Some(hook) = hook_opt {
            if let Err(err_msg) = hook(&new_entry, prev_entry.as_ref()) {
                // Automatic rollback of disk state & previous OS binding.
                let _ = self.save_doc(&old_doc);
                if let Some(ref prev) = prev_entry {
                    let _ = hook(prev, Some(&new_entry));
                }
                let tx_id = format!("tx-kb-{now_ms}");
                let _ = audit_log.append(AuditEntry {
                    ts: now_ms,
                    id: tx_id.clone(),
                    app: self.scope.app_id(),
                    actor_kind: actor.kind,
                    actor_detail: actor.detail.clone(),
                    kind: "keybinding".to_string(),
                    action: format!("keybinding.set:{action_trimmed}"),
                    summary: format!("绑定快捷键 {canon} 失败并已自动回滚旧键：{err_msg}"),
                    risk: required_risk,
                    approval: approval.mode,
                    before: serde_json::to_value(&prev_entry).unwrap_or(Value::Null),
                    after: serde_json::to_value(&new_entry).unwrap_or(Value::Null),
                    status: AuditStatus::RolledBack,
                    latency_ms: start.elapsed().as_secs_f64() * 1000.0,
                    reversible: false,
                    trace_id: tx_id,
                    restore_to: None,
                });
                return Err(ConfigError::ApplyFailed {
                    reason: format!("keybinding registration failed ({err_msg}); rolled back"),
                });
            }
        }

        let tx_id = format!("tx-kb-{now_ms}");
        let is_noop_rebind = prev_entry
            .as_ref()
            .is_some_and(|p| p.chord == new_entry.chord && p.scope == new_entry.scope);
        if !is_noop_rebind {
            audit_log.append(AuditEntry {
                ts: now_ms,
                id: tx_id.clone(),
                app: self.scope.app_id(),
                actor_kind: actor.kind,
                actor_detail: actor.detail.clone(),
                kind: "keybinding".to_string(),
                action: format!("keybinding.set:{action_trimmed}"),
                summary: format!("已将 {action_trimmed} 绑定到 {canon} ({})", scope.as_str()),
                risk: required_risk,
                approval: approval.mode,
                before: serde_json::to_value(&prev_entry).unwrap_or(Value::Null),
                after: serde_json::to_value(&new_entry).unwrap_or(Value::Null),
                status: AuditStatus::Ok,
                latency_ms: start.elapsed().as_secs_f64() * 1000.0,
                reversible: true,
                trace_id: tx_id.clone(),
                restore_to: None,
            })?;
        }

        Ok(KeybindingSetReceipt {
            tx_id,
            action_or_skill: action_trimmed.to_string(),
            chord: canon,
            scope,
            risk: required_risk,
            apply_mode: scope.apply_mode(),
            cross_app_conflicts,
        })
    }
}
