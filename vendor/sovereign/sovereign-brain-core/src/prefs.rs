//! Unified cross-app language and appearance preferences (`sovereign.prefs.v1`) and shared
//! 4-language i18n dictionary (`zh-CN`, `en`, `ja`, `ko`) for all 6 sovereign apps
//! (`ori`, `emo`, `flx`, `mgo`, `sen`, `jvs`).
//!
//! Storage invariants:
//! - Persists atomically with `0600` permissions in `~/.config/sovereign/prefs.json`
//!   (same independent directory as `brains.json`; survives single-app uninstall and is
//!   install-order independent).
//! - Rejects symlinks and insecure permissions via `read_file_0600` (`O_NOFOLLOW` + `fstat`)
//!   and `write_atomic_0600`.
//! - Exposes lightweight `prefs_mtime_ms()` for sub-millisecond cross-app hot-sync polling.

use crate::error::BrainError;
use crate::store::{
    quarantine_corrupt_file_0600, read_file_0600, resolve_sovereign_config_dir, write_atomic_0600,
};
use crate::types::epoch_now_ms;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sovereign_proto::validate_no_duplicate_keys;
use std::collections::BTreeMap;
use std::fmt;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

/// Canonical schema identifier for `~/.config/sovereign/prefs.json`.
pub const SOVEREIGN_PREFS_SCHEMA: &str = "sovereign.prefs.v1";

/// Canonical schema identifier for per-app isolated `~/.config/sovereign/apps/<app>/config.json`.
pub const SOVEREIGN_APP_CONFIG_SCHEMA: &str = "sovereign.dual-iceberg.config.v1";

/// Whitelist of the 6 sovereign apps permitted to own isolated `apps/<app>/` storage.
pub const VALID_SOVEREIGN_APPS: [&str; 6] = ["ori", "emo", "flx", "mgo", "sen", "jvs"];

/// Validates and canonicalizes an app identifier against [`VALID_SOVEREIGN_APPS`].
pub fn validate_app_id(app_id: &str) -> Result<&'static str, BrainError> {
    match app_id.trim() {
        "ori" => Ok("ori"),
        "emo" => Ok("emo"),
        "flx" => Ok("flx"),
        "mgo" => Ok("mgo"),
        "sen" => Ok("sen"),
        "jvs" => Ok("jvs"),
        other => Err(BrainError::InvalidArgument(format!(
            "invalid sovereign app_id {other:?}; expected one of: {}",
            VALID_SOVEREIGN_APPS.join(", ")
        ))),
    }
}

/// Maximum permitted file size for `prefs.json` (64 KiB).
pub const MAX_PREFS_FILE_BYTES: u64 = 64 * 1024;

/// Maximum permitted file size for `apps/<app>/config.json` (256 KiB).
pub const MAX_APP_CONFIG_FILE_BYTES: u64 = 256 * 1024;

/// Core 4 locales verified for 100% key completeness.
pub const CORE_I18N_LOCALES: [&str; 4] = ["zh-CN", "en", "ja", "ko"];

/// Unified language preference (`system`, built-in locales, or extended BCP-47 tag).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub enum SovereignLanguage {
    #[default]
    System,
    ZhCn,
    ZhTw,
    En,
    Ja,
    Ko,
    Other(String),
}

impl SovereignLanguage {
    pub fn as_code(&self) -> &str {
        match self {
            Self::System => "system",
            Self::ZhCn => "zh-CN",
            Self::ZhTw => "zh-TW",
            Self::En => "en",
            Self::Ja => "ja",
            Self::Ko => "ko",
            Self::Other(tag) => tag.as_str(),
        }
    }

    /// Mother-tongue self-name displayed in language selectors so users can always find their
    /// own language even after accidentally switching to another script.
    pub fn native_label(&self) -> &str {
        match self {
            Self::System => "跟随系统",
            Self::ZhCn => "简体中文",
            Self::ZhTw => "繁體中文",
            Self::En => "English",
            Self::Ja => "日本語",
            Self::Ko => "한국어",
            Self::Other(tag) => tag.as_str(),
        }
    }

    /// Localized label for the `system` auto-follow item (all concrete languages stay in their
    /// native self-name).
    pub fn system_option_label(effective_locale: &str) -> &'static str {
        match normalize_core_locale(effective_locale) {
            "zh-CN" => "跟随系统",
            "ja" => "システムに従う",
            "ko" => "시스템 설정 따르기",
            _ => "Follow System",
        }
    }

    /// Resolves `System` or any BCP-47 language tag to one of the 4 core locales
    /// (`zh-CN`, `en`, `ja`, `ko`), falling back cleanly to `en`.
    pub fn resolve_effective_locale(&self, system_locale: &str) -> &'static str {
        match self {
            Self::System => normalize_core_locale(system_locale),
            Self::ZhCn | Self::ZhTw => "zh-CN",
            Self::En => "en",
            Self::Ja => "ja",
            Self::Ko => "ko",
            Self::Other(tag) => normalize_core_locale(tag),
        }
    }

    /// Standard ordered list of selector options `(code, mother-tongue label)`.
    pub fn selector_options(effective_locale: &str) -> Vec<(&'static str, &'static str)> {
        vec![
            ("system", Self::system_option_label(effective_locale)),
            ("zh-CN", "简体中文"),
            ("zh-TW", "繁體中文"),
            ("en", "English"),
            ("ja", "日本語"),
            ("ko", "한국어"),
        ]
    }
}

impl fmt::Display for SovereignLanguage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_code())
    }
}

impl FromStr for SovereignLanguage {
    type Err = BrainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return Err(BrainError::InvalidArgument(
                "language tag cannot be empty".to_string(),
            ));
        }
        if trimmed.len() > 35
            || !trimmed
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return Err(BrainError::InvalidArgument(format!(
                "invalid BCP-47 language tag: {trimmed:?}"
            )));
        }
        let lower = trimmed.to_ascii_lowercase().replace('_', "-");
        match lower.as_str() {
            "system" | "auto" => Ok(Self::System),
            "zh" | "zh-cn" | "zh-hans" | "zh-hans-cn" | "zh-sg" => Ok(Self::ZhCn),
            "zh-tw" | "zh-hk" | "zh-mo" | "zh-hant" | "zh-hant-tw" => Ok(Self::ZhTw),
            "en" | "en-us" | "en-gb" => Ok(Self::En),
            "ja" | "ja-jp" => Ok(Self::Ja),
            "ko" | "ko-kr" => Ok(Self::Ko),
            _ => Ok(Self::Other(trimmed.replace('_', "-"))),
        }
    }
}

impl Serialize for SovereignLanguage {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_code())
    }
}

impl<'de> Deserialize<'de> for SovereignLanguage {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::from_str(&raw).map_err(serde::de::Error::custom)
    }
}

/// Strict 3-state appearance preference shared across all 6 apps (`system` / `light` / `dark`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SovereignTheme {
    #[default]
    System,
    Light,
    Dark,
}

impl SovereignTheme {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

impl fmt::Display for SovereignTheme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for SovereignTheme {
    type Err = BrainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "system" | "auto" => Ok(Self::System),
            "light" => Ok(Self::Light),
            "dark" => Ok(Self::Dark),
            other => Err(BrainError::InvalidArgument(format!(
                "unknown theme {other:?}; expected system, light, or dark"
            ))),
        }
    }
}

/// Top-level shared preferences document (`~/.config/sovereign/prefs.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SovereignPrefs {
    #[serde(default = "default_prefs_schema")]
    pub schema: String,
    #[serde(default)]
    pub language: SovereignLanguage,
    #[serde(default)]
    pub theme: SovereignTheme,
    #[serde(default = "epoch_now_ms")]
    pub updated_at_ms: u64,
}

fn default_prefs_schema() -> String {
    SOVEREIGN_PREFS_SCHEMA.to_string()
}

impl Default for SovereignPrefs {
    fn default() -> Self {
        Self {
            schema: SOVEREIGN_PREFS_SCHEMA.to_string(),
            language: SovereignLanguage::System,
            theme: SovereignTheme::System,
            updated_at_ms: epoch_now_ms(),
        }
    }
}

impl SovereignPrefs {
    pub fn validate(&self) -> Result<(), BrainError> {
        if self.schema != SOVEREIGN_PREFS_SCHEMA {
            return Err(BrainError::InvalidArgument(format!(
                "unsupported prefs schema {:?}; expected {:?}",
                self.schema, SOVEREIGN_PREFS_SCHEMA
            )));
        }
        Ok(())
    }

    pub fn touch(&mut self) {
        self.updated_at_ms = epoch_now_ms();
    }
}

/// Scoped reader/writer for `prefs.json` in a sovereign config directory.
#[derive(Debug, Clone)]
pub struct PrefsStore {
    config_dir: PathBuf,
    prefs_path: PathBuf,
}

impl PrefsStore {
    pub fn open_default() -> Result<Self, BrainError> {
        let dir = resolve_sovereign_config_dir()?;
        Ok(Self::in_dir(dir))
    }

    pub fn in_dir(config_dir: PathBuf) -> Self {
        let prefs_path = config_dir.join("prefs.json");
        Self {
            config_dir,
            prefs_path,
        }
    }

    pub fn config_dir(&self) -> &Path {
        &self.config_dir
    }

    pub fn prefs_path(&self) -> &Path {
        &self.prefs_path
    }

    /// Loads `prefs.json` enforcing `O_NOFOLLOW`, `fstat` (`0600`), duplicate-key rejection, and
    /// schema validation. Returns `SovereignPrefs::default()` when the file does not exist yet
    /// (or after safely quarantining a corrupted `0600` file to `prefs.json.corrupt.<epoch_ms>`).
    pub fn load_prefs(&self) -> Result<SovereignPrefs, BrainError> {
        let Some(raw) = read_file_0600(&self.prefs_path, MAX_PREFS_FILE_BYTES)? else {
            return Ok(SovereignPrefs::default());
        };
        let parsed = (|| -> Result<SovereignPrefs, BrainError> {
            let text = std::str::from_utf8(&raw).map_err(|e| {
                BrainError::InvalidArgument(format!("prefs.json is not UTF-8: {e}"))
            })?;
            validate_no_duplicate_keys(text).map_err(|e| {
                BrainError::InvalidArgument(format!("prefs.json duplicate/malformed JSON key: {e}"))
            })?;
            let prefs: SovereignPrefs =
                serde_json::from_value(serde_json::from_str::<serde_json::Value>(text)?)?;
            prefs.validate()?;
            Ok(prefs)
        })();
        match parsed {
            Ok(prefs) => Ok(prefs),
            Err(_) => {
                let _ = quarantine_corrupt_file_0600(&self.prefs_path);
                Ok(SovereignPrefs::default())
            }
        }
    }

    /// Atomically persists `prefs.json` with strict `0600` permissions and `0700` parent directory.
    pub fn save_prefs_atomic(&self, prefs: &SovereignPrefs) -> Result<(), BrainError> {
        prefs.validate()?;
        let mut out = prefs.clone();
        if out.updated_at_ms == 0 {
            out.updated_at_ms = epoch_now_ms();
        }
        let val = serde_json::to_value(&out)?;
        let mut bytes = serde_json::to_vec_pretty(&val)?;
        bytes.push(b'\n');
        write_atomic_0600(&self.prefs_path, &bytes)
    }

    /// Lightweight stat-only modification timestamp in milliseconds for fast cross-app hot-sync
    /// polling. Returns `None` if missing or if the path is a symlink.
    pub fn prefs_mtime_ms(&self) -> Option<u64> {
        file_mtime_ms(&self.prefs_path)
    }

    /// Returns the strictly isolated per-app config path `~/.config/sovereign/apps/<app>/config.json`.
    pub fn app_config_path(&self, app_id: &str) -> Result<PathBuf, BrainError> {
        let canonical = validate_app_id(app_id)?;
        Ok(self
            .config_dir
            .join("apps")
            .join(canonical)
            .join("config.json"))
    }

    /// Loads per-app isolated language & theme preferences from `apps/<app>/config.json`.
    ///
    /// - Strictly scoped to the single `app_id`; never modifies any other app.
    /// - Never falls back to deprecated shared `~/.config/sovereign/prefs.json`; returns clean
    ///   `SovereignPrefs::default()` (`system` / `system`) when `apps/<app>/config.json` does not
    ///   exist yet (or after quarantining a corrupted `0600` per-app config file).
    pub fn load_app_prefs(&self, app_id: &str) -> Result<SovereignPrefs, BrainError> {
        let path = self.app_config_path(app_id)?;
        let Some(raw) = read_file_0600(&path, MAX_APP_CONFIG_FILE_BYTES)? else {
            return Ok(SovereignPrefs::default());
        };
        let parsed = (|| -> Result<SovereignPrefs, BrainError> {
            let text = std::str::from_utf8(&raw).map_err(|e| {
                BrainError::InvalidArgument(format!("apps/{app_id}/config.json is not UTF-8: {e}"))
            })?;
            validate_no_duplicate_keys(text).map_err(|e| {
                BrainError::InvalidArgument(format!(
                    "apps/{app_id}/config.json duplicate/malformed JSON key: {e}"
                ))
            })?;
            let doc: serde_json::Value = serde_json::from_str(text)?;
            let values = doc.get("values").and_then(serde_json::Value::as_object);
            let lang_raw = values
                .and_then(|m| m.get("general.language"))
                .or_else(|| doc.get("language"))
                .and_then(serde_json::Value::as_str);
            let theme_raw = values
                .and_then(|m| m.get("general.theme"))
                .or_else(|| doc.get("theme"))
                .and_then(serde_json::Value::as_str);
            let language = match lang_raw {
                Some(s) => SovereignLanguage::from_str(s)?,
                None => SovereignLanguage::System,
            };
            let theme = match theme_raw {
                Some(s) => SovereignTheme::from_str(s)?,
                None => SovereignTheme::System,
            };
            let updated_at_ms = doc
                .get("updated_at_ms")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or_else(epoch_now_ms);
            Ok(SovereignPrefs {
                schema: SOVEREIGN_PREFS_SCHEMA.to_string(),
                language,
                theme,
                updated_at_ms,
            })
        })();
        match parsed {
            Ok(prefs) => Ok(prefs),
            Err(_) => {
                let _ = quarantine_corrupt_file_0600(&path);
                Ok(SovereignPrefs::default())
            }
        }
    }

    /// Atomically persists per-app language & theme into `apps/<app>/config.json` (`0600` file,
    /// `0700` dir) WITHOUT touching legacy `prefs.json` or any other sibling app.
    ///
    /// Preserves all other deviation keys already stored in `apps/<app>/config.json`. Values set
    /// back to `System` default are omitted so `config.json` remains strictly deviation-only.
    pub fn save_app_prefs_atomic(
        &self,
        app_id: &str,
        prefs: &SovereignPrefs,
    ) -> Result<(), BrainError> {
        prefs.validate()?;
        let canonical = validate_app_id(app_id)?;
        let path = self.app_config_path(canonical)?;

        let mut doc = if let Some(raw) = read_file_0600(&path, MAX_APP_CONFIG_FILE_BYTES)? {
            let parsed_map = std::str::from_utf8(&raw)
                .ok()
                .filter(|t| validate_no_duplicate_keys(t).is_ok())
                .and_then(|t| serde_json::from_str::<serde_json::Value>(t).ok())
                .and_then(|v| v.as_object().cloned());
            match parsed_map {
                Some(m) => m,
                None => {
                    let _ = quarantine_corrupt_file_0600(&path);
                    serde_json::Map::new()
                }
            }
        } else {
            serde_json::Map::new()
        };

        let mut values = doc
            .get("values")
            .and_then(serde_json::Value::as_object)
            .cloned()
            .unwrap_or_default();

        if prefs.language == SovereignLanguage::System {
            values.remove("general.language");
        } else {
            values.insert(
                "general.language".to_string(),
                serde_json::Value::String(prefs.language.as_code().to_string()),
            );
        }

        if prefs.theme == SovereignTheme::System {
            values.remove("general.theme");
        } else {
            values.insert(
                "general.theme".to_string(),
                serde_json::Value::String(prefs.theme.as_str().to_string()),
            );
        }

        let ts = if prefs.updated_at_ms == 0 {
            epoch_now_ms()
        } else {
            prefs.updated_at_ms
        };
        doc.insert(
            "schema".to_string(),
            serde_json::Value::String(SOVEREIGN_APP_CONFIG_SCHEMA.to_string()),
        );
        doc.insert(
            "app".to_string(),
            serde_json::Value::String(canonical.to_string()),
        );
        doc.insert("updated_at_ms".to_string(), serde_json::Value::from(ts));
        doc.insert("values".to_string(), serde_json::Value::Object(values));

        let mut bytes = serde_json::to_vec_pretty(&serde_json::Value::Object(doc))?;
        bytes.push(b'\n');
        write_atomic_0600(&path, &bytes)
    }

    /// Lightweight stat-only modification timestamp in milliseconds for `apps/<app>/config.json`.
    pub fn app_prefs_mtime_ms(&self, app_id: &str) -> Option<u64> {
        let path = self.app_config_path(app_id).ok()?;
        file_mtime_ms(&path)
    }
}

fn file_mtime_ms(path: &Path) -> Option<u64> {
    let meta = fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        let sec = meta.mtime().max(0) as u64;
        let nsec = meta.mtime_nsec().max(0) as u64;
        Some(sec.saturating_mul(1000).saturating_add(nsec / 1_000_000))
    }
    #[cfg(not(unix))]
    {
        meta.modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()
            .map(|d| d.as_millis() as u64)
    }
}

/// Loads `~/.config/sovereign/prefs.json` (respecting `SOVEREIGN_CONFIG_DIR`).
pub fn load_prefs() -> Result<SovereignPrefs, BrainError> {
    PrefsStore::open_default()?.load_prefs()
}

/// Atomically writes `~/.config/sovereign/prefs.json` with `0600` permissions.
pub fn save_prefs_atomic(prefs: &SovereignPrefs) -> Result<(), BrainError> {
    PrefsStore::open_default()?.save_prefs_atomic(prefs)
}

/// Returns lightweight mtime (ms) of `~/.config/sovereign/prefs.json` for hot-sync detection.
pub fn prefs_mtime_ms() -> Option<u64> {
    PrefsStore::open_default().ok()?.prefs_mtime_ms()
}

/// Loads per-app isolated preferences from `~/.config/sovereign/apps/<app>/config.json`,
/// returning `SovereignPrefs::default()` when the per-app file does not exist yet (zero fallback
/// to deprecated shared `prefs.json`).
pub fn load_app_prefs(app_id: &str) -> Result<SovereignPrefs, BrainError> {
    PrefsStore::open_default()?.load_app_prefs(app_id)
}

/// Atomically writes per-app preferences to `~/.config/sovereign/apps/<app>/config.json` (`0600`)
/// without altering any other app's settings.
pub fn save_app_prefs_atomic(app_id: &str, prefs: &SovereignPrefs) -> Result<(), BrainError> {
    PrefsStore::open_default()?.save_app_prefs_atomic(app_id, prefs)
}

// ============================================================================
// Shared 4-Language Core i18n Dictionary (zh-CN / en / ja / ko + English fallback)
// ============================================================================

/// Normalizes any OS locale string (e.g., `zh_Hans_CN`, `en-US`, `ja_JP`, `ko-KR`) to one of the
/// 4 core locales (`zh-CN`, `en`, `ja`, `ko`), falling back to `en`.
pub fn normalize_core_locale(locale: &str) -> &'static str {
    let lower = locale.trim().to_ascii_lowercase().replace('_', "-");
    if lower.starts_with("zh") {
        "zh-CN"
    } else if lower.starts_with("ja") {
        "ja"
    } else if lower.starts_with("ko") {
        "ko"
    } else {
        "en"
    }
}

/// Detects the current process/OS locale tag (defaults to `zh-CN` on Chinese macOS or `en`).
pub fn detect_system_locale() -> String {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(var) {
            let trimmed = val.trim();
            if !trimmed.is_empty() && trimmed != "C" && trimmed != "POSIX" {
                return trimmed.split('.').next().unwrap_or(trimmed).to_string();
            }
        }
    }
    "zh-CN".to_string()
}

#[derive(Debug, Clone, Copy)]
struct I18nEntry {
    key: &'static str,
    zh_cn: &'static str,
    en: &'static str,
    ja: &'static str,
    ko: &'static str,
}

const I18N_TABLE: &[I18nEntry] = &[
    // --- Settings 6-item fixed sidebar (sovereign.prefs.v1 §4) ---
    I18nEntry {
        key: "settings.title",
        zh_cn: "设置",
        en: "Settings",
        ja: "設定",
        ko: "설정",
    },
    I18nEntry {
        key: "settings.nav.general",
        zh_cn: "通用",
        en: "General",
        ja: "一般",
        ko: "일반",
    },
    I18nEntry {
        key: "settings.nav.ai_models",
        zh_cn: "AI 与模型",
        en: "AI & Models",
        ja: "AI とモデル",
        ko: "AI 및 모델",
    },
    I18nEntry {
        key: "settings.nav.permissions",
        zh_cn: "系统权限",
        en: "System Permissions",
        ja: "システム権限",
        ko: "시스템 권한",
    },
    I18nEntry {
        key: "settings.nav.feedback",
        zh_cn: "问题与建议",
        en: "Feedback",
        ja: "フィードバック",
        ko: "피드백",
    },
    I18nEntry {
        key: "settings.nav.hub_privacy",
        zh_cn: "中枢与隐私",
        en: "Hub & Privacy",
        ja: "ハブとプライバシー",
        ko: "허브 및 개인정보",
    },
    I18nEntry {
        key: "settings.nav.advanced",
        zh_cn: "高级",
        en: "Advanced",
        ja: "詳細設定",
        ko: "고급",
    },
    // --- General / Preferences (sovereign.prefs.v1) ---
    I18nEntry {
        key: "prefs.general.title",
        zh_cn: "通用",
        en: "General",
        ja: "一般",
        ko: "일반",
    },
    I18nEntry {
        key: "prefs.general.subtitle",
        zh_cn: "更改后立即生效。",
        en: "Changes take effect immediately.",
        ja: "変更はすぐに反映されます。",
        ko: "변경 사항이 즉시 적용됩니다.",
    },
    I18nEntry {
        key: "prefs.language.label",
        zh_cn: "界面语言",
        en: "Interface Language",
        ja: "表示言語",
        ko: "인터페이스 언어",
    },
    I18nEntry {
        key: "prefs.language.hint",
        zh_cn: "每种语言均以母语名称显示，切换后立即生效。",
        en: "Each language is shown in its native name and applies immediately.",
        ja: "各言語は母語名で表示され、切替後すぐに反映されます。",
        ko: "각 언어는 자국어 이름으로 표시되며 전환 즉시 적용됩니다.",
    },
    I18nEntry {
        key: "prefs.theme.label",
        zh_cn: "外观主题",
        en: "Appearance",
        ja: "外観",
        ko: "화면 모드",
    },
    I18nEntry {
        key: "prefs.theme.system",
        zh_cn: "系统",
        en: "System",
        ja: "システム",
        ko: "시스템",
    },
    I18nEntry {
        key: "prefs.theme.light",
        zh_cn: "浅色",
        en: "Light",
        ja: "ライト",
        ko: "라이트",
    },
    I18nEntry {
        key: "prefs.theme.dark",
        zh_cn: "深色",
        en: "Dark",
        ja: "ダーク",
        ko: "다크",
    },
    I18nEntry {
        key: "prefs.theme.hint",
        zh_cn: "自动跟随 Mac 外观，或固定为浅色 / 深色。",
        en: "Follows your Mac's appearance automatically, or stays fixed in Light or Dark.",
        ja: "Mac の外観に自動で合わせるか、ライト / ダークに固定します。",
        ko: "Mac 화면 모드를 자동으로 따르거나 라이트 / 다크로 고정합니다.",
    },
    I18nEntry {
        key: "prefs.shared.badge",
        zh_cn: "本机已就绪",
        en: "Ready on this Mac",
        ja: "この Mac で利用可能",
        ko: "이 Mac에서 사용 가능",
    },
    // --- Mandatory sovereign-brain-ui.md §3.2 brain.* keys (44 exact keys) ---
    I18nEntry {
        key: "brain.nav.title",
        zh_cn: "AI 与模型",
        en: "AI & Models",
        ja: "AI とモデル",
        ko: "AI 및 모델",
    },
    I18nEntry {
        key: "brain.tabs.local",
        zh_cn: "本机工具",
        en: "Local Tools",
        ja: "ローカルツール",
        ko: "로컬 도구",
    },
    I18nEntry {
        key: "brain.tabs.cloud",
        zh_cn: "云端模型",
        en: "Cloud Models",
        ja: "クラウドモデル",
        ko: "클라우드 모델",
    },
    I18nEntry {
        key: "brain.tabs.external",
        zh_cn: "外部助手",
        en: "External Assistants",
        ja: "外部アシスタント",
        ko: "외부 어시스턴트",
    },
    I18nEntry {
        key: "brain.primary.badge",
        zh_cn: "当前主力",
        en: "Primary",
        ja: "メイン",
        ko: "기본",
    },
    I18nEntry {
        key: "brain.primary.set",
        zh_cn: "设为主力",
        en: "Set as Primary",
        ja: "メインに設定",
        ko: "기본으로 설정",
    },
    I18nEntry {
        key: "brain.empty.title",
        zh_cn: "基础本地能力已就绪",
        en: "Basic local features ready",
        ja: "基本ローカル機能は利用可能",
        ko: "기본 로컬 기능 준비됨",
    },
    I18nEntry {
        key: "brain.empty.install_local",
        zh_cn: "安装本地免费模型",
        en: "Install Free Local Model",
        ja: "無料ローカルモデルを導入",
        ko: "무료 로컬 모델 설치",
    },
    I18nEntry {
        key: "brain.empty.borrow_lease",
        zh_cn: "扫码借用朋友租约",
        en: "Scan Shared Pass",
        ja: "共有パスをスキャン",
        ko: "공유 패스 스캔",
    },
    I18nEntry {
        key: "brain.account.auto_switch",
        zh_cn: "额度不足自动切换",
        en: "Auto-switch on limit",
        ja: "上限時に自動切替",
        ko: "한도 도달 시 자동 전환",
    },
    I18nEntry {
        key: "brain.account.active",
        zh_cn: "活跃",
        en: "Active",
        ja: "使用中",
        ko: "활성",
    },
    I18nEntry {
        key: "brain.account.standby",
        zh_cn: "待命",
        en: "Standby",
        ja: "待機中",
        ko: "대기",
    },
    I18nEntry {
        key: "brain.account.cooldown",
        zh_cn: "冷却至 {time}",
        en: "Resets at {time}",
        ja: "{time} まで待機",
        ko: "{time}까지 대기",
    },
    I18nEntry {
        key: "brain.cloud.key_placeholder",
        zh_cn: "输入访问密钥（仅存本机）",
        en: "Enter access key (stored locally)",
        ja: "アクセスキーを入力（端末内保存）",
        ko: "액세스 키 입력 (기기 내 저장)",
    },
    I18nEntry {
        key: "brain.cloud.test_fetch",
        zh_cn: "测试并拉取模型",
        en: "Test & Fetch Models",
        ja: "接続テストして取得",
        ko: "테스트 및 모델 불러오기",
    },
    I18nEntry {
        key: "brain.cloud.speed_test",
        zh_cn: "测试所选速度",
        en: "Test Selected Speed",
        ja: "選択モデルの速度計測",
        ko: "선택 모델 속도 측정",
    },
    I18nEntry {
        key: "brain.cloud.sort_fastest",
        zh_cn: "按最快排序",
        en: "Sort by Fastest",
        ja: "速い順に並べ替え",
        ko: "빠른 순 정렬",
    },
    I18nEntry {
        key: "brain.cloud.custom",
        zh_cn: "自定义兼容接口",
        en: "Custom Compatible API",
        ja: "カスタム互換 API",
        ko: "사용자 지정 호환 API",
    },
    I18nEntry {
        key: "brain.cloud.deprecated",
        zh_cn: "该模型已停止服务",
        en: "Model retired",
        ja: "このモデルは終了しました",
        ko: "서비스가 종료된 모델",
    },
    I18nEntry {
        key: "brain.cloud.switch_recommended",
        zh_cn: "切换至推荐新版",
        en: "Switch to Recommended",
        ja: "推奨モデルに切替",
        ko: "추천 모델로 전환",
    },
    I18nEntry {
        key: "brain.route.auto",
        zh_cn: "跟随 flx 智能分流",
        en: "Follow flx Smart Routing",
        ja: "flx スマート経路に従う",
        ko: "flx 스마트 경로 따르기",
    },
    I18nEntry {
        key: "brain.route.direct",
        zh_cn: "直连",
        en: "Direct",
        ja: "直接接続",
        ko: "직접 연결",
    },
    I18nEntry {
        key: "brain.route.via_flx",
        zh_cn: "走 flx",
        en: "Via flx",
        ja: "flx 経由",
        ko: "flx 경유",
    },
    I18nEntry {
        key: "brain.thinking.label",
        zh_cn: "思考深度",
        en: "Thinking Depth",
        ja: "思考の深さ",
        ko: "사고 깊이",
    },
    I18nEntry {
        key: "brain.thinking.auto",
        zh_cn: "自动",
        en: "Auto",
        ja: "自動",
        ko: "자동",
    },
    I18nEntry {
        key: "brain.thinking.off",
        zh_cn: "关闭",
        en: "Off",
        ja: "オフ",
        ko: "끄기",
    },
    I18nEntry {
        key: "brain.thinking.low",
        zh_cn: "低",
        en: "Low",
        ja: "低",
        ko: "낮음",
    },
    I18nEntry {
        key: "brain.thinking.medium",
        zh_cn: "中",
        en: "Medium",
        ja: "中",
        ko: "보통",
    },
    I18nEntry {
        key: "brain.thinking.high",
        zh_cn: "高",
        en: "High",
        ja: "高",
        ko: "높음",
    },
    I18nEntry {
        key: "brain.guardrail.qa_only",
        zh_cn: "仅问答",
        en: "Q&A Only",
        ja: "質問応答のみ",
        ko: "질의응답만",
    },
    I18nEntry {
        key: "brain.guardrail.confirm_local",
        zh_cn: "需本机确认",
        en: "Ask Before Acting",
        ja: "本機で確認",
        ko: "기기에서 확인",
    },
    I18nEntry {
        key: "brain.guardrail.auto_allowed",
        zh_cn: "授权自动",
        en: "Auto Within Scope",
        ja: "範囲内で自動実行",
        ko: "허용 범위 내 자동",
    },
    I18nEntry {
        key: "brain.scene.header",
        zh_cn: "场景偏好",
        en: "Scene Preferences",
        ja: "シーン別の優先設定",
        ko: "상황별 선호 설정",
    },
    I18nEntry {
        key: "brain.scene.follow_primary",
        zh_cn: "跟随主力（自动匹配）",
        en: "Follow Primary (Auto)",
        ja: "メインに従う（自動）",
        ko: "기본 따르기 (자동)",
    },
    I18nEntry {
        key: "brain.scene.planning",
        zh_cn: "日常思考与规划",
        en: "Thinking & Planning",
        ja: "思考と計画",
        ko: "일상 사고 및 계획",
    },
    I18nEntry {
        key: "brain.scene.realtime",
        zh_cn: "实时语音与看屏",
        en: "Live Voice & Screen",
        ja: "リアルタイム音声・画面",
        ko: "실시간 음성 및 화면",
    },
    I18nEntry {
        key: "brain.scene.fast",
        zh_cn: "极速翻译与摘要",
        en: "Fast Translation & Summary",
        ja: "高速翻訳・要約",
        ko: "빠른 번역 및 요약",
    },
    I18nEntry {
        key: "brain.scene.vision",
        zh_cn: "识图与精准定位",
        en: "Vision & Screen Precision",
        ja: "画像認識・精密操作",
        ko: "이미지 인식 및 정밀 위치",
    },
    I18nEntry {
        key: "brain.scene.offline",
        zh_cn: "隐私与离线兜底",
        en: "Privacy & Offline Fallback",
        ja: "プライバシー・オフライン",
        ko: "개인정보 및 오프라인 보호",
    },
    I18nEntry {
        key: "brain.share.action",
        zh_cn: "同步 / 分享",
        en: "Sync / Share",
        ja: "同期 / 共有",
        ko: "동기화 / 공유",
    },
    I18nEntry {
        key: "brain.share.my_devices",
        zh_cn: "我的主力设备",
        en: "My Primary Devices",
        ja: "自分のメイン端末",
        ko: "내 주 기기",
    },
    I18nEntry {
        key: "brain.share.wearables",
        zh_cn: "我的穿戴与小设备",
        en: "My Wearables & Accessories",
        ja: "ウェアラブル・小型端末",
        ko: "웨어러블 및 소형 기기",
    },
    I18nEntry {
        key: "brain.share.others",
        zh_cn: "分享给他人",
        en: "Share with Others",
        ja: "他の人に共有",
        ko: "다른 사람과 공유",
    },
    I18nEntry {
        key: "brain.share.revoke",
        zh_cn: "立即撤销",
        en: "Revoke Now",
        ja: "今すぐ取り消す",
        ko: "즉시 철회",
    },
    I18nEntry {
        key: "brain.share.remove_device",
        zh_cn: "移除信任设备",
        en: "Remove Trusted Device",
        ja: "信頼済み端末を削除",
        ko: "신뢰 기기 제거",
    },
    // --- Extended UI copy for zero-jargon 4-language coverage ---
    I18nEntry {
        key: "brain.primary.ready_shared",
        zh_cn: "已就绪",
        en: "Ready",
        ja: "準備完了",
        ko: "준비됨",
    },
    I18nEntry {
        key: "brain.empty.subtitle",
        zh_cn: "接入任意一个本机工具或云端模型，即可开始智能对话与协作。",
        en: "Connect any local tool or cloud model to unlock AI chat and automation.",
        ja: "ローカルツールまたはクラウドモデルを 1 つ接続して利用を開始します。",
        ko: "로컬 도구나 클라우드 모델을 연결하면 AI 대화와 자동화를 바로 시작할 수 있습니다.",
    },
    I18nEntry {
        key: "brain.local.logged_in",
        zh_cn: "已登录",
        en: "Signed in",
        ja: "サインイン済み",
        ko: "로그인됨",
    },
    I18nEntry {
        key: "brain.local.add_account",
        zh_cn: "+ 添加账号",
        en: "+ Add Account",
        ja: "+ アカウントを追加",
        ko: "+ 계정 추가",
    },
    I18nEntry {
        key: "brain.local.switch_account",
        zh_cn: "切换",
        en: "Switch",
        ja: "切替",
        ko: "전환",
    },
    I18nEntry {
        key: "brain.local.remove_account",
        zh_cn: "移除",
        en: "Remove",
        ja: "削除",
        ko: "제거",
    },
    I18nEntry {
        key: "brain.local.models_title",
        zh_cn: "本机模型",
        en: "On-Device Models",
        ja: "端末内モデル",
        ko: "기기 내 모델",
    },
    I18nEntry {
        key: "brain.local.uninstalled_header",
        zh_cn: "更多本机工具（{count} 个未安装）",
        en: "More Local Tools ({count} not installed)",
        ja: "その他のローカルツール（未導入 {count} 件）",
        ko: "더 많은 로컬 도구 ({count}개 미설치)",
    },
    I18nEntry {
        key: "brain.local.install_guide",
        zh_cn: "查看安装方式",
        en: "Install Guide",
        ja: "導入方法を見る",
        ko: "설치 방법 보기",
    },
    I18nEntry {
        key: "brain.cloud.add_backup_key",
        zh_cn: "+ 添加备用密钥",
        en: "+ Add Backup Key",
        ja: "+ 予備キーを追加",
        ko: "+ 예비 키 추가",
    },
    I18nEntry {
        key: "brain.cloud.advanced_address",
        zh_cn: "高级：自定义接口地址",
        en: "Advanced: Custom Server Address",
        ja: "詳細：カスタム接続先アドレス",
        ko: "고급: 사용자 지정 서버 주소",
    },
    I18nEntry {
        key: "brain.cloud.search_placeholder",
        zh_cn: "搜索模型…",
        en: "Search models…",
        ja: "モデルを検索…",
        ko: "모델 검색…",
    },
    I18nEntry {
        key: "brain.cloud.untested",
        zh_cn: "未测试",
        en: "Not tested",
        ja: "未計測",
        ko: "미측정",
    },
    I18nEntry {
        key: "brain.cloud.unconfigured",
        zh_cn: "未配置",
        en: "Not configured",
        ja: "未設定",
        ko: "미설정",
    },
    I18nEntry {
        key: "brain.cloud.route_label",
        zh_cn: "网络连接",
        en: "Network Connection",
        ja: "ネットワーク接続",
        ko: "네트워크 연결",
    },
    I18nEntry {
        key: "brain.cloud.budget_label",
        zh_cn: "每日 / 每月用量上限",
        en: "Daily / Monthly Usage Limit",
        ja: "日次・月次の利用上限",
        ko: "일일 / 월간 사용량 한도",
    },
    I18nEntry {
        key: "brain.cloud.budget_degrade",
        zh_cn: "自动切本地模型",
        en: "Switch to Local Model",
        ja: "ローカルモデルに自動切替",
        ko: "로컬 모델로 자동 전환",
    },
    I18nEntry {
        key: "brain.cloud.budget_pause",
        zh_cn: "暂停调用",
        en: "Pause Requests",
        ja: "呼び出しを一時停止",
        ko: "호출 일시 중지",
    },
    I18nEntry {
        key: "brain.cloud.budget_daily_hint",
        zh_cn: "每日 ${cap} · 触线",
        en: "Daily ${cap} · On cap",
        ja: "日次 ${cap} · 上限時",
        ko: "일일 ${cap} · 한도 시",
    },
    I18nEntry {
        key: "brain.cloud.budget_off",
        zh_cn: "未启用上限",
        en: "Limit off",
        ja: "上限オフ",
        ko: "한도 꺼짐",
    },
    I18nEntry {
        key: "brain.guardrail.qa_only.desc",
        zh_cn: "只提供文字回复，不能读取本机文件或执行操作。",
        en: "Text answers only; cannot read local files or run actions.",
        ja: "テキスト回答のみ。端末内のファイル閲覧や操作はできません。",
        ko: "텍스트 답변만 제공하며 로컬 파일 읽기나 작업 실행은 불가합니다.",
    },
    I18nEntry {
        key: "brain.guardrail.confirm_local.desc",
        zh_cn: "每次操作本机前都会在本机弹窗征得你同意。",
        en: "Always asks for your local approval before acting on this device.",
        ja: "本機を操作する前に必ず画面で確認を求めます。",
        ko: "이 기기에서 작업을 실행하기 전에 항상 본 기기에서 확인을 받습니다.",
    },
    I18nEntry {
        key: "brain.guardrail.auto_allowed.desc",
        zh_cn: "允许按已设范围自动执行，随时可双击 Esc 急停。",
        en: "Runs automatically within approved scope; double-press Esc anytime to stop.",
        ja: "許可範囲内で自動実行。いつでも Esc 2 回で緊急停止できます。",
        ko: "허용 범위 내에서 자동 실행되며 언제든 Esc 두 번으로 즉시 중지할 수 있습니다.",
    },
    I18nEntry {
        key: "brain.scene.collapsed_summary",
        zh_cn: "场景偏好（默认全部跟随主力）",
        en: "Scene Preferences (All follow Primary by default)",
        ja: "シーン別の優先設定（既定はすべてメインに従う）",
        ko: "상황별 선호 설정 (기본값은 모두 기본 모델 따르기)",
    },
    I18nEntry {
        key: "brain.scene.planning.desc",
        zh_cn: "规划任务、起草内容与写规则",
        en: "Plan tasks, draft content, and write rules",
        ja: "計画立案・文章作成・ルール作成",
        ko: "작업 계획, 초안 작성 및 규칙 작성",
    },
    I18nEntry {
        key: "brain.scene.realtime.desc",
        zh_cn: "边看屏幕边语音交流",
        en: "Talk by voice while viewing the screen",
        ja: "画面を見ながらリアルタイム音声対話",
        ko: "화면을 보며 실시간 음성 대화",
    },
    I18nEntry {
        key: "brain.scene.fast.desc",
        zh_cn: "划词翻译、润色与长文速读",
        en: "Instant translation, polishing, and quick reading",
        ja: "選択翻訳・推敲・長文の高速要約",
        ko: "즉시 번역, 다듬기 및 긴 글 요약",
    },
    I18nEntry {
        key: "brain.scene.vision.desc",
        zh_cn: "看图识字与界面元素定位",
        en: "Read images and pinpoint interface controls",
        ja: "画像認識と画面要素の位置特定",
        ko: "이미지 인식 및 화면 요소 정밀 탐색",
    },
    I18nEntry {
        key: "brain.scene.offline.desc",
        zh_cn: "密码框、机密窗口与断网时强制使用（仅限本机模型）",
        en: "Enforced for password fields, private windows, and offline use (local only)",
        ja: "パスワード欄・機密画面・オフライン時に強制適用（ローカル限定）",
        ko: "비밀번호 입력창, 보안 화면 및 오프라인 시 강제 사용 (로컬 전용)",
    },
    I18nEntry {
        key: "brain.cap.chat",
        zh_cn: "思考",
        en: "Thinking",
        ja: "思考",
        ko: "사고",
    },
    I18nEntry {
        key: "brain.cap.fast",
        zh_cn: "极速",
        en: "Fast",
        ja: "高速",
        ko: "초고속",
    },
    I18nEntry {
        key: "brain.cap.realtime",
        zh_cn: "实时音视频",
        en: "Live",
        ja: "ライブ",
        ko: "실시간",
    },
    I18nEntry {
        key: "brain.cap.vision_gui",
        zh_cn: "识图定位",
        en: "Vision",
        ja: "画像認識",
        ko: "시각 인식",
    },
    I18nEntry {
        key: "brain.cap.speech",
        zh_cn: "语音",
        en: "Voice",
        ja: "音声",
        ko: "음성",
    },
    I18nEntry {
        key: "brain.cap.local",
        zh_cn: "本机离线",
        en: "On-Device",
        ja: "端末内",
        ko: "기기 내 오프라인",
    },
    I18nEntry {
        key: "brain.share.title",
        zh_cn: "同步与分享",
        en: "Sync & Share",
        ja: "同期と共有",
        ko: "동기화 및 공유",
    },
    I18nEntry {
        key: "brain.share.step1",
        zh_cn: "第 1 步 · 选择目标对象",
        en: "Step 1 · Choose Destination",
        ja: "ステップ 1 · 対象を選択",
        ko: "1단계 · 대상 선택",
    },
    I18nEntry {
        key: "brain.share.step2",
        zh_cn: "第 2 步 · 确认权限与限额",
        en: "Step 2 · Confirm Scope & Limit",
        ja: "ステップ 2 · 権限と上限を確認",
        ko: "2단계 · 권한 및 한도 확인",
    },
    I18nEntry {
        key: "brain.share.my_devices.local_desc",
        zh_cn: "电脑 / 手机 / 平板 · 通过安全通道远程借用本机算力",
        en: "Mac / Phone / Tablet · Borrow this device's compute over secure sync",
        ja: "PC / スマホ / タブレット · 安全な同期経由で本機の計算力を共有",
        ko: "컴퓨터 / 휴대폰 / 태블릿 · 안전 동기화로 본 기기 연산력 공유",
    },
    I18nEntry {
        key: "brain.share.my_devices.cloud_desc",
        zh_cn: "电脑 / 手机 / 平板 · 安全同步到目标设备，本机关机也能独立使用",
        en: "Mac / Phone / Tablet · Securely sync to your device for standalone use",
        ja: "PC / スマホ / タブレット · 対象端末へ安全同期し単体でも利用可能",
        ko: "컴퓨터 / 휴대폰 / 태블릿 · 대상 기기로 안전 동기화하여 독립 사용",
    },
    I18nEntry {
        key: "brain.share.wearables.desc",
        zh_cn: "手表 / 眼镜 / 耳机 / 车机 · 零密钥借用，遗失不泄密",
        en: "Watch / Glasses / Earbuds / Car · Zero-key borrow; lost devices stay safe",
        ja: "時計 / メガネ / イヤホン / 車載 · 鍵なし借用で紛失時も安全",
        ko: "워치 / 안경 / 이어폰 / 차량 · 키 없이 대여, 분실 시에도 안전",
    },
    I18nEntry {
        key: "brain.share.others.local_desc",
        zh_cn: "家人 / 朋友 / 协作者 · 纯问答沙盒（不接触本机文件）",
        en: "Family / Friends · Answer-only sandbox (no file access)",
        ja: "家族 / 友人 · 質問応答専用サンドボックス（ファイル非接触）",
        ko: "가족 / 지인 · 질의응답 전용 샌드박스 (파일 접근 불가)",
    },
    I18nEntry {
        key: "brain.share.others.cloud_desc",
        zh_cn: "家人 / 朋友 / 协作者 · 限时限额借用（对方不见密钥）",
        en: "Family / Friends · Time- and quota-limited pass (key stays hidden)",
        ja: "家族 / 友人 · 期限・上限付き共有（キー非公開）",
        ko: "가족 / 지인 · 기간 및 한도 제한 대여 (키 비공개)",
    },
    I18nEntry {
        key: "brain.share.expiry_label",
        zh_cn: "有效期",
        en: "Expires In",
        ja: "有効期限",
        ko: "유효 기간",
    },
    I18nEntry {
        key: "brain.share.expiry_24h",
        zh_cn: "24 小时",
        en: "24 Hours",
        ja: "24 時間",
        ko: "24시간",
    },
    I18nEntry {
        key: "brain.share.expiry_7d",
        zh_cn: "7 天",
        en: "7 Days",
        ja: "7 日間",
        ko: "7일",
    },
    I18nEntry {
        key: "brain.share.expiry_30d",
        zh_cn: "30 天",
        en: "30 Days",
        ja: "30 日間",
        ko: "30일",
    },
    I18nEntry {
        key: "brain.share.limit_label",
        zh_cn: "用量上限",
        en: "Usage Limit",
        ja: "利用上限",
        ko: "사용량 한도",
    },
    I18nEntry {
        key: "brain.share.cancel",
        zh_cn: "取消",
        en: "Cancel",
        ja: "キャンセル",
        ko: "취소",
    },
    I18nEntry {
        key: "brain.share.next",
        zh_cn: "下一步",
        en: "Continue",
        ja: "次へ",
        ko: "다음",
    },
    I18nEntry {
        key: "brain.share.confirm_sync",
        zh_cn: "确认同步",
        en: "Confirm Sync",
        ja: "同期を確認",
        ko: "동기화 확인",
    },
    I18nEntry {
        key: "brain.share.generate_code",
        zh_cn: "生成分享码",
        en: "Generate Share Code",
        ja: "共有コードを作成",
        ko: "공유 코드 생성",
    },
    I18nEntry {
        key: "brain.capsule.local_tag",
        zh_cn: "本机",
        en: "Local",
        ja: "ローカル",
        ko: "로컬",
    },
    I18nEntry {
        key: "brain.capsule.cloud_tag",
        zh_cn: "云端",
        en: "Cloud",
        ja: "クラウド",
        ko: "클라우드",
    },
    I18nEntry {
        key: "brain.capsule.local_only_reason",
        zh_cn: "仅纯本地可用",
        en: "Local only",
        ja: "ローカル専用",
        ko: "로컬 전용",
    },
    I18nEntry {
        key: "settings.permissions.subtitle",
        zh_cn: "仅在需要对应能力时引导开启，启动绝不弹窗打扰。",
        en: "Guided only when needed; never interrupts with popups at launch.",
        ja: "必要な機能を使う時のみ案内します。起動時の割り込みはありません。",
        ko: "필요할 때만 안내하며 시작 시 팝업으로 방해하지 않습니다.",
    },
    I18nEntry {
        key: "settings.permissions.granted",
        zh_cn: "已开启",
        en: "Enabled",
        ja: "許可済み",
        ko: "허용됨",
    },
    I18nEntry {
        key: "settings.permissions.denied",
        zh_cn: "未开启",
        en: "Not Enabled",
        ja: "未許可",
        ko: "미허용",
    },
    I18nEntry {
        key: "settings.permissions.open",
        zh_cn: "去开启",
        en: "Enable",
        ja: "設定を開く",
        ko: "설정 열기",
    },
    I18nEntry {
        key: "settings.feedback.title",
        zh_cn: "问题与建议",
        en: "Feedback & Suggestions",
        ja: "問題報告とご提案",
        ko: "문제 신고 및 제안",
    },
    I18nEntry {
        key: "settings.feedback.subtitle",
        zh_cn: "提交使用体验、异常现象或改进想法，所有诊断信息先在本机脱敏。",
        en: "Share issues or ideas. All diagnostics are redacted locally before export.",
        ja: "不具合やご要望を送信できます。診断情報は端末内で匿名化されます。",
        ko: "문제나 아이디어를 보내주세요. 모든 진단 정보는 기기에서 먼저 비식별화됩니다.",
    },
    I18nEntry {
        key: "settings.hub.title",
        zh_cn: "中枢与隐私",
        en: "Hub & Privacy",
        ja: "ハブとプライバシー",
        ko: "허브 및 개인정보",
    },
    I18nEntry {
        key: "settings.hub.subtitle",
        zh_cn: "统一管理五位助手的联动边界与全局急停保护。",
        en: "Manage collaboration boundaries across all five assistants and global emergency stop.",
        ja: "5 つのアシスタント連携境界と緊急停止保護を一元管理します。",
        ko: "다섯 어시스턴트의 연동 경계와 전역 긴급 정지 보호를 통합 관리합니다.",
    },
    I18nEntry {
        key: "settings.advanced.title",
        zh_cn: "高级",
        en: "Advanced",
        ja: "詳細設定",
        ko: "고급",
    },
    I18nEntry {
        key: "settings.advanced.subtitle",
        zh_cn: "仅收纳本软件的高级排障、恢复默认与配置管理项。",
        en: "Power-user troubleshooting, defaults reset, and configuration tools for this app.",
        ja: "本アプリの高度なトラブルシュートと設定管理ツールをまとめています。",
        ko: "이 앱의 고급 문제 해결, 기본값 복원 및 설정 관리 도구입니다.",
    },
    I18nEntry {
        key: "common.close",
        zh_cn: "关闭",
        en: "Close",
        ja: "閉じる",
        ko: "닫기",
    },
    // --- Mandatory sovereign-dual-iceberg-ui.md §6.2 iceberg.* keys (45 exact keys) ---
    I18nEntry {
        key: "iceberg.nav.general",
        zh_cn: "通用",
        en: "General",
        ja: "一般",
        ko: "일반",
    },
    I18nEntry {
        key: "iceberg.nav.brain",
        zh_cn: "AI 与模型",
        en: "AI & Models",
        ja: "AI とモデル",
        ko: "AI 및 모델",
    },
    I18nEntry {
        key: "iceberg.nav.permissions",
        zh_cn: "系统权限",
        en: "Permissions",
        ja: "システム権限",
        ko: "시스템 권한",
    },
    I18nEntry {
        key: "iceberg.nav.feedback",
        zh_cn: "问题与建议",
        en: "Feedback",
        ja: "フィードバック",
        ko: "문제 및 제안",
    },
    I18nEntry {
        key: "iceberg.nav.customized",
        zh_cn: "已自定义",
        en: "Customized",
        ja: "カスタマイズ済み",
        ko: "사용자 지정",
    },
    I18nEntry {
        key: "iceberg.nav.advanced",
        zh_cn: "高级",
        en: "Advanced",
        ja: "詳細設定",
        ko: "고급",
    },
    I18nEntry {
        key: "iceberg.nav.cmdk_hint",
        zh_cn: "没找到想要的设置？按 {shortcut} 搜索，或直接告诉 AI",
        en: "Can't find a setting? Press {shortcut} to search or ask AI",
        ja: "お探しの設定は {shortcut} で検索、または AI に依頼",
        ko: "원하는 설정은 {shortcut}로 검색하거나 AI에게 요청",
    },
    I18nEntry {
        key: "iceberg.prefs.sync_others",
        zh_cn: "同步到其他软件",
        en: "Apply to Other Apps",
        ja: "他のアプリにも適用",
        ko: "다른 앱에도 적용",
    },
    I18nEntry {
        key: "iceberg.status.applied",
        zh_cn: "已生效",
        en: "Applied",
        ja: "適用済み",
        ko: "적용됨",
    },
    I18nEntry {
        key: "iceberg.l2.subtitle",
        zh_cn: "以下设置与默认推荐不同，可随时微调或恢复",
        en: "Settings changed from recommended defaults",
        ja: "推奨デフォルトから変更された項目",
        ko: "기본 권장값과 다른 설정",
    },
    I18nEntry {
        key: "iceberg.l2.reset_one",
        zh_cn: "恢复默认",
        en: "Reset",
        ja: "デフォルトに戻す",
        ko: "기본값 복원",
    },
    I18nEntry {
        key: "iceberg.l2.reset_all",
        zh_cn: "全部恢复默认",
        en: "Reset All",
        ja: "すべて初期値に戻す",
        ko: "모두 기본값 복원",
    },
    I18nEntry {
        key: "iceberg.l2.adjust",
        zh_cn: "微调",
        en: "Adjust",
        ja: "調整",
        ko: "조정",
    },
    I18nEntry {
        key: "iceberg.actor.human",
        zh_cn: "人",
        en: "You",
        ja: "あなた",
        ko: "나",
    },
    I18nEntry {
        key: "iceberg.actor.ai",
        zh_cn: "AI",
        en: "AI",
        ja: "AI",
        ko: "AI",
    },
    I18nEntry {
        key: "iceberg.actor.system",
        zh_cn: "系统",
        en: "System",
        ja: "システム",
        ko: "시스템",
    },
    I18nEntry {
        key: "iceberg.cmdk.placeholder",
        zh_cn: "搜索设置与操作，或直接告诉 AI…",
        en: "Search settings & actions, or ask AI…",
        ja: "設定・操作を検索、または AI に指示…",
        ko: "설정·작업 검색 또는 AI에게 요청…",
    },
    I18nEntry {
        key: "iceberg.cmdk.recent",
        zh_cn: "最近使用",
        en: "Recent",
        ja: "最近使用",
        ko: "최근 사용",
    },
    I18nEntry {
        key: "iceberg.cmdk.suggested",
        zh_cn: "常用建议",
        en: "Suggested",
        ja: "おすすめ",
        ko: "추천 작업",
    },
    I18nEntry {
        key: "iceberg.cmdk.ask_ai",
        zh_cn: "✦ 让 AI 执行：「{query}」",
        en: "✦ Ask AI: \"{query}\"",
        ja: "✦ AI に実行させる：「{query}」",
        ko: "✦ AI에게 실행 요청: \"{query}\"",
    },
    I18nEntry {
        key: "iceberg.cmdk.no_model",
        zh_cn: "尚未配置可用模型",
        en: "No model configured yet",
        ja: "モデルが未設定です",
        ko: "설정된 모델이 없습니다",
    },
    I18nEntry {
        key: "iceberg.cmdk.go_brain",
        zh_cn: "前往 AI 与模型",
        en: "Open AI & Models",
        ja: "AI とモデルを開く",
        ko: "AI 및 모델 열기",
    },
    I18nEntry {
        key: "iceberg.confirm.title",
        zh_cn: "确认应用这 {count} 项修改？",
        en: "Apply these {count} changes?",
        ja: "{count} 件の変更を適用しますか？",
        ko: "{count}개 변경 사항을 적용할까요?",
    },
    I18nEntry {
        key: "iceberg.confirm.apply",
        zh_cn: "确认修改",
        en: "Apply Changes",
        ja: "変更を適用",
        ko: "변경 적용",
    },
    I18nEntry {
        key: "iceberg.confirm.cancel",
        zh_cn: "取消",
        en: "Cancel",
        ja: "キャンセル",
        ko: "취소",
    },
    I18nEntry {
        key: "iceberg.rollback.title",
        zh_cn: "新设置已生效，若一切正常请确认",
        en: "New settings active — confirm to keep",
        ja: "新しい設定を適用しました",
        ko: "새 설정이 적용되었습니다",
    },
    I18nEntry {
        key: "iceberg.rollback.countdown",
        zh_cn: "{sec} 秒后未确认将自动恢复原设置",
        en: "Reverts automatically in {sec}s",
        ja: "{sec} 秒後に自動で元に戻ります",
        ko: "{sec}초 후 자동으로 복원됩니다",
    },
    I18nEntry {
        key: "iceberg.rollback.keep",
        zh_cn: "保留新设置",
        en: "Keep Changes",
        ja: "このまま維持",
        ko: "새 설정 유지",
    },
    I18nEntry {
        key: "iceberg.rollback.revert",
        zh_cn: "立即恢复",
        en: "Revert Now",
        ja: "今すぐ戻す",
        ko: "즉시 복원",
    },
    I18nEntry {
        key: "iceberg.toast.ai_done",
        zh_cn: "AI 已修改「{summary}」",
        en: "AI updated \"{summary}\"",
        ja: "AI が「{summary}」を変更しました",
        ko: "AI가 \"{summary}\"을(를) 변경했습니다",
    },
    I18nEntry {
        key: "iceberg.toast.undo",
        zh_cn: "撤销",
        en: "Undo",
        ja: "元に戻す",
        ko: "실행 취소",
    },
    I18nEntry {
        key: "iceberg.ttl.remaining",
        zh_cn: "临时 · 剩 {time}",
        en: "Temporary · {time} left",
        ja: "一時 · 残り {time}",
        ko: "임시 · {time} 남음",
    },
    I18nEntry {
        key: "iceberg.ttl.revert_early",
        zh_cn: "提前还原",
        en: "Revert Early",
        ja: "今すぐ戻す",
        ko: "미리 복원",
    },
    I18nEntry {
        key: "iceberg.ttl.make_permanent",
        zh_cn: "转为长期",
        en: "Keep Permanently",
        ja: "恒久設定にする",
        ko: "영구 유지",
    },
    I18nEntry {
        key: "iceberg.adv.open_config",
        zh_cn: "打开配置文件",
        en: "Open Config File",
        ja: "設定ファイルを開く",
        ko: "설정 파일 열기",
    },
    I18nEntry {
        key: "iceberg.adv.audit_log",
        zh_cn: "操作日志",
        en: "Activity Log",
        ja: "操作履歴",
        ko: "활동 로그",
    },
    I18nEntry {
        key: "iceberg.adv.copy_cli",
        zh_cn: "复制 CLI 与 MCP 命令",
        en: "Copy CLI & MCP Commands",
        ja: "CLI / MCP コマンドをコピー",
        ko: "CLI 및 MCP 명령 복사",
    },
    I18nEntry {
        key: "iceberg.adv.snapshot",
        zh_cn: "导出或导入配置快照",
        en: "Export / Import Snapshot",
        ja: "設定スナップショットの書き出し・読み込み",
        ko: "설정 스냅샷 내보내기/가져오기",
    },
    I18nEntry {
        key: "iceberg.log.filter_all",
        zh_cn: "全部",
        en: "All",
        ja: "すべて",
        ko: "전체",
    },
    I18nEntry {
        key: "iceberg.log.filter_ai",
        zh_cn: "仅 AI",
        en: "AI Only",
        ja: "AI のみ",
        ko: "AI만",
    },
    I18nEntry {
        key: "iceberg.log.filter_human",
        zh_cn: "仅人",
        en: "You Only",
        ja: "自分のみ",
        ko: "나만",
    },
    I18nEntry {
        key: "iceberg.log.filter_high",
        zh_cn: "仅高危",
        en: "High Impact",
        ja: "重要操作",
        ko: "고위험만",
    },
    I18nEntry {
        key: "iceberg.log.filter_failed",
        zh_cn: "仅失败",
        en: "Failed",
        ja: "失敗のみ",
        ko: "실패만",
    },
    I18nEntry {
        key: "iceberg.log.restore_here",
        zh_cn: "恢复到此状态",
        en: "Restore to This Point",
        ja: "この時点に戻す",
        ko: "이 시점으로 복원",
    },
    I18nEntry {
        key: "iceberg.log.export",
        zh_cn: "导出脱敏日志",
        en: "Export Sanitized Log",
        ja: "マスク済み履歴を書き出す",
        ko: "민감정보 제외 로그 내보내기",
    },
    // --- Extended iceberg.* copy for 100% 4-language zero-jargon UI coverage ---
    I18nEntry {
        key: "iceberg.actor.by_human",
        zh_cn: "由你修改",
        en: "Changed by you",
        ja: "あなたが変更",
        ko: "사용자가 변경",
    },
    I18nEntry {
        key: "iceberg.actor.by_ai",
        zh_cn: "由 AI 修改",
        en: "Changed by AI",
        ja: "AI が変更",
        ko: "AI가 변경",
    },
    I18nEntry {
        key: "iceberg.actor.by_system",
        zh_cn: "由系统调整",
        en: "Adjusted by system",
        ja: "システムが調整",
        ko: "시스템이 조정",
    },
    I18nEntry {
        key: "iceberg.l2.current",
        zh_cn: "当前",
        en: "Current",
        ja: "現在",
        ko: "현재",
    },
    I18nEntry {
        key: "iceberg.l2.default",
        zh_cn: "默认",
        en: "Default",
        ja: "既定",
        ko: "기본값",
    },
    I18nEntry {
        key: "iceberg.cmdk.footer",
        zh_cn: "↑↓ 选择 · ↩ 执行 · → 改快捷键 · ⌘↩ 让 AI 执行 · Esc 关闭",
        en: "↑↓ Select · ↩ Run · → Shortcut · ⌘↩ Ask AI · Esc Close",
        ja: "↑↓ 選択 · ↩ 実行 · → ショートカット · ⌘↩ AI 実行 · Esc 閉じる",
        ko: "↑↓ 선택 · ↩ 실행 · → 단축키 · ⌘↩ AI 실행 · Esc 닫기",
    },
    I18nEntry {
        key: "iceberg.cmdk.confirm_run",
        zh_cn: "确认执行",
        en: "Confirm & Run",
        ja: "実行を確認",
        ko: "실행 확인",
    },
    I18nEntry {
        key: "iceberg.cmdk.ai_footer",
        zh_cn: "↩ 确认执行 · Esc 返回",
        en: "↩ Confirm & Run · Esc Back",
        ja: "↩ 実行を確認 · Esc 戻る",
        ko: "↩ 실행 확인 · Esc 뒤로",
    },
    I18nEntry {
        key: "iceberg.confirm.apply_r3_clear",
        zh_cn: "确认清空",
        en: "Confirm Clear",
        ja: "消去を確認",
        ko: "비우기 확인",
    },
    I18nEntry {
        key: "iceberg.confirm.actor_ai",
        zh_cn: "AI 请求修改",
        en: "Requested by AI",
        ja: "AI からの変更提案",
        ko: "AI 변경 요청",
    },
    I18nEntry {
        key: "iceberg.confirm.actor_human",
        zh_cn: "你的操作",
        en: "Your action",
        ja: "あなたの操作",
        ko: "사용자 작업",
    },
    I18nEntry {
        key: "iceberg.confirm.deadman_note",
        zh_cn: "生效后 15 秒内未确认将自动恢复原设置，避免断联",
        en: "Reverts automatically if not confirmed within 15s to prevent lockout",
        ja: "適用後 15 秒以内に確認がない場合、接続保護のため自動で元に戻ります",
        ko: "적용 후 15초 내 확인하지 않으면 연결 보호를 위해 자동 복원됩니다",
    },
    I18nEntry {
        key: "iceberg.confirm.r3_hint",
        zh_cn: "请输入「{word}」以继续，此操作不可撤销",
        en: "Type \"{word}\" to continue — this action cannot be undone",
        ja: "続行するには「{word}」と入力してください（元に戻せません）",
        ko: "계속하려면 \"{word}\"을(를) 입력하세요 (되돌릴 수 없음)",
    },
    I18nEntry {
        key: "iceberg.confirm.r3_word",
        zh_cn: "清空",
        en: "CLEAR",
        ja: "消去",
        ko: "삭제",
    },
    I18nEntry {
        key: "iceberg.log.subtitle",
        zh_cn: "仅记录本软件的状态变更，隐私信息已自动隐藏",
        en: "Records changes for this app only; private info is automatically hidden",
        ja: "このアプリの変更のみを記録し、機密情報は自動で隠されます",
        ko: "이 앱의 변경 기록만 저장되며 개인정보는 자동으로 가려집니다",
    },
    I18nEntry {
        key: "iceberg.log.search_placeholder",
        zh_cn: "搜索操作记录…",
        en: "Search activity…",
        ja: "履歴を検索…",
        ko: "활동 검색…",
    },
    I18nEntry {
        key: "iceberg.log.before",
        zh_cn: "修改前",
        en: "Before",
        ja: "変更前",
        ko: "변경 전",
    },
    I18nEntry {
        key: "iceberg.log.after",
        zh_cn: "修改后",
        en: "After",
        ja: "変更後",
        ko: "변경 후",
    },
    I18nEntry {
        key: "iceberg.log.undone",
        zh_cn: "已撤销",
        en: "Undone",
        ja: "取消済み",
        ko: "취소됨",
    },
    I18nEntry {
        key: "iceberg.log.clear_action",
        zh_cn: "清空日志…",
        en: "Clear Log…",
        ja: "履歴を消去…",
        ko: "로그 비우기…",
    },
    // --- v1.0 Five-brother aligned roles & multi-turn chat controls ---
    I18nEntry {
        key: "brother.ori.role",
        zh_cn: "感知",
        en: "Sense",
        ja: "知覚",
        ko: "감지",
    },
    I18nEntry {
        key: "brother.emo.role",
        zh_cn: "通讯",
        en: "Comms",
        ja: "通信",
        ko: "통신",
    },
    I18nEntry {
        key: "brother.flx.role",
        zh_cn: "链接",
        en: "Link",
        ja: "リンク",
        ko: "링크",
    },
    I18nEntry {
        key: "brother.mgo.role",
        zh_cn: "执行",
        en: "Execute",
        ja: "実行",
        ko: "실행",
    },
    I18nEntry {
        key: "brother.sen.role",
        zh_cn: "投影",
        en: "Project",
        ja: "投影",
        ko: "투영",
    },
    I18nEntry {
        key: "chat.new_session",
        zh_cn: "新对话",
        en: "New Chat",
        ja: "新しい会話",
        ko: "새 대화",
    },
    // --- Unified Settings v2 (6-app shared template) ---
    I18nEntry {
        key: "common.settings_window_title",
        zh_cn: "{app} 设置",
        en: "{app} Settings",
        ja: "{app} 設定",
        ko: "{app} 설정",
    },
    I18nEntry {
        key: "common.launch_at_login",
        zh_cn: "开机自启",
        en: "Launch at Login",
        ja: "ログイン時に起動",
        ko: "로그인 시 자동 실행",
    },
    I18nEntry {
        key: "common.launch_at_login.hint",
        zh_cn: "登录 Mac 时自动在后台启动本软件。",
        en: "Start automatically when you sign in to your Mac",
        ja: "Mac へのログイン時に自動で起動します",
        ko: "Mac 로그인 시 자동으로 시작합니다",
    },
    I18nEntry {
        key: "common.view",
        zh_cn: "查看",
        en: "View",
        ja: "表示",
        ko: "보기",
    },
    I18nEntry {
        key: "common.hide",
        zh_cn: "收起",
        en: "Hide",
        ja: "閉じる",
        ko: "접기",
    },
    I18nEntry {
        key: "common.copied",
        zh_cn: "已复制",
        en: "Copied",
        ja: "コピーしました",
        ko: "복사됨",
    },
    I18nEntry {
        key: "brain.add_model",
        zh_cn: "+ 添加模型",
        en: "+ Add Model",
        ja: "+ モデルを追加",
        ko: "+ 모델 추가",
    },
    I18nEntry {
        key: "brain.add_model.done",
        zh_cn: "收起添加面板",
        en: "Done",
        ja: "閉じる",
        ko: "닫기",
    },
    I18nEntry {
        key: "brain.ready_empty",
        zh_cn: "尚未配置可用模型，点击下方「+ 添加模型」快速接入本机或云端能力。",
        en: "No ready models yet. Click \"+ Add Model\" below to connect a local or cloud model.",
        ja: "利用可能なモデルがありません。下の「+ モデルを追加」から設定してください。",
        ko: "준비된 모델이 없습니다. 아래 \"+ 모델 추가\"에서 로컬 또는 클라우드 모델을 연결하세요.",
    },
    I18nEntry {
        key: "brain.expose.title",
        zh_cn: "对外开放能力（MCP / CLI）",
        en: "External Access (MCP / CLI)",
        ja: "外部連携（MCP / CLI）",
        ko: "외부 연동 (MCP / CLI)",
    },
    I18nEntry {
        key: "brain.expose.subtitle",
        zh_cn: "供其他编辑器或助手调用本软件的本地只读与编排能力。",
        en: "Let other editors or assistants call this app's local capabilities via MCP or CLI.",
        ja: "他のエディタやアシスタントから MCP / CLI 経由で本アプリを呼び出せます。",
        ko: "다른 편집기나 어시스턴트에서 MCP / CLI로 이 앱의 기능을 호출할 수 있습니다.",
    },
    I18nEntry {
        key: "brain.expose.status_ready",
        zh_cn: "已就绪",
        en: "Ready",
        ja: "準備完了",
        ko: "준비됨",
    },
    I18nEntry {
        key: "brain.expose.copy_mcp",
        zh_cn: "复制 MCP 配置",
        en: "Copy MCP Config",
        ja: "MCP 設定をコピー",
        ko: "MCP 설정 복사",
    },
    I18nEntry {
        key: "brain.expose.copy_cli",
        zh_cn: "复制 CLI 命令",
        en: "Copy CLI Command",
        ja: "CLI コマンドをコピー",
        ko: "CLI 명령 복사",
    },
    I18nEntry {
        key: "brain.guidance.unconfigured.title",
        zh_cn: "尚未配置可用 AI 模型",
        en: "No AI Model Configured",
        ja: "AI モデルが未設定です",
        ko: "AI 모델이 설정되지 않았습니다",
    },
    I18nEntry {
        key: "brain.guidance.unconfigured.body",
        zh_cn: "该请求需要 AI 推理能力。接入任意本机工具或云端模型后即可继续对话，基础本地指令仍可直接使用。",
        en: "This request requires AI reasoning. Connect a local tool or cloud model to continue; local commands remain available.",
        ja: "この依頼には AI 推論が必要です。ローカルツールまたはクラウドモデルを設定すると利用できます。",
        ko: "이 요청은 AI 추론이 필요합니다. 로컬 도구나 클라우드 모델을 연결하면 바로 이어서 사용할 수 있습니다.",
    },
    I18nEntry {
        key: "brain.guidance.local_only.title",
        zh_cn: "当前仅在本机处理",
        en: "Local-Only Mode Active",
        ja: "ローカル処理モード",
        ko: "로컬 처리 모드",
    },
    I18nEntry {
        key: "brain.guidance.local_only.body",
        zh_cn: "数据目前不会离开这台电脑，因此未调用云端模型。你可以配置本机离线模型，或切换为「隐私脱敏」在隐去敏感信息后使用云端推理。",
        en: "Your data stays on this Mac, so cloud models are paused. Configure a local model or switch to Privacy Redacted to use cloud AI safely.",
        ja: "データはこの Mac に留まるためクラウド推論は停止中です。ローカルモデルを設定するか、プライバシー匿名化に切り替えてください。",
        ko: "데이터가 이 Mac 에만 머물러 클라우드 추론이 중지되었습니다. 로컬 모델을 설정하거나 개인정보 마스킹으로 전환하세요.",
    },
    I18nEntry {
        key: "brain.guidance.open_ai",
        zh_cn: "前往 AI 与模型",
        en: "Open AI & Models",
        ja: "AI とモデルを開く",
        ko: "AI 및 모델 열기",
    },
    I18nEntry {
        key: "brain.guidance.switch_redacted",
        zh_cn: "切换为隐私脱敏",
        en: "Switch to Hybrid Redacted",
        ja: "プライバシー保護に切替",
        ko: "개인정보 보호로 전환",
    },
    I18nEntry {
        key: "iceberg.nav.audit_log",
        zh_cn: "操作日志",
        en: "Activity Log",
        ja: "操作ログ",
        ko: "활동 로그",
    },
    I18nEntry {
        key: "feedback.category.bug_short",
        zh_cn: "遇到问题",
        en: "Report Issue",
        ja: "不具合報告",
        ko: "문제 신고",
    },
    I18nEntry {
        key: "feedback.category.feature_short",
        zh_cn: "想要新功能",
        en: "Feature Idea",
        ja: "新機能の要望",
        ko: "새 기능 제안",
    },
    I18nEntry {
        key: "feedback.category.polish_short",
        zh_cn: "体验不顺手",
        en: "UX Friction",
        ja: "使いにくい点",
        ko: "사용성 개선",
    },
    I18nEntry {
        key: "feedback.field.include_diagnostics",
        zh_cn: "附带已脱敏的诊断信息",
        en: "Include sanitized diagnostics",
        ja: "マスク済み診断情報を添付",
        ko: "익명화된 진단 정보 포함",
    },
    I18nEntry {
        key: "feedback.action.send",
        zh_cn: "发送反馈",
        en: "Send Feedback",
        ja: "フィードバックを送信",
        ko: "피드백 보내기",
    },
    I18nEntry {
        key: "feedback.action.sent_ok",
        zh_cn: "已安全整理并提交反馈（隐私信息已自动脱敏）",
        en: "Feedback submitted cleanly (private details sanitized)",
        ja: "フィードバックを送信しました（個人情報はマスク済み）",
        ko: "피드백이 안전하게 접수되었습니다 (개인정보 익명화 완료)",
    },
    I18nEntry {
        key: "feedback.channel.github",
        zh_cn: "GitHub 反馈",
        en: "GitHub Issue",
        ja: "GitHub で報告",
        ko: "GitHub 이슈",
    },
    I18nEntry {
        key: "feedback.channel.mailto",
        zh_cn: "邮件发送",
        en: "Send via Email",
        ja: "メールで送信",
        ko: "이메일 보내기",
    },
    I18nEntry {
        key: "jvs.nav.five_plane_hub",
        zh_cn: "隐私与协作",
        en: "Privacy & Modules",
        ja: "プライバシーと連携",
        ko: "개인정보 및 연동",
    },
    I18nEntry {
        key: "chat.empty.subtitle",
        zh_cn: "直接说出你的需求，或点击下方快捷指令开始",
        en: "Ask anything below, or pick a quick action to start",
        ja: "要望を入力するか、下のショートカットから始めましょう",
        ko: "원하는 작업을 입력하거나 아래 빠른 작업을 선택하세요",
    },
    I18nEntry {
        key: "chat.input.placeholder",
        zh_cn: "告诉 jvs 要做什么…",
        en: "Ask jvs anything…",
        ja: "jvs に依頼を入力…",
        ko: "jvs에게 무엇이든 물어보세요…",
    },
    I18nEntry {
        key: "chat.history",
        zh_cn: "历史对话",
        en: "History",
        ja: "履歴",
        ko: "대화 기록",
    },
    I18nEntry {
        key: "chat.topbar.local_only",
        zh_cn: "仅本机",
        en: "On-Device",
        ja: "ローカルのみ",
        ko: "기기 전용",
    },
    I18nEntry {
        key: "chat.topbar.full_cloud",
        zh_cn: "云端协作",
        en: "Full Cloud",
        ja: "クラウド連携",
        ko: "클라우드 협업",
    },
    I18nEntry {
        key: "chat.empty.no_ai_hint",
        zh_cn: "尚未连接 AI 模型 · 前往设置配置 →",
        en: "No AI model connected · Configure in Settings →",
        ja: "AI モデル未接続 · 設定から追加 →",
        ko: "연결된 AI 모델 없음 · 설정에서 구성 →",
    },
    I18nEntry {
        key: "quick.status",
        zh_cn: "总结今天消息",
        en: "Summarize Messages",
        ja: "今日の連絡を要約",
        ko: "오늘 메시지 요약",
    },
    I18nEntry {
        key: "quick.messages",
        zh_cn: "检查网络与设备",
        en: "Network & Devices",
        ja: "通信と端末を確認",
        ko: "네트워크·기기 확인",
    },
    I18nEntry {
        key: "quick.phone",
        zh_cn: "整理当前屏幕",
        en: "Organize Screen",
        ja: "画面を整理",
        ko: "현재 화면 정리",
    },
    I18nEntry {
        key: "quick.project",
        zh_cn: "桌面投屏预览",
        en: "Desktop Preview",
        ja: "画面プレビュー",
        ko: "화면 미리보기",
    },
];

/// Looks up a localized string for `(locale, key)`, falling back cleanly to English if the locale
/// is unknown or the specific entry is empty.
pub fn translate(locale: &str, key: &str) -> &'static str {
    let norm = normalize_core_locale(locale);
    if let Some(entry) = I18N_TABLE.iter().find(|e| e.key == key) {
        let candidate = match norm {
            "zh-CN" => entry.zh_cn,
            "ja" => entry.ja,
            "ko" => entry.ko,
            _ => entry.en,
        };
        if !candidate.is_empty() {
            return candidate;
        }
        return entry.en;
    }
    ""
}

/// Returns the complete key -> localized text map for `locale` (with English fallback).
pub fn i18n_bundle_for_locale(locale: &str) -> BTreeMap<&'static str, &'static str> {
    let norm = normalize_core_locale(locale);
    let mut map = BTreeMap::new();
    for entry in I18N_TABLE {
        let val = match norm {
            "zh-CN" => entry.zh_cn,
            "ja" => entry.ja,
            "ko" => entry.ko,
            _ => entry.en,
        };
        map.insert(entry.key, if val.is_empty() { entry.en } else { val });
    }
    map
}

/// Formats human-readable measured speed strictly without engineering jargon (`TTFT` / `tok/s` in zh).
pub fn format_speed_metrics(locale: &str, ttft_ms: f64, tok_per_sec: f64) -> String {
    let ms = ttft_ms.round().max(1.0) as u64;
    let tps = tok_per_sec.round().max(1.0) as u64;
    match normalize_core_locale(locale) {
        "zh-CN" => format!("首字 {ms} ms · {tps} 字/秒"),
        "ja" => format!("初回 {ms} ms · {tps} 文字/秒"),
        "ko" => format!("첫 응답 {ms} ms · 초당 {tps}자"),
        _ => format!("First token {ms} ms · {tps} tok/s"),
    }
}

/// Maps an atomic capability tag to its concise localized human pill label (never exposing raw
/// code identifiers like `vision_gui` or `fast`).
pub fn capability_human_label(locale: &str, cap_code: &str) -> &'static str {
    let key = match cap_code {
        "chat" => "brain.cap.chat",
        "fast" => "brain.cap.fast",
        "realtime" => "brain.cap.realtime",
        "vision_gui" => "brain.cap.vision_gui",
        "speech" => "brain.cap.speech",
        "local" => "brain.cap.local",
        _ => "brain.cap.chat",
    };
    translate(locale, key)
}

/// Forbidden engineering terms that must NEVER appear in default user-facing UI strings.
pub const FORBIDDEN_BRAIN_UI_JARGON: &[&str] = &[
    "Harness",
    "API Key",
    "Secret Token",
    "Base URL",
    "Endpoint",
    "Reasoning Effort",
    "Thinking Budget",
    "TTFT",
    "Rate Limit",
    "Quota Failover",
    "Fail-Closed",
    "Zero-Tool Sandbox",
    "Agent Card",
    "CRDT",
    "Keychain",
    "0600",
    "vision_gui",
    "Dual-Iceberg",
    "ArcSwap",
    "Hot-Apply",
    "worker_drain",
    "Dead-Man's Switch",
    "ttl_sec",
    "ttl_revert",
    "JSONL",
    "audit.jsonl",
    "tx_id",
    "trace_id",
    "actor_kind",
    "Dry-Run",
    "FSEvents",
];

/// Verifies that every single i18n key is defined and non-empty across all 4 core locales
/// (`zh-CN`, `en`, `ja`, `ko`), has no duplicate keys, and contains zero forbidden engineering jargon.
pub fn verify_i18n_completeness() -> Result<usize, Vec<String>> {
    let mut errors = Vec::new();
    let mut seen = std::collections::BTreeSet::new();

    for entry in I18N_TABLE {
        if !seen.insert(entry.key) {
            errors.push(format!("duplicate i18n key: {}", entry.key));
        }
        let pairs = [
            ("zh-CN", entry.zh_cn),
            ("en", entry.en),
            ("ja", entry.ja),
            ("ko", entry.ko),
        ];
        for (loc, val) in pairs {
            if val.trim().is_empty() {
                errors.push(format!("missing translation for {}[{}]", entry.key, loc));
            }
            for jargon in FORBIDDEN_BRAIN_UI_JARGON {
                if val
                    .to_ascii_lowercase()
                    .contains(&jargon.to_ascii_lowercase())
                {
                    errors.push(format!(
                        "forbidden jargon {:?} in {}[{}]: {:?}",
                        jargon, entry.key, loc, val
                    ));
                }
            }
        }
    }

    // Verify all 44 mandatory keys from sovereign-brain-ui.md §3.2 exist.
    const REQUIRED_SPEC_KEYS: &[&str] = &[
        "brain.nav.title",
        "brain.tabs.local",
        "brain.tabs.cloud",
        "brain.tabs.external",
        "brain.primary.badge",
        "brain.primary.set",
        "brain.empty.title",
        "brain.empty.install_local",
        "brain.empty.borrow_lease",
        "brain.account.auto_switch",
        "brain.account.active",
        "brain.account.standby",
        "brain.account.cooldown",
        "brain.cloud.key_placeholder",
        "brain.cloud.test_fetch",
        "brain.cloud.speed_test",
        "brain.cloud.sort_fastest",
        "brain.cloud.custom",
        "brain.cloud.deprecated",
        "brain.cloud.switch_recommended",
        "brain.route.auto",
        "brain.route.direct",
        "brain.route.via_flx",
        "brain.thinking.label",
        "brain.thinking.auto",
        "brain.thinking.off",
        "brain.thinking.low",
        "brain.thinking.medium",
        "brain.thinking.high",
        "brain.guardrail.qa_only",
        "brain.guardrail.confirm_local",
        "brain.guardrail.auto_allowed",
        "brain.scene.header",
        "brain.scene.follow_primary",
        "brain.scene.planning",
        "brain.scene.realtime",
        "brain.scene.fast",
        "brain.scene.vision",
        "brain.scene.offline",
        "brain.share.action",
        "brain.share.my_devices",
        "brain.share.wearables",
        "brain.share.others",
        "brain.share.revoke",
        "brain.share.remove_device",
        "settings.nav.general",
        "settings.nav.ai_models",
        "settings.nav.permissions",
        "settings.nav.feedback",
        "settings.nav.hub_privacy",
        "settings.nav.advanced",
        "prefs.language.label",
        "prefs.theme.label",
        "prefs.theme.system",
        "prefs.theme.light",
        "prefs.theme.dark",
        // All 45 mandatory keys from sovereign-dual-iceberg-ui.md §6.2
        "iceberg.nav.general",
        "iceberg.nav.brain",
        "iceberg.nav.permissions",
        "iceberg.nav.feedback",
        "iceberg.nav.customized",
        "iceberg.nav.advanced",
        "iceberg.nav.cmdk_hint",
        "iceberg.prefs.sync_others",
        "iceberg.status.applied",
        "iceberg.l2.subtitle",
        "iceberg.l2.reset_one",
        "iceberg.l2.reset_all",
        "iceberg.l2.adjust",
        "iceberg.actor.human",
        "iceberg.actor.ai",
        "iceberg.actor.system",
        "iceberg.cmdk.placeholder",
        "iceberg.cmdk.recent",
        "iceberg.cmdk.suggested",
        "iceberg.cmdk.ask_ai",
        "iceberg.cmdk.no_model",
        "iceberg.cmdk.go_brain",
        "iceberg.confirm.title",
        "iceberg.confirm.apply",
        "iceberg.confirm.cancel",
        "iceberg.rollback.title",
        "iceberg.rollback.countdown",
        "iceberg.rollback.keep",
        "iceberg.rollback.revert",
        "iceberg.toast.ai_done",
        "iceberg.toast.undo",
        "iceberg.ttl.remaining",
        "iceberg.ttl.revert_early",
        "iceberg.ttl.make_permanent",
        "iceberg.adv.open_config",
        "iceberg.adv.audit_log",
        "iceberg.adv.copy_cli",
        "iceberg.adv.snapshot",
        "iceberg.log.filter_all",
        "iceberg.log.filter_ai",
        "iceberg.log.filter_human",
        "iceberg.log.filter_high",
        "iceberg.log.filter_failed",
        "iceberg.log.restore_here",
        "iceberg.log.export",
    ];
    for req in REQUIRED_SPEC_KEYS {
        if !seen.contains(req) {
            errors.push(format!("missing required spec key: {req}"));
        }
    }

    if errors.is_empty() {
        Ok(I18N_TABLE.len())
    } else {
        Err(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};
    use std::sync::atomic::{AtomicU64, Ordering};

    fn make_private_dir(label: &str) -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "sovereign-prefs-test-{}-{}-{id}",
            label,
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create test dir");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).expect("chmod 0700");
        dir
    }

    #[test]
    fn default_prefs_when_missing_returns_system() {
        let dir = make_private_dir("default");
        let store = PrefsStore::in_dir(dir.clone());
        let prefs = store.load_prefs().expect("load missing returns default");
        assert_eq!(prefs.schema, SOVEREIGN_PREFS_SCHEMA);
        assert_eq!(prefs.language, SovereignLanguage::System);
        assert_eq!(prefs.theme, SovereignTheme::System);
        assert!(store.prefs_mtime_ms().is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_and_load_atomic_enforces_0600_and_mtime_detection() {
        let dir = make_private_dir("roundtrip");
        let store = PrefsStore::in_dir(dir.clone());

        let prefs = SovereignPrefs {
            schema: SOVEREIGN_PREFS_SCHEMA.to_string(),
            language: SovereignLanguage::En,
            theme: SovereignTheme::Dark,
            updated_at_ms: 1797480000000,
        };
        store.save_prefs_atomic(&prefs).expect("save atomic");

        let meta = fs::symlink_metadata(store.prefs_path()).expect("stat prefs");
        assert_eq!(meta.permissions().mode() & 0o7777, 0o600);
        assert!(store.prefs_mtime_ms().is_some());

        let loaded = store.load_prefs().expect("load saved");
        assert_eq!(loaded, prefs);

        // Relaxing permissions to 0644 MUST be rejected on read!
        fs::set_permissions(store.prefs_path(), fs::Permissions::from_mode(0o644)).unwrap();
        let err = store.load_prefs().unwrap_err();
        assert_eq!(err.code(), "INSECURE_PERMISSIONS");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_symlink_on_read_and_write() {
        let dir = make_private_dir("symlink");
        let target = dir.join("real.json");
        fs::write(
            &target,
            r#"{"schema":"sovereign.prefs.v1","language":"en","theme":"dark","updated_at_ms":1}"#,
        )
        .unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();

        let link = dir.join("prefs.json");
        symlink(&target, &link).expect("create symlink");

        let store = PrefsStore::in_dir(dir.clone());
        assert!(store.prefs_mtime_ms().is_none());
        let read_err = store.load_prefs().unwrap_err();
        assert_eq!(read_err.code(), "INSECURE_PERMISSIONS");

        let write_err = store
            .save_prefs_atomic(&SovereignPrefs::default())
            .unwrap_err();
        assert_eq!(write_err.code(), "INSECURE_PERMISSIONS");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn four_language_i18n_completeness_and_english_fallback() {
        let count = verify_i18n_completeness().expect("4-language i18n must have 0 missing keys");
        assert!(count >= 55, "expected rich i18n dictionary, got {count}");

        assert_eq!(translate("zh-CN", "brain.nav.title"), "AI 与模型");
        assert_eq!(translate("en", "brain.nav.title"), "AI & Models");
        assert_eq!(translate("ja", "brain.nav.title"), "AI とモデル");
        assert_eq!(translate("ko", "brain.nav.title"), "AI 및 모델");
        // Unknown locale cleanly falls back to English
        assert_eq!(translate("de-DE", "brain.nav.title"), "AI & Models");

        // Mother-tongue self-names always preserved in selector options
        let opts = SovereignLanguage::selector_options("en");
        assert_eq!(opts[0], ("system", "Follow System"));
        assert_eq!(opts[1], ("zh-CN", "简体中文"));
        assert_eq!(opts[2], ("zh-TW", "繁體中文"));
        assert_eq!(opts[3], ("en", "English"));
        assert_eq!(opts[4], ("ja", "日本語"));
        assert_eq!(opts[5], ("ko", "한국어"));

        // Extended BCP-47 roundtrip
        let parsed = SovereignLanguage::from_str("fr-FR").unwrap();
        assert_eq!(parsed, SovereignLanguage::Other("fr-FR".to_string()));
        assert_eq!(parsed.resolve_effective_locale("zh-CN"), "en");

        // Zero-jargon speed formatting
        assert_eq!(
            format_speed_metrics("zh-CN", 320.0, 68.0),
            "首字 320 ms · 68 字/秒"
        );
        assert_eq!(
            format_speed_metrics("en", 320.0, 68.0),
            "First token 320 ms · 68 tok/s"
        );
    }

    #[test]
    fn per_app_prefs_are_physically_isolated_without_legacy_shared_fallback() {
        let dir = make_private_dir("per-app-prefs");
        let store = PrefsStore::in_dir(dir.clone());

        // Legacy shared prefs.json on disk MUST NOT leak into isolated per-app load_app_prefs!
        let legacy = SovereignPrefs {
            schema: SOVEREIGN_PREFS_SCHEMA.to_string(),
            language: SovereignLanguage::Ja,
            theme: SovereignTheme::Dark,
            updated_at_ms: 100,
        };
        store.save_prefs_atomic(&legacy).expect("save legacy prefs");
        assert_eq!(
            store.load_app_prefs("jvs").unwrap().theme,
            SovereignTheme::System
        );
        assert_eq!(
            store.load_app_prefs("flx").unwrap().language,
            SovereignLanguage::System
        );

        // Saving jvs prefs writes ONLY apps/jvs/config.json and NEVER affects flx or legacy prefs.json!
        let jvs_prefs = SovereignPrefs {
            schema: SOVEREIGN_PREFS_SCHEMA.to_string(),
            language: SovereignLanguage::En,
            theme: SovereignTheme::Light,
            updated_at_ms: 200,
        };
        store
            .save_app_prefs_atomic("jvs", &jvs_prefs)
            .expect("save jvs prefs");

        let jvs_loaded = store.load_app_prefs("jvs").unwrap();
        assert_eq!(jvs_loaded.language, SovereignLanguage::En);
        assert_eq!(jvs_loaded.theme, SovereignTheme::Light);

        // flx remains at clean System defaults, and apps/flx/config.json was not created.
        assert!(!store.app_config_path("flx").unwrap().exists());
        assert_eq!(
            store.load_app_prefs("flx").unwrap().theme,
            SovereignTheme::System
        );
        // Legacy API still works for backwards compatibility with older callers.
        assert_eq!(store.load_prefs().unwrap().theme, SovereignTheme::Dark);

        // Saving System defaults omits deviation keys from apps/jvs/config.json.
        let reset = SovereignPrefs {
            schema: SOVEREIGN_PREFS_SCHEMA.to_string(),
            language: SovereignLanguage::System,
            theme: SovereignTheme::System,
            updated_at_ms: 300,
        };
        store
            .save_app_prefs_atomic("jvs", &reset)
            .expect("reset jvs prefs");
        let raw = fs::read_to_string(store.app_config_path("jvs").unwrap()).unwrap();
        let doc: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert!(doc["values"].as_object().unwrap().is_empty());

        // Invalid app_id is rejected.
        assert!(store.load_app_prefs("../evil").is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
