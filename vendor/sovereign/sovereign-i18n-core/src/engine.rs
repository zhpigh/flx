//! Zero-restart `I18nCatalog` engine, language detection, deterministic fallback chain,
//! placeholder formatter, isolated per-app overlay registry, and static completeness validator.

use crate::catalog::{
    CatalogEntry, ExtendedCatalogEntry, BUILTIN_ENTRIES, EXTENDED_BUILTIN_ENTRIES,
    FORBIDDEN_UI_JARGON, REQUIRED_BRAIN_KEYS, REQUIRED_ICEBERG_KEYS, RESERVED_PUBLIC_PREFIXES,
};
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

/// Canonical 6 sovereign app identifiers with isolated per-app language storage (`apps/<app>/config.json`).
pub const SOVEREIGN_APP_IDS: [&str; 6] = ["ori", "emo", "flx", "mgo", "sen", "jvs"];

/// The 4 core locales guaranteed 100% complete across all shared public namespaces.
pub const CORE_LOCALES: [CoreLocale; 4] = [
    CoreLocale::ZhCn,
    CoreLocale::En,
    CoreLocale::Ja,
    CoreLocale::Ko,
];

/// Canonical 13-language selector codes shared verbatim across all 6 sovereign apps
/// (`ori`, `emo`, `flx`, `mgo`, `sen`, `jvs`). Order and count are strictly locked.
pub const STANDARD_LANGUAGE_CODES: [&str; 13] = [
    "system", "zh-CN", "zh-TW", "en", "ja", "ko", "fr", "de", "es", "pt", "ru", "ar", "hi",
];

/// Canonical 13-language `(code, native_display_name)` specification shared verbatim across all
/// 6 sovereign apps. The first entry (`"system"`) is dynamically localized to the active UI
/// language via [`Language::system_label_for_code`].
pub const STANDARD_LANGUAGE_SPECS: [(&str, &str); 13] = [
    ("system", "系统"),
    ("zh-CN", "简体中文"),
    ("zh-TW", "繁體中文"),
    ("en", "English"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("es", "Español"),
    ("pt", "Português"),
    ("ru", "Русский"),
    ("ar", "العربية"),
    ("hi", "हिन्दी"),
];

/// Error returned by `sovereign-i18n-core` APIs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum I18nError {
    InvalidAppId(String),
    EmptyKey,
    ReservedNamespaceViolation { key: String, prefix: &'static str },
    EmptyTranslation { key: String, locale: &'static str },
    PlaceholderMismatch { key: String, detail: String },
}

impl fmt::Display for I18nError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidAppId(app) => write!(
                f,
                "invalid sovereign app_id {app:?}; expected one of: {}",
                SOVEREIGN_APP_IDS.join(", ")
            ),
            Self::EmptyKey => write!(f, "i18n key must not be empty"),
            Self::ReservedNamespaceViolation { key, prefix } => write!(
                f,
                "product overlay cannot overwrite reserved public namespace {prefix:?} (key={key:?})"
            ),
            Self::EmptyTranslation { key, locale } => {
                write!(f, "empty translation for key {key:?} in locale {locale:?}")
            }
            Self::PlaceholderMismatch { key, detail } => {
                write!(f, "placeholder mismatch for key {key:?}: {detail}")
            }
        }
    }
}

impl Error for I18nError {}

/// Resolved core built-in locale (guaranteed 100% key coverage).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CoreLocale {
    ZhCn,
    En,
    Ja,
    Ko,
}

impl CoreLocale {
    pub const fn as_code(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::En => "en",
            Self::Ja => "ja",
            Self::Ko => "ko",
        }
    }

    /// Deterministically normalizes any BCP-47 / POSIX locale tag to one of the 4 core locales.
    /// Unknown locales fall back to `CoreLocale::En`.
    pub fn from_tag(tag: &str) -> Self {
        let cleaned = strip_posix_suffix(tag).to_ascii_lowercase();
        if cleaned == "zh" || cleaned.starts_with("zh-") || cleaned.starts_with("zh_") {
            Self::ZhCn
        } else if cleaned == "ja" || cleaned.starts_with("ja-") || cleaned.starts_with("ja_") {
            Self::Ja
        } else if cleaned == "ko" || cleaned.starts_with("ko-") || cleaned.starts_with("ko_") {
            Self::Ko
        } else {
            Self::En
        }
    }
}

impl fmt::Display for CoreLocale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_code())
    }
}

/// User-facing language preference (`system` by default, plus mother-tongue self-named languages).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub enum Language {
    #[default]
    System,
    ZhCn,
    ZhTw,
    En,
    Ja,
    Ko,
    Other(String),
}

impl Language {
    /// Canonical persisted code stored per-app in `~/.config/sovereign/apps/<app>/config.json`.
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

    /// Mother-tongue self-name (so users can always locate their own language even after
    /// accidentally switching to an unfamiliar script).
    pub fn native_self_name(&self) -> &str {
        match self {
            Self::System => "系统",
            Self::ZhCn => "简体中文",
            Self::ZhTw => "繁體中文",
            Self::En => "English",
            Self::Ja => "日本語",
            Self::Ko => "한국어",
            Self::Other(tag) => match normalize_standard_code(tag) {
                Some("system") => "系统",
                Some("zh-CN") => "简体中文",
                Some("zh-TW") => "繁體中文",
                Some("en") => "English",
                Some("ja") => "日本語",
                Some("ko") => "한국어",
                Some("fr") => "Français",
                Some("de") => "Deutsch",
                Some("es") => "Español",
                Some("pt") => "Português",
                Some("ru") => "Русский",
                Some("ar") => "العربية",
                Some("hi") => "हिन्दी",
                _ => tag.as_str(),
            },
        }
    }

    /// Concise localized label for the `system` entry in language selectors for a [`CoreLocale`].
    pub const fn system_label(effective: CoreLocale) -> &'static str {
        match effective {
            CoreLocale::ZhCn => "系统",
            CoreLocale::En => "System",
            CoreLocale::Ja => "システム",
            CoreLocale::Ko => "시스템",
        }
    }

    /// Concise localized label for the `system` entry across all 13 canonical UI languages.
    pub fn system_label_for_code(code: &str) -> &'static str {
        match normalize_concrete_locale_code(code) {
            "zh-CN" => "系统",
            "zh-TW" => "系統",
            "en" => "System",
            "ja" => "システム",
            "ko" => "시스템",
            "fr" => "Système",
            "de" => "System",
            "es" => "Sistema",
            "pt" => "Sistema",
            "ru" => "Система",
            "ar" => "النظام",
            "hi" => "सिस्टम",
            _ => "System",
        }
    }

    /// Resolves this preference against a detected OS locale into a concrete [`CoreLocale`].
    pub fn resolve(&self, system_locale: &str) -> CoreLocale {
        match self {
            Self::System => CoreLocale::from_tag(system_locale),
            Self::ZhCn | Self::ZhTw => CoreLocale::ZhCn,
            Self::En => CoreLocale::En,
            Self::Ja => CoreLocale::Ja,
            Self::Ko => CoreLocale::Ko,
            Self::Other(tag) => CoreLocale::from_tag(tag),
        }
    }

    /// Returns the canonical 13-item language selector list (`system` + 12 mother-tongue options)
    /// localized for a resolved [`CoreLocale`].
    pub fn selector_options(effective: CoreLocale) -> Vec<LanguageOption> {
        Self::selector_options_for_code(effective.as_code())
    }

    /// Returns the canonical 13-item language selector list (`system` + 12 mother-tongue options)
    /// with item 0 (`system`) dynamically localized for any active canonical language code.
    pub fn selector_options_for_code(active_code: &str) -> Vec<LanguageOption> {
        vec![
            LanguageOption {
                language: Self::System,
                code: "system",
                label: Self::system_label_for_code(active_code),
            },
            LanguageOption {
                language: Self::ZhCn,
                code: "zh-CN",
                label: "简体中文",
            },
            LanguageOption {
                language: Self::ZhTw,
                code: "zh-TW",
                label: "繁體中文",
            },
            LanguageOption {
                language: Self::En,
                code: "en",
                label: "English",
            },
            LanguageOption {
                language: Self::Ja,
                code: "ja",
                label: "日本語",
            },
            LanguageOption {
                language: Self::Ko,
                code: "ko",
                label: "한국어",
            },
            LanguageOption {
                language: Self::Other("fr".to_string()),
                code: "fr",
                label: "Français",
            },
            LanguageOption {
                language: Self::Other("de".to_string()),
                code: "de",
                label: "Deutsch",
            },
            LanguageOption {
                language: Self::Other("es".to_string()),
                code: "es",
                label: "Español",
            },
            LanguageOption {
                language: Self::Other("pt".to_string()),
                code: "pt",
                label: "Português",
            },
            LanguageOption {
                language: Self::Other("ru".to_string()),
                code: "ru",
                label: "Русский",
            },
            LanguageOption {
                language: Self::Other("ar".to_string()),
                code: "ar",
                label: "العربية",
            },
            LanguageOption {
                language: Self::Other("hi".to_string()),
                code: "hi",
                label: "हिन्दी",
            },
        ]
    }
}

impl fmt::Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_code())
    }
}

impl FromStr for Language {
    type Err = I18nError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Ok(Self::System);
        }
        Ok(match normalize_standard_code(trimmed) {
            Some("system") => Self::System,
            Some("zh-CN") => Self::ZhCn,
            Some("zh-TW") => Self::ZhTw,
            Some("en") => Self::En,
            Some("ja") => Self::Ja,
            Some("ko") => Self::Ko,
            Some(code) => Self::Other(code.to_string()),
            None => Self::Other(trimmed.to_string()),
        })
    }
}

/// Option item rendered inside any unified Settings → General language picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageOption {
    pub language: Language,
    pub code: &'static str,
    pub label: &'static str,
}

fn strip_posix_suffix(raw: &str) -> &str {
    let trimmed = raw.trim();
    let without_codeset = trimmed.split('.').next().unwrap_or(trimmed);
    without_codeset
        .split('@')
        .next()
        .unwrap_or(without_codeset)
        .trim()
}

fn normalize_standard_code(raw: &str) -> Option<&'static str> {
    let cleaned = strip_posix_suffix(raw);
    if cleaned.is_empty() {
        return None;
    }
    let norm = cleaned.to_ascii_lowercase().replace('_', "-");
    if norm == "system" || norm == "auto" {
        Some("system")
    } else if norm == "zh-tw"
        || norm == "zh-hk"
        || norm == "zh-mo"
        || norm == "zh-hant"
        || norm.starts_with("zh-hant-")
        || norm.starts_with("zh-tw-")
        || norm.starts_with("zh-hk-")
        || norm.starts_with("zh-mo-")
    {
        Some("zh-TW")
    } else if norm == "zh"
        || norm == "zh-cn"
        || norm == "zh-sg"
        || norm == "zh-hans"
        || norm.starts_with("zh-hans-")
        || norm.starts_with("zh-cn-")
        || norm.starts_with("zh-sg-")
    {
        Some("zh-CN")
    } else if norm == "en" || norm.starts_with("en-") {
        Some("en")
    } else if norm == "ja" || norm.starts_with("ja-") {
        Some("ja")
    } else if norm == "ko" || norm.starts_with("ko-") {
        Some("ko")
    } else if norm == "fr" || norm.starts_with("fr-") {
        Some("fr")
    } else if norm == "de" || norm.starts_with("de-") {
        Some("de")
    } else if norm == "es" || norm.starts_with("es-") {
        Some("es")
    } else if norm == "pt" || norm.starts_with("pt-") {
        Some("pt")
    } else if norm == "ru" || norm.starts_with("ru-") {
        Some("ru")
    } else if norm == "ar" || norm.starts_with("ar-") {
        Some("ar")
    } else if norm == "hi" || norm.starts_with("hi-") {
        Some("hi")
    } else {
        None
    }
}

fn normalize_concrete_locale_code(raw: &str) -> &'static str {
    match normalize_standard_code(raw) {
        Some("system") | None => "en",
        Some(code) => code,
    }
}

/// Detects the current process/OS locale tag from standard POSIX environment variables
/// (`LC_ALL`, `LC_MESSAGES`, `LANG`), falling back deterministically to `"en"`.
pub fn detect_system_locale() -> String {
    let env_vals = [
        std::env::var("LC_ALL").ok(),
        std::env::var("LC_MESSAGES").ok(),
        std::env::var("LANG").ok(),
    ];
    detect_system_locale_from_candidates(env_vals.iter().filter_map(|v| v.as_deref()))
}

/// Deterministic helper for resolving the first usable locale tag from candidate strings.
pub fn detect_system_locale_from_candidates<'a>(
    candidates: impl IntoIterator<Item = &'a str>,
) -> String {
    for raw in candidates {
        let cleaned = strip_posix_suffix(raw);
        if !cleaned.is_empty()
            && !cleaned.eq_ignore_ascii_case("C")
            && !cleaned.eq_ignore_ascii_case("POSIX")
        {
            return cleaned.replace('_', "-");
        }
    }
    "en".to_string()
}

/// Returns the isolated per-app configuration file path (`<sovereign_root>/apps/<app>/config.json`)
/// where each of the 6 sovereign apps stores its OWN independent language preference.
///
/// Enforces the `sovereign.prefs.v1` independent-storage contract: changing one app's language
/// NEVER auto-mutates any sibling app's config.
pub fn app_language_config_path(sovereign_root: &Path, app_id: &str) -> Result<PathBuf, I18nError> {
    let trimmed = app_id.trim();
    if !SOVEREIGN_APP_IDS.contains(&trimmed) {
        return Err(I18nError::InvalidAppId(app_id.to_string()));
    }
    Ok(sovereign_root
        .join("apps")
        .join(trimmed)
        .join("config.json"))
}

/// Product-exclusive 4-language string bundle registered into an [`I18nCatalog`] overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlayStrings {
    pub zh_cn: String,
    pub en: String,
    pub ja: String,
    pub ko: String,
}

impl OverlayStrings {
    pub fn new(
        zh_cn: impl Into<String>,
        en: impl Into<String>,
        ja: impl Into<String>,
        ko: impl Into<String>,
    ) -> Self {
        Self {
            zh_cn: zh_cn.into(),
            en: en.into(),
            ja: ja.into(),
            ko: ko.into(),
        }
    }

    /// Creates a partial overlay where untranslated locales cleanly fall back to `en`.
    pub fn with_en_fallback(en: impl Into<String>) -> Self {
        Self {
            zh_cn: String::new(),
            en: en.into(),
            ja: String::new(),
            ko: String::new(),
        }
    }

    fn get_with_fallback(&self, locale: CoreLocale) -> Option<&str> {
        let primary = match locale {
            CoreLocale::ZhCn => self.zh_cn.as_str(),
            CoreLocale::En => self.en.as_str(),
            CoreLocale::Ja => self.ja.as_str(),
            CoreLocale::Ko => self.ko.as_str(),
        };
        if !primary.trim().is_empty() {
            return Some(primary);
        }
        if !self.en.trim().is_empty() {
            return Some(self.en.as_str());
        }
        if !self.zh_cn.trim().is_empty() {
            return Some(self.zh_cn.as_str());
        }
        if !self.ja.trim().is_empty() {
            return Some(self.ja.as_str());
        }
        if !self.ko.trim().is_empty() {
            return Some(self.ko.as_str());
        }
        None
    }
}

/// Convenience `(key, strings)` item for bulk app overlay registration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppStringEntry {
    pub key: String,
    pub strings: OverlayStrings,
}

impl AppStringEntry {
    pub fn new(
        key: impl Into<String>,
        zh_cn: impl Into<String>,
        en: impl Into<String>,
        ja: impl Into<String>,
        ko: impl Into<String>,
    ) -> Self {
        Self {
            key: key.into(),
            strings: OverlayStrings::new(zh_cn, en, ja, ko),
        }
    }
}

/// Summary report returned by [`I18nCatalog::validate_completeness`] and [`validate_builtin_catalog`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletenessReport {
    pub builtin_key_count: usize,
    pub overlay_key_count: usize,
    pub brain_key_count: usize,
    pub iceberg_key_count: usize,
    pub perm_key_count: usize,
    pub feedback_key_count: usize,
    pub common_key_count: usize,
}

/// Zero-restart hot-switching i18n catalog with built-in 4-language public dictionary and
/// strictly isolated product-exclusive overlay.
#[derive(Debug, Clone)]
pub struct I18nCatalog {
    language: Language,
    system_locale: String,
    overlay: BTreeMap<String, OverlayStrings>,
}

impl Default for I18nCatalog {
    fn default() -> Self {
        Self::new(Language::System)
    }
}

impl I18nCatalog {
    /// Creates a new catalog using the detected OS locale for `Language::System`.
    pub fn new(language: Language) -> Self {
        Self {
            language,
            system_locale: detect_system_locale(),
            overlay: BTreeMap::new(),
        }
    }

    /// Creates a deterministic catalog with an explicit system locale (ideal for tests & headless daemons).
    pub fn with_system_locale(language: Language, system_locale: impl Into<String>) -> Self {
        Self {
            language,
            system_locale: system_locale.into(),
            overlay: BTreeMap::new(),
        }
    }

    /// Returns the configured user language preference (`Language::System` by default).
    pub fn language(&self) -> &Language {
        &self.language
    }

    /// Returns the currently active resolved core locale (`zh-CN` / `en` / `ja` / `ko`).
    pub fn effective_locale(&self) -> CoreLocale {
        self.language.resolve(&self.system_locale)
    }

    /// Returns the currently active canonical 12-locale code (`zh-CN`, `zh-TW`, `en`, `ja`,
    /// `ko`, `fr`, `de`, `es`, `pt`, `ru`, `ar`, `hi`), resolving `Language::System` against
    /// the configured system locale and falling back to `"en"`.
    pub fn active_locale_code(&self) -> &'static str {
        match &self.language {
            Language::System => normalize_concrete_locale_code(&self.system_locale),
            Language::ZhCn => "zh-CN",
            Language::ZhTw => "zh-TW",
            Language::En => "en",
            Language::Ja => "ja",
            Language::Ko => "ko",
            Language::Other(tag) => normalize_concrete_locale_code(tag),
        }
    }

    /// Hot-switches the active language immediately with zero restart.
    pub fn set_language(&mut self, language: Language) -> CoreLocale {
        self.language = language;
        self.effective_locale()
    }

    /// Hot-updates the detected OS locale (e.g. when macOS locale notification fires).
    pub fn set_system_locale(&mut self, system_locale: impl Into<String>) -> CoreLocale {
        self.system_locale = system_locale.into();
        self.effective_locale()
    }

    /// Returns the canonical 13-item language selector entries with mother-tongue self-names.
    pub fn selector_options(&self) -> Vec<LanguageOption> {
        Language::selector_options_for_code(self.active_locale_code())
    }

    /// Registers a single product-exclusive string into the isolated overlay.
    ///
    /// Hard guard: rejects any key under reserved public namespaces (`common.`, `brain.`,
    /// `iceberg.`, `perm.`, `feedback.`) so product overlays NEVER pollute shared public copy.
    pub fn register_app_string(
        &mut self,
        key: impl Into<String>,
        strings: OverlayStrings,
    ) -> Result<(), I18nError> {
        let key = key.into();
        let trimmed = key.trim();
        if trimmed.is_empty() {
            return Err(I18nError::EmptyKey);
        }
        for &prefix in RESERVED_PUBLIC_PREFIXES {
            if trimmed.starts_with(prefix) {
                return Err(I18nError::ReservedNamespaceViolation {
                    key: trimmed.to_string(),
                    prefix,
                });
            }
        }
        if strings.en.trim().is_empty() && strings.zh_cn.trim().is_empty() {
            return Err(I18nError::EmptyTranslation {
                key: trimmed.to_string(),
                locale: "en",
            });
        }
        self.overlay.insert(trimmed.to_string(), strings);
        Ok(())
    }

    /// Bulk-registers product-exclusive strings into the isolated overlay.
    ///
    /// Validates every entry atomically before committing so a single bad key cannot partially
    /// mutate the overlay.
    pub fn register_app_strings(
        &mut self,
        entries: impl IntoIterator<Item = AppStringEntry>,
    ) -> Result<usize, I18nError> {
        let collected: Vec<AppStringEntry> = entries.into_iter().collect();
        for entry in &collected {
            let trimmed = entry.key.trim();
            if trimmed.is_empty() {
                return Err(I18nError::EmptyKey);
            }
            for &prefix in RESERVED_PUBLIC_PREFIXES {
                if trimmed.starts_with(prefix) {
                    return Err(I18nError::ReservedNamespaceViolation {
                        key: trimmed.to_string(),
                        prefix,
                    });
                }
            }
            if entry.strings.en.trim().is_empty() && entry.strings.zh_cn.trim().is_empty() {
                return Err(I18nError::EmptyTranslation {
                    key: trimmed.to_string(),
                    locale: "en",
                });
            }
        }
        let count = collected.len();
        for entry in collected {
            self.overlay
                .insert(entry.key.trim().to_string(), entry.strings);
        }
        Ok(count)
    }

    /// Number of product-exclusive overlay keys currently registered.
    pub fn overlay_len(&self) -> usize {
        self.overlay.len()
    }

    /// Looks up a localized string for the currently active locale using the deterministic
    /// fallback chain:
    /// 1. Built-in public catalog (`active locale` -> `en` -> `zh-CN`)
    /// 2. Product overlay (`active locale` -> `en` -> any non-empty locale)
    /// 3. Key itself (guaranteed NEVER to return an empty string)
    pub fn get<'a>(&'a self, key: &'a str) -> &'a str {
        self.get_for(self.effective_locale(), key)
    }

    /// Looks up a localized string for an explicit [`CoreLocale`] (never returns empty).
    pub fn get_for<'a>(&'a self, locale: CoreLocale, key: &'a str) -> &'a str {
        if let Some(entry) = find_builtin(key) {
            let primary = match locale {
                CoreLocale::ZhCn => entry.zh_cn,
                CoreLocale::En => entry.en,
                CoreLocale::Ja => entry.ja,
                CoreLocale::Ko => entry.ko,
            };
            if !primary.trim().is_empty() {
                return primary;
            }
            if !entry.en.trim().is_empty() {
                return entry.en;
            }
            if !entry.zh_cn.trim().is_empty() {
                return entry.zh_cn;
            }
        }

        if let Some(ov) = self.overlay.get(key) {
            if let Some(val) = ov.get_with_fallback(locale) {
                return val;
            }
        }

        let trimmed = key.trim();
        if trimmed.is_empty() {
            "?"
        } else {
            trimmed
        }
    }

    /// Looks up a localized string for the active canonical language across all 13 standard
    /// languages (`zh-CN`, `zh-TW`, `en`, `ja`, `ko`, `fr`, `de`, `es`, `pt`, `ru`, `ar`, `hi`),
    /// resolving `Language::System` against `system_locale`, checking product overlays, and
    /// falling back deterministically (`active` -> `en` -> `key`, never empty).
    pub fn translate_for_active<'a>(&'a self, key: &'a str) -> &'a str {
        let active_code = self.active_locale_code();
        if find_builtin(key).is_some() {
            return translate_for_code(active_code, key);
        }
        if let Some(ov) = self.overlay.get(key) {
            if let Some(val) = ov.get_with_fallback(self.effective_locale()) {
                return val;
            }
        }
        let trimmed = key.trim();
        if trimmed.is_empty() {
            "?"
        } else {
            trimmed
        }
    }

    /// Formats a localized template for the active canonical 13-language code.
    pub fn format_for_active(&self, key: &str, vars: &[(&str, &str)]) -> String {
        format_template(self.translate_for_active(key), vars)
    }

    /// Formats a localized template by substituting `{name}` placeholders in a single pass
    /// (preventing recursive expansion if substituted values themselves contain `{...}`).
    pub fn format(&self, key: &str, vars: &[(&str, &str)]) -> String {
        format_template(self.get(key), vars)
    }

    /// Formats a localized template for an explicit [`CoreLocale`].
    pub fn format_for(&self, locale: CoreLocale, key: &str, vars: &[(&str, &str)]) -> String {
        format_template(self.get_for(locale, key), vars)
    }

    /// Exports the full flat map (public catalog + product overlay) for the active locale.
    pub fn export_bundle(&self) -> BTreeMap<String, String> {
        let locale = self.effective_locale();
        let mut out = BTreeMap::new();
        for entry in BUILTIN_ENTRIES {
            out.insert(
                entry.key.to_string(),
                self.get_for(locale, entry.key).to_string(),
            );
        }
        for (key, ov) in &self.overlay {
            if let Some(val) = ov.get_with_fallback(locale) {
                out.insert(key.clone(), val.to_string());
            }
        }
        out
    }

    /// Runs full static completeness, placeholder-parity, jargon-free, and emoji-free validation
    /// across the built-in 4-language catalog and all registered product overlays.
    pub fn validate_completeness(&self) -> Result<CompletenessReport, Vec<String>> {
        let mut errors = Vec::new();
        let mut report = match validate_builtin_catalog() {
            Ok(r) => r,
            Err(mut e) => {
                errors.append(&mut e);
                CompletenessReport {
                    builtin_key_count: BUILTIN_ENTRIES.len(),
                    overlay_key_count: 0,
                    brain_key_count: 0,
                    iceberg_key_count: 0,
                    perm_key_count: 0,
                    feedback_key_count: 0,
                    common_key_count: 0,
                }
            }
        };

        for (key, ov) in &self.overlay {
            let pairs = [
                ("zh-CN", ov.zh_cn.as_str()),
                ("en", ov.en.as_str()),
                ("ja", ov.ja.as_str()),
                ("ko", ov.ko.as_str()),
            ];
            let non_empty: Vec<(&str, &str)> = pairs
                .into_iter()
                .filter(|(_, v)| !v.trim().is_empty())
                .collect();
            if non_empty.is_empty() {
                errors.push(format!("overlay key {key:?} has no non-empty translations"));
                continue;
            }
            let expected_vars = extract_placeholders(non_empty[0].1);
            for (loc, val) in non_empty {
                let vars = extract_placeholders(val);
                if vars != expected_vars {
                    errors.push(format!(
                        "overlay placeholder mismatch in {key}[{loc}]: expected {expected_vars:?}, got {vars:?}"
                    ));
                }
                check_jargon_and_emoji(key, loc, val, &mut errors);
            }
        }

        report.overlay_key_count = self.overlay.len();
        if errors.is_empty() {
            Ok(report)
        } else {
            Err(errors)
        }
    }
}

/// Fast lookup of a built-in public catalog entry by key.
pub fn find_builtin(key: &str) -> Option<&'static CatalogEntry> {
    BUILTIN_ENTRIES.iter().find(|entry| entry.key == key)
}

/// Fast lookup of an extended 8-locale built-in catalog entry by key.
pub fn find_extended_builtin(key: &str) -> Option<&'static ExtendedCatalogEntry> {
    EXTENDED_BUILTIN_ENTRIES
        .iter()
        .find(|entry| entry.key == key)
}

/// Pure one-liner lookup against the built-in 4-locale core public catalog (never returns empty).
pub fn translate(locale_tag: &str, key: &str) -> &'static str {
    let locale = CoreLocale::from_tag(locale_tag);
    if let Some(entry) = find_builtin(key) {
        let val = entry.for_core_code(locale.as_code());
        if !val.trim().is_empty() {
            return val;
        }
        if !entry.en.trim().is_empty() {
            return entry.en;
        }
    }
    if key.trim().is_empty() {
        "?"
    } else {
        // Only static keys can return `'static str`; for unknown keys fall back to `"?"`
        // unless using `I18nCatalog::get` or `translate_for_code` which preserve `key` lifetime.
        "?"
    }
}

/// 13-language canonical lookup (`zh-CN`, `zh-TW`, `en`, `ja`, `ko`, `fr`, `de`, `es`, `pt`,
/// `ru`, `ar`, `hi`, plus BCP-47 regional/script variants) with deterministic graceful fallback:
/// `requested locale` -> `en` -> `key` (or `"?"` if `key` is empty/whitespace). Never returns `""`.
pub fn translate_for_code<'a>(code: &str, key: &'a str) -> &'a str {
    let canonical = normalize_concrete_locale_code(code);
    if matches!(
        canonical,
        "zh-TW" | "fr" | "de" | "es" | "pt" | "ru" | "ar" | "hi"
    ) {
        if let Some(ext) = find_extended_builtin(key) {
            if let Some(val) = ext.for_extended_code(canonical) {
                if !val.trim().is_empty() {
                    return val;
                }
            }
        }
        if let Some(entry) = find_builtin(key) {
            if !entry.en.trim().is_empty() {
                return entry.en;
            }
            if !entry.zh_cn.trim().is_empty() {
                return entry.zh_cn;
            }
        }
    } else if let Some(entry) = find_builtin(key) {
        let val = entry.for_core_code(canonical);
        if !val.trim().is_empty() {
            return val;
        }
        if !entry.en.trim().is_empty() {
            return entry.en;
        }
        if !entry.zh_cn.trim().is_empty() {
            return entry.zh_cn;
        }
    }

    let trimmed = key.trim();
    if trimmed.is_empty() {
        "?"
    } else {
        trimmed
    }
}

/// Single-pass `{name}` placeholder substitution without recursive re-expansion.
pub fn format_template(template: &str, vars: &[(&str, &str)]) -> String {
    if vars.is_empty() || !template.contains('{') {
        return template.to_string();
    }
    let mut out = String::with_capacity(template.len() + 16);
    let bytes = template.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            if let Some(rel_end) = template[i + 1..].find('}') {
                let name = &template[i + 1..i + 1 + rel_end];
                if !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    if let Some((_, val)) = vars.iter().find(|(k, _)| *k == name) {
                        out.push_str(val);
                        i = i + 1 + rel_end + 1;
                        continue;
                    }
                }
            }
        }
        let ch = template[i..].chars().next().expect("valid utf8 boundary");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Extracts all `{var}` placeholder identifiers from a template string.
pub fn extract_placeholders(template: &str) -> BTreeSet<String> {
    let mut vars = BTreeSet::new();
    let bytes = template.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            if let Some(rel_end) = template[i + 1..].find('}') {
                let name = &template[i + 1..i + 1 + rel_end];
                if !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    vars.insert(name.to_string());
                    i = i + 1 + rel_end + 1;
                    continue;
                }
            }
        }
        let ch = template[i..].chars().next().expect("valid utf8 boundary");
        i += ch.len_utf8();
    }
    vars
}

fn contains_forbidden_emoji(s: &str) -> Option<char> {
    for ch in s.chars() {
        let cp = u32::from(ch);
        if (0x1F300..=0x1FAFF).contains(&cp)
            || (0x2600..=0x26FF).contains(&cp)
            || (0x1F1E6..=0x1F1FF).contains(&cp)
            || cp == 0xFE0F
        {
            return Some(ch);
        }
    }
    None
}

fn check_jargon_and_emoji(key: &str, loc: &str, val: &str, errors: &mut Vec<String>) {
    let lower = val.to_ascii_lowercase();
    for &jargon in FORBIDDEN_UI_JARGON {
        if lower.contains(&jargon.to_ascii_lowercase()) || val.contains(jargon) {
            errors.push(format!(
                "forbidden jargon {jargon:?} in {key}[{loc}] = {val:?}"
            ));
        }
    }
    if let Some(emoji) = contains_forbidden_emoji(val) {
        errors.push(format!(
            "forbidden emoji U+{:04X} in {key}[{loc}] = {val:?}",
            u32::from(emoji)
        ));
    }
}

/// Validates the entire built-in 4-language public catalog (`common.*`, `brain.*`, `iceberg.*`,
/// `perm.*`, `feedback.*`):
/// - zero duplicate keys
/// - zero missing or empty values across `zh-CN`, `en`, `ja`, `ko`
/// - identical `{placeholder}` variable sets across all 4 languages
/// - zero forbidden engineering jargon and zero emoji
/// - 100% presence of all 45 `brain.*` (§3.2) and all 45 `iceberg.*` (§6.2) spec keys
pub fn validate_builtin_catalog() -> Result<CompletenessReport, Vec<String>> {
    let mut errors = Vec::new();
    let mut seen = BTreeSet::new();
    let mut common_count = 0usize;
    let mut brain_count = 0usize;
    let mut iceberg_count = 0usize;
    let mut perm_count = 0usize;
    let mut feedback_count = 0usize;

    for entry in BUILTIN_ENTRIES {
        if !seen.insert(entry.key) {
            errors.push(format!("duplicate built-in key: {}", entry.key));
        }
        if entry.key.starts_with("common.") {
            common_count += 1;
        } else if entry.key.starts_with("brain.") {
            brain_count += 1;
        } else if entry.key.starts_with("iceberg.") {
            iceberg_count += 1;
        } else if entry.key.starts_with("perm.") {
            perm_count += 1;
        } else if entry.key.starts_with("feedback.") {
            feedback_count += 1;
        }

        let pairs = [
            ("zh-CN", entry.zh_cn),
            ("en", entry.en),
            ("ja", entry.ja),
            ("ko", entry.ko),
        ];
        let expected_vars = extract_placeholders(entry.en);
        for (loc, val) in pairs {
            if val.trim().is_empty() {
                errors.push(format!("empty translation for {}[{loc}]", entry.key));
                continue;
            }
            let vars = extract_placeholders(val);
            if vars != expected_vars {
                errors.push(format!(
                    "placeholder mismatch for {}[{loc}]: expected {expected_vars:?}, got {vars:?}",
                    entry.key
                ));
            }
            check_jargon_and_emoji(entry.key, loc, val, &mut errors);
        }
    }

    for &required in REQUIRED_BRAIN_KEYS {
        if !seen.contains(required) {
            errors.push(format!("missing required brain.* spec key: {required}"));
        }
    }
    for &required in REQUIRED_ICEBERG_KEYS {
        if !seen.contains(required) {
            errors.push(format!("missing required iceberg.* spec key: {required}"));
        }
    }

    let mut seen_extended = BTreeSet::new();
    for ext in EXTENDED_BUILTIN_ENTRIES {
        if !seen_extended.insert(ext.key) {
            errors.push(format!("duplicate extended built-in key: {}", ext.key));
        }
        let Some(base) = find_builtin(ext.key) else {
            errors.push(format!(
                "extended built-in key {} is missing from BUILTIN_ENTRIES",
                ext.key
            ));
            continue;
        };
        let expected_vars = extract_placeholders(base.en);
        let pairs = [
            ("zh-TW", ext.zh_tw),
            ("fr", ext.fr),
            ("de", ext.de),
            ("es", ext.es),
            ("pt", ext.pt),
            ("ru", ext.ru),
            ("ar", ext.ar),
            ("hi", ext.hi),
        ];
        for (loc, val) in pairs {
            if val.trim().is_empty() {
                errors.push(format!("empty extended translation for {}[{loc}]", ext.key));
                continue;
            }
            let vars = extract_placeholders(val);
            if vars != expected_vars {
                errors.push(format!(
                    "extended placeholder mismatch for {}[{loc}]: expected {expected_vars:?}, got {vars:?}",
                    ext.key
                ));
            }
            check_jargon_and_emoji(ext.key, loc, val, &mut errors);
        }
    }

    if errors.is_empty() {
        Ok(CompletenessReport {
            builtin_key_count: BUILTIN_ENTRIES.len(),
            overlay_key_count: 0,
            brain_key_count: brain_count,
            iceberg_key_count: iceberg_count,
            perm_key_count: perm_count,
            feedback_key_count: feedback_count,
            common_key_count: common_count,
        })
    } else {
        Err(errors)
    }
}
