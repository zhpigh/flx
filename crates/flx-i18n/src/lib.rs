//! Global i18n catalog, compact BCP-47 registry, and two-layer response envelope for `flx`.

pub mod catalog;
pub mod envelope;
pub mod keys;
#[cfg(target_os = "macos")]
mod macos_locale;
pub mod registry;
pub mod registry_data;
pub mod sovereign;

pub use catalog::{
    EMBEDDED_EN_JSON, EMBEDDED_ZH_HANS_JSON, LocaleCatalog, PackError, contains_printf_placeholder,
    extract_placeholders,
};
pub use envelope::{
    EnvelopeInput, LocalizedMessage, ResponseCode, ResponseEnvelope, redact_sensitive,
};
pub use keys::{Locale, MessageKey};
pub use registry::{
    canonicalize_bcp47, detect_system_locale, direction_for, fallback_chain,
    global_locale_registry, lookup_locale,
};
pub use registry_data::{GLOBAL_LOCALE_REGISTRY, LocaleMeta, TextDirection};
pub use sovereign::{
    AppStringEntry, BUILTIN_ENTRIES, CoreLocale, I18nError, LanguageOption, OverlayStrings,
    RESERVED_PUBLIC_PREFIXES, SovereignI18nCatalog, SovereignLanguage, app_language_config_path,
    build_flx_sovereign_catalog, format_template, sovereign_catalog_for_locale,
    translate_sovereign, validate_builtin_catalog,
};

/// Helper macro/function to build a parameter map cleanly.
#[inline(never)]
pub fn params(pairs: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
    let mut map = std::collections::BTreeMap::new();
    for &(k, v) in pairs {
        map.insert(k.to_string(), v.to_string());
    }
    map
}
