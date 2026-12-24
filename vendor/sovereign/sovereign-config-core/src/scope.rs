//! Strictly isolated per-app storage boundary (`~/.config/sovereign/apps/<app>/`).
//!
//! Security invariants (`sovereign.dual-iceberg.v1` §4.1 & §6.6):
//! - Only the 6 whitelisted sovereign apps (`ori`, `emo`, `flx`, `mgo`, `sen`, `jvs`) are permitted.
//! - Each [`AppScope`] is bound to a single [`AppId`] and hard-forbids writing to any other
//!   `apps/<other>/` directory (`CrossAppWriteForbidden`) or escaping via `..` / symlinks.
//! - Cross-app access is limited strictly to:
//!   1. Read-only scanning of sibling `apps/<other>/keybindings.json` for global hotkey conflicts.
//!   2. Explicit human-confirmed [`sync_theme_language_explicit`] writing each target app in its
//!      own independent atomic `0600` transaction (never auto-linked).

use crate::confirm::{canonical_action_hash, Actor, ActorKind, ConfirmGate};
use crate::error::ConfigError;
use crate::schema::RiskLevel;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sovereign_brain_core::{
    ensure_dir_0700, epoch_now_ms, read_file_0600, resolve_sovereign_config_dir, write_atomic_0600,
    PrefsStore, SovereignLanguage, SovereignPrefs, SovereignTheme, SOVEREIGN_PREFS_SCHEMA,
};
use std::fmt;
use std::path::{Component, Path, PathBuf};
use std::str::FromStr;

/// Canonical 6 sovereign app identifiers permitted to own `apps/<app>/` directories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppId {
    Ori,
    Emo,
    Flx,
    Mgo,
    Sen,
    Jvs,
}

impl AppId {
    /// All 6 sovereign apps in canonical order.
    pub const ALL: [AppId; 6] = [
        AppId::Ori,
        AppId::Emo,
        AppId::Flx,
        AppId::Mgo,
        AppId::Sen,
        AppId::Jvs,
    ];

    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Ori => "ori",
            Self::Emo => "emo",
            Self::Flx => "flx",
            Self::Mgo => "mgo",
            Self::Sen => "sen",
            Self::Jvs => "jvs",
        }
    }
}

impl fmt::Display for AppId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for AppId {
    type Err = ConfigError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim() {
            "ori" => Ok(Self::Ori),
            "emo" => Ok(Self::Emo),
            "flx" => Ok(Self::Flx),
            "mgo" => Ok(Self::Mgo),
            "sen" => Ok(Self::Sen),
            "jvs" => Ok(Self::Jvs),
            other => Err(ConfigError::InvalidAppId {
                app: other.to_string(),
            }),
        }
    }
}

/// Validates a safe skill name (`[a-zA-Z0-9_-]`, 1..=64 chars, zero path traversal).
pub fn validate_skill_name(name: &str) -> Result<String, ConfigError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err(ConfigError::InvalidSkillName {
            name: name.to_string(),
            reason: "skill name must be 1..=64 ASCII characters".to_string(),
        });
    }
    if trimmed.starts_with('.') || trimmed.starts_with('-') {
        return Err(ConfigError::InvalidSkillName {
            name: name.to_string(),
            reason: "skill name must start with an alphanumeric character or '_'".to_string(),
        });
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(ConfigError::InvalidSkillName {
            name: name.to_string(),
            reason: "only [a-zA-Z0-9_-] characters are allowed".to_string(),
        });
    }
    Ok(trimmed.to_string())
}

/// Hard-isolated per-app filesystem scope bound to a single [`AppId`].
#[derive(Debug, Clone)]
pub struct AppScope {
    app_id: AppId,
    root_dir: PathBuf,
    app_dir: PathBuf,
}

impl AppScope {
    /// Opens an [`AppScope`] under the default `~/.config/sovereign` (or `SOVEREIGN_CONFIG_DIR`).
    pub fn open_default(app_id: AppId) -> Result<Self, ConfigError> {
        let root_dir = resolve_sovereign_config_dir()?;
        Ok(Self::in_root(app_id, root_dir))
    }

    /// Opens an [`AppScope`] rooted at an explicit sovereign config directory (e.g., isolated tests).
    pub fn in_root(app_id: AppId, root_dir: PathBuf) -> Self {
        let app_dir = root_dir.join("apps").join(app_id.as_str());
        Self {
            app_id,
            root_dir,
            app_dir,
        }
    }

    pub const fn app_id(&self) -> AppId {
        self.app_id
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    pub fn app_dir(&self) -> &Path {
        &self.app_dir
    }

    pub fn config_path(&self) -> PathBuf {
        self.app_dir.join("config.json")
    }

    pub fn keybindings_path(&self) -> PathBuf {
        self.app_dir.join("keybindings.json")
    }

    pub fn audit_path(&self) -> PathBuf {
        self.app_dir.join("audit.jsonl")
    }

    pub fn ttl_path(&self) -> PathBuf {
        self.app_dir.join("ttl.json")
    }

    pub fn skills_dir(&self) -> PathBuf {
        self.app_dir.join("skills")
    }

    pub fn skill_path(&self, name: &str) -> Result<PathBuf, ConfigError> {
        let safe = validate_skill_name(name)?;
        let path = self.skills_dir().join(format!("{safe}.json"));
        self.validate_write_path(&path)
    }

    /// Ensures `<root>/apps/<app>` (and `<root>/apps`) exist with strict `0700` permissions.
    pub fn ensure_app_dir_0700(&self) -> Result<(), ConfigError> {
        ensure_dir_0700(&self.app_dir)?;
        Ok(())
    }

    /// Hard path-resolution guard: verifies `target` lies strictly inside `apps/<self.app_id>/`
    /// with zero `..` traversal or cross-app writes. Returns `CrossAppWriteForbidden` otherwise.
    pub fn validate_write_path(&self, target: &Path) -> Result<PathBuf, ConfigError> {
        // Reject any `..` parent traversal lexically before normalization.
        for comp in target.components() {
            if matches!(comp, Component::ParentDir) {
                return Err(ConfigError::CrossAppWriteForbidden {
                    owner: self.app_id.to_string(),
                    path: target.display().to_string(),
                });
            }
        }

        let resolved = if target.is_absolute() {
            target.to_path_buf()
        } else {
            self.app_dir.join(target)
        };

        let expected_prefix = lexical_clean(&self.app_dir);
        let cleaned = lexical_clean(&resolved);

        if !cleaned.starts_with(&expected_prefix) || cleaned == expected_prefix {
            return Err(ConfigError::CrossAppWriteForbidden {
                owner: self.app_id.to_string(),
                path: target.display().to_string(),
            });
        }

        Ok(cleaned)
    }

    /// Atomically writes `bytes` (`0600`) to `target`, strictly enforcing [`validate_write_path`].
    pub fn write_scoped_0600(&self, target: &Path, bytes: &[u8]) -> Result<(), ConfigError> {
        let verified = self.validate_write_path(target)?;
        write_atomic_0600(&verified, bytes)?;
        Ok(())
    }

    /// Reads a `0600` file strictly within `apps/<self.app_id>/` (rejects cross-app reads!).
    pub fn read_scoped_0600(
        &self,
        target: &Path,
        max_bytes: u64,
    ) -> Result<Option<Vec<u8>>, ConfigError> {
        for comp in target.components() {
            if matches!(comp, Component::ParentDir) {
                return Err(ConfigError::CrossAppReadForbidden {
                    owner: self.app_id.to_string(),
                    target: target.display().to_string(),
                });
            }
        }
        let resolved = if target.is_absolute() {
            target.to_path_buf()
        } else {
            self.app_dir.join(target)
        };
        let expected_prefix = lexical_clean(&self.app_dir);
        let cleaned = lexical_clean(&resolved);
        if !cleaned.starts_with(&expected_prefix) || cleaned == expected_prefix {
            return Err(ConfigError::CrossAppReadForbidden {
                owner: self.app_id.to_string(),
                target: target.display().to_string(),
            });
        }
        Ok(read_file_0600(&cleaned, max_bytes)?)
    }

    /// Read-only list of sibling apps' `keybindings.json` paths (sole permitted cross-app read,
    /// used exclusively for global hotkey conflict scanning — NEVER written!).
    pub fn sibling_keybinding_paths_readonly(&self) -> Vec<(AppId, PathBuf)> {
        AppId::ALL
            .into_iter()
            .filter(|&other| other != self.app_id)
            .map(|other| {
                (
                    other,
                    self.root_dir
                        .join("apps")
                        .join(other.as_str())
                        .join("keybindings.json"),
                )
            })
            .collect()
    }
}

fn lexical_clean(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Receipt returned by [`sync_theme_language_explicit`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExplicitPrefsSyncReceipt {
    pub updated_apps: Vec<AppId>,
    pub theme: SovereignTheme,
    pub language: SovereignLanguage,
    pub synced_at_ms: u64,
}

/// Computes the canonical SHA-256 content hash for an explicit human-confirmed theme/language sync
/// across multiple apps (used to bind a one-shot [`crate::LocalConfirmToken`]).
pub fn explicit_sync_ops_hash(
    targets: &[AppId],
    theme: SovereignTheme,
    language: &SovereignLanguage,
) -> String {
    let mut app_names: Vec<&str> = targets.iter().map(AppId::as_str).collect();
    app_names.sort_unstable();
    app_names.dedup();
    canonical_action_hash(
        AppId::Jvs,
        "prefs.sync_theme_language_explicit",
        &json!({
            "targets": app_names,
            "theme": theme.as_str(),
            "language": language.as_code()
        }),
    )
}

/// Explicitly synchronizes theme and language across the specified sovereign apps.
///
/// Security invariants (`sovereign.dual-iceberg.v1` §4.1 & §6.6):
/// - NEVER triggered automatically when editing one app's settings.
/// - Requires `ActorKind::Human` AND a valid one-shot local `R2` confirmation token bound to the
///   exact `(targets, theme, language)` hash.
/// - Writes each target app's `apps/<app>/config.json` in its own independent `0600` transaction.
#[allow(clippy::too_many_arguments)]
pub fn sync_theme_language_explicit(
    root_dir: &Path,
    targets: &[AppId],
    theme: SovereignTheme,
    language: SovereignLanguage,
    actor: &Actor,
    confirm_gate: &ConfirmGate,
    remote_confirm_flag: bool,
    confirm_token: Option<&str>,
) -> Result<ExplicitPrefsSyncReceipt, ConfigError> {
    if actor.kind != ActorKind::Human {
        return Err(ConfigError::RemoteConfirmForbidden {
            risk: "R2".to_string(),
            reason: "explicit cross-app theme/language sync requires a human actor".to_string(),
        });
    }

    let target_list: Vec<AppId> = if targets.is_empty() {
        AppId::ALL.to_vec()
    } else {
        targets.to_vec()
    };

    let ops_hash = explicit_sync_ops_hash(&target_list, theme, &language);
    let now_ms = epoch_now_ms();
    confirm_gate.authorize(
        actor,
        RiskLevel::R2,
        &ops_hash,
        remote_confirm_flag,
        confirm_token,
        now_ms,
    )?;

    let store = PrefsStore::in_dir(root_dir.to_path_buf());
    let prefs = SovereignPrefs {
        schema: SOVEREIGN_PREFS_SCHEMA.to_string(),
        language: language.clone(),
        theme,
        updated_at_ms: now_ms,
    };

    let mut updated = Vec::with_capacity(target_list.len());
    for app in target_list {
        store.save_app_prefs_atomic(app.as_str(), &prefs)?;
        updated.push(app);
    }

    Ok(ExplicitPrefsSyncReceipt {
        updated_apps: updated,
        theme,
        language,
        synced_at_ms: now_ms,
    })
}
