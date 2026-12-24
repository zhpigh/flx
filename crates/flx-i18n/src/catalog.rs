use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::str::FromStr;

pub use crate::sovereign::extract_placeholders;
use crate::sovereign::{
    SovereignI18nCatalog, SovereignLanguage, build_flx_sovereign_catalog, format_template,
    sovereign_catalog_for_locale,
};
use thiserror::Error;

use crate::envelope::LocalizedMessage;
use crate::keys::{Locale, MessageKey};
use crate::registry::{canonicalize_bcp47, detect_system_locale, fallback_chain};

/// Embedded English dictionary (compile-time single source of truth).
pub const EMBEDDED_EN_JSON: &str = include_str!("../../../locales/en.json");
/// Embedded Simplified Chinese dictionary (compile-time single source of truth).
pub const EMBEDDED_ZH_HANS_JSON: &str = include_str!("../../../locales/zh-Hans.json");

#[derive(Debug, Error)]
pub enum PackError {
    #[error("invalid BCP-47 locale tag: {0}")]
    InvalidLocaleTag(String),
    #[error("invalid JSON in locale pack {locale}: {source}")]
    InvalidJson {
        locale: String,
        source: serde_json::Error,
    },
    #[error("empty translation value for key '{key}' in locale '{locale}'")]
    EmptyValue { locale: String, key: String },
    #[error("forbidden printf-style placeholder in key '{key}' of locale '{locale}'")]
    PrintfPlaceholderForbidden { locale: String, key: String },
    #[error("placeholder mismatch for key '{key}' in locale '{locale}'")]
    PlaceholderMismatch { locale: String, key: String },
    #[error("I/O error reading locale pack directory: {0}")]
    Io(#[from] std::io::Error),
}

/// Runtime-extensible locale catalog with embedded `en` + `zh-Hans`, external JSON hot-loading,
/// and unified `sovereign-i18n-core` public dictionary (`common.* / brain.* / iceberg.* / perm.* /
/// feedback.*`) plus strictly isolated `flx.*` product overlay.
#[derive(Debug, Clone)]
pub struct LocaleCatalog {
    packs: Vec<(String, Vec<(String, String)>)>,
    reference_placeholders: Vec<(String, BTreeSet<String>)>,
    sovereign: SovereignI18nCatalog,
}

impl Default for LocaleCatalog {
    fn default() -> Self {
        Self::new()
    }
}

fn parse_locale_map(json_str: &str) -> Result<Vec<(String, String)>, serde_json::Error> {
    let val: serde_json::Value = serde_json::from_str(json_str)?;
    let Some(obj) = val.as_object() else {
        return Err(serde::de::Error::custom("expected JSON object"));
    };
    let mut out = Vec::with_capacity(obj.len());
    for (k, v) in obj {
        let Some(vs) = v.as_str() else {
            return Err(serde::de::Error::custom("expected string value"));
        };
        out.push((k.clone(), vs.to_string()));
    }
    Ok(out)
}

impl LocaleCatalog {
    /// Construct a catalog loaded with embedded `en` and `zh-Hans` dictionaries.
    pub fn new() -> Self {
        let en_map =
            parse_locale_map(EMBEDDED_EN_JSON).expect("embedded en.json must be valid JSON");
        let zh_map = parse_locale_map(EMBEDDED_ZH_HANS_JSON)
            .expect("embedded zh-Hans.json must be valid JSON");

        let reference_placeholders = en_map
            .iter()
            .map(|(k, v)| (k.clone(), extract_placeholders(v)))
            .collect();

        let packs = vec![
            (Locale::En.as_tag().to_string(), en_map),
            (Locale::ZhHans.as_tag().to_string(), zh_map),
        ];

        Self {
            packs,
            reference_placeholders,
            sovereign: build_flx_sovereign_catalog(SovereignLanguage::System),
        }
    }

    /// Borrow the underlying `sovereign-i18n-core` shared catalog with `flx.*` overlay.
    pub fn sovereign(&self) -> &SovereignI18nCatalog {
        &self.sovereign
    }

    /// Build a `sovereign-i18n-core` catalog hot-switched to `locale_pref` (`"system"` or BCP-47).
    pub fn sovereign_for_locale(locale_pref: &str) -> SovereignI18nCatalog {
        sovereign_catalog_for_locale(locale_pref)
    }

    /// Translate any shared public key (`common.* / brain.* / iceberg.* / perm.* / feedback.*`)
    /// or `flx.*` overlay key through `sovereign-i18n-core` without duplicating public copy.
    pub fn translate_shared(&self, locale_pref: &str, key: &str, vars: &[(&str, &str)]) -> String {
        let mut cat = self.sovereign.clone();
        let lang = SovereignLanguage::from_str(locale_pref).unwrap_or(SovereignLanguage::System);
        cat.set_language(lang);
        cat.format(key, vars)
    }

    fn get_pack(&self, tag: &str) -> Option<&[(String, String)]> {
        self.packs
            .iter()
            .find(|(k, _)| k == tag)
            .map(|(_, m)| m.as_slice())
    }

    fn get_msg<'a>(pack: &'a [(String, String)], key: &str) -> Option<&'a str> {
        pack.binary_search_by(|(k, _)| k.as_str().cmp(key))
            .ok()
            .map(|i| pack[i].1.as_str())
    }

    /// Total embedded dictionary byte size (en.json + zh-Hans.json).
    pub const fn embedded_byte_size() -> usize {
        EMBEDDED_EN_JSON.len() + EMBEDDED_ZH_HANS_JSON.len()
    }

    /// Return all currently loaded canonical locale tags.
    pub fn loaded_locales(&self) -> Vec<String> {
        let mut out: Vec<String> = self.packs.iter().map(|(k, _)| k.clone()).collect();
        for i in 1..out.len() {
            let mut j = i;
            while j > 0 && out[j - 1] > out[j] {
                out.swap(j - 1, j);
                j -= 1;
            }
        }
        out
    }

    /// Validate and load an external JSON locale pack into memory.
    /// Partial packs are allowed: missing keys automatically fall back along the BCP-47 fallback chain.
    pub fn load_pack_json(&mut self, tag: &str, json_str: &str) -> Result<String, PackError> {
        let canonical =
            canonicalize_bcp47(tag).ok_or_else(|| PackError::InvalidLocaleTag(tag.to_string()))?;
        let parsed = parse_locale_map(json_str).map_err(|source| PackError::InvalidJson {
            locale: canonical.clone(),
            source,
        })?;

        self.validate_pack(&canonical, &parsed)?;
        if let Some((_, existing)) = self.packs.iter_mut().find(|(k, _)| k == &canonical) {
            *existing = parsed;
        } else {
            self.packs.push((canonical.clone(), parsed));
        }
        Ok(canonical)
    }

    /// Hot-load all `<bcp47>.json` packs from an external directory (skipping metadata `manifest.json`).
    pub fn load_external_dir(&mut self, dir: &Path) -> Result<Vec<String>, PackError> {
        let mut loaded = Vec::new();
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if stem.eq_ignore_ascii_case("manifest") {
                continue;
            }
            let content = fs::read_to_string(&path)?;
            let canonical = self.load_pack_json(stem, &content)?;
            loaded.push(canonical);
        }
        for i in 1..loaded.len() {
            let mut j = i;
            while j > 0 && loaded[j - 1] > loaded[j] {
                loaded.swap(j - 1, j);
                j -= 1;
            }
        }
        Ok(loaded)
    }

    /// Resolve a locale preference (`"system"` or BCP-47 tag) to the effective canonical tag.
    pub fn resolve_locale(&self, locale_pref: &str) -> String {
        let requested =
            if locale_pref.trim().eq_ignore_ascii_case("system") || locale_pref.trim().is_empty() {
                detect_system_locale()
            } else {
                canonicalize_bcp47(locale_pref).unwrap_or_else(|| "en".to_string())
            };

        for candidate in fallback_chain(&requested) {
            if self.get_pack(&candidate).is_some() {
                return candidate;
            }
        }
        "en".to_string()
    }

    /// Render a `MessageKey` for a locale preference using explicit per-key fallback down to `en`.
    pub fn render(
        &self,
        locale_pref: &str,
        key: MessageKey,
        params: &BTreeMap<String, String>,
    ) -> (String, LocalizedMessage) {
        let requested =
            if locale_pref.trim().eq_ignore_ascii_case("system") || locale_pref.trim().is_empty() {
                detect_system_locale()
            } else {
                canonicalize_bcp47(locale_pref).unwrap_or_else(|| "en".to_string())
            };

        let chain = fallback_chain(&requested);
        let active_locale = chain
            .iter()
            .find(|c| self.get_pack(c).is_some())
            .cloned()
            .unwrap_or_else(|| "en".to_string());

        let key_str = key.as_str();
        let template = chain
            .iter()
            .find_map(|tag| self.get_pack(tag).and_then(|m| Self::get_msg(m, key_str)))
            .or_else(|| self.get_pack("en").and_then(|m| Self::get_msg(m, key_str)))
            .unwrap_or(key_str);

        let localized = interpolate(template, params);
        (
            active_locale,
            LocalizedMessage {
                key,
                params: params.clone(),
                localized,
            },
        )
    }

    /// Render directly using a compile-time `Locale`.
    pub fn render_builtin(
        &self,
        locale: Locale,
        key: MessageKey,
        params: &BTreeMap<String, String>,
    ) -> LocalizedMessage {
        self.render(locale.as_tag(), key, params).1
    }

    fn validate_pack(&self, locale: &str, pack: &[(String, String)]) -> Result<(), PackError> {
        for (key, value) in pack {
            if value.trim().is_empty() {
                return Err(PackError::EmptyValue {
                    locale: locale.to_string(),
                    key: key.clone(),
                });
            }
            if contains_printf_placeholder(value) {
                return Err(PackError::PrintfPlaceholderForbidden {
                    locale: locale.to_string(),
                    key: key.clone(),
                });
            }
            if let Ok(idx) = self
                .reference_placeholders
                .binary_search_by(|(k, _)| k.as_str().cmp(key.as_str()))
            {
                let expected_ph = &self.reference_placeholders[idx].1;
                let actual_ph = extract_placeholders(value);
                if &actual_ph != expected_ph {
                    return Err(PackError::PlaceholderMismatch {
                        locale: locale.to_string(),
                        key: key.clone(),
                    });
                }
            }
        }
        Ok(())
    }
}

/// Detect forbidden printf-style placeholders (`%s`, `%d`, `%1$s`, `%f`, etc.).
pub fn contains_printf_placeholder(template: &str) -> bool {
    let bytes = template.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let mut j = i + 1;
            if j < bytes.len() && bytes[j] == b'%' {
                i += 2;
                continue;
            }
            // Optional positional index `1$`
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'$' {
                j += 1;
            }
            if j < bytes.len() && matches!(bytes[j], b's' | b'd' | b'i' | b'u' | b'f' | b'x') {
                return true;
            }
        }
        i += 1;
    }
    false
}

fn interpolate(template: &str, params: &BTreeMap<String, String>) -> String {
    if params.is_empty() {
        return template.to_string();
    }
    let pairs: Vec<(&str, &str)> = params
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    format_template(template, &pairs)
}
