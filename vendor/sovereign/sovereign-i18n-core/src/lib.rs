//! `sovereign-i18n-core`: zero-dependency unified 13-language canonical i18n engine
//! (`system` + `zh-CN`, `zh-TW`, `en`, `ja`, `ko`, `fr`, `de`, `es`, `pt`, `ru`, `ar`, `hi`),
//! built-in public dictionary (`common.*`, `brain.*`, `iceberg.*`, `perm.*`, `feedback.*`),
//! and strictly isolated per-app overlay registry shared across all 6 sovereign apps
//! (`ori`, `emo`, `flx`, `mgo`, `sen`, `jvs`).
//!
//! Design invariants:
//! - Zero external crates (`std` only) and `#![forbid(unsafe_code)]`.
//! - Single canonical 13-language selector list & order locked across all 6 apps.
//! - Default language is `Language::System`; mother-tongue self-names never translate away.
//! - Zero-restart hot switching via [`I18nCatalog::set_language`].
//! - Deterministic fallback chain (`active` -> `en` -> key), NEVER returning an empty string.
//! - Product overlays can ONLY register app-exclusive keys and can NEVER pollute shared public
//!   namespaces (`common.*`, `brain.*`, `iceberg.*`, `perm.*`, `feedback.*`).
//! - Per-app language preference is stored independently in `~/.config/sovereign/apps/<app>/config.json`.

#![forbid(unsafe_code)]

pub mod catalog;
pub mod engine;

pub use catalog::{
    CatalogEntry, ExtendedCatalogEntry, BUILTIN_ENTRIES, EXTENDED_BUILTIN_ENTRIES,
    FORBIDDEN_UI_JARGON, REQUIRED_BRAIN_KEYS, REQUIRED_ICEBERG_KEYS, RESERVED_PUBLIC_PREFIXES,
};
pub use engine::{
    app_language_config_path, detect_system_locale, detect_system_locale_from_candidates,
    extract_placeholders, find_builtin, find_extended_builtin, format_template, translate,
    translate_for_code, validate_builtin_catalog, AppStringEntry, CompletenessReport, CoreLocale,
    I18nCatalog, I18nError, Language, LanguageOption, OverlayStrings, CORE_LOCALES,
    SOVEREIGN_APP_IDS, STANDARD_LANGUAGE_CODES, STANDARD_LANGUAGE_SPECS,
};
