use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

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

/// Runtime-extensible locale catalog with embedded `en` + `zh-Hans` and external JSON hot-loading.
#[derive(Debug, Clone)]
pub struct LocaleCatalog {
    packs: BTreeMap<String, BTreeMap<String, String>>,
    reference_placeholders: BTreeMap<String, BTreeSet<String>>,
}

impl Default for LocaleCatalog {
    fn default() -> Self {
        Self::new()
    }
}

impl LocaleCatalog {
    /// Construct a catalog loaded with embedded `en` and `zh-Hans` dictionaries.
    pub fn new() -> Self {
        let en_map: BTreeMap<String, String> =
            serde_json::from_str(EMBEDDED_EN_JSON).expect("embedded en.json must be valid JSON");
        let zh_map: BTreeMap<String, String> = serde_json::from_str(EMBEDDED_ZH_HANS_JSON)
            .expect("embedded zh-Hans.json must be valid JSON");

        let reference_placeholders = en_map
            .iter()
            .map(|(k, v)| (k.clone(), extract_placeholders(v)))
            .collect();

        let mut packs = BTreeMap::new();
        packs.insert(Locale::En.as_tag().to_string(), en_map);
        packs.insert(Locale::ZhHans.as_tag().to_string(), zh_map);

        Self {
            packs,
            reference_placeholders,
        }
    }

    /// Total embedded dictionary byte size (en.json + zh-Hans.json).
    pub const fn embedded_byte_size() -> usize {
        EMBEDDED_EN_JSON.len() + EMBEDDED_ZH_HANS_JSON.len()
    }

    /// Return all currently loaded canonical locale tags.
    pub fn loaded_locales(&self) -> Vec<String> {
        self.packs.keys().cloned().collect()
    }

    /// Validate and load an external JSON locale pack into memory.
    /// Partial packs are allowed: missing keys automatically fall back along the BCP-47 fallback chain.
    pub fn load_pack_json(&mut self, tag: &str, json_str: &str) -> Result<String, PackError> {
        let canonical =
            canonicalize_bcp47(tag).ok_or_else(|| PackError::InvalidLocaleTag(tag.to_string()))?;
        let parsed: BTreeMap<String, String> =
            serde_json::from_str(json_str).map_err(|source| PackError::InvalidJson {
                locale: canonical.clone(),
                source,
            })?;

        self.validate_pack(&canonical, &parsed)?;
        self.packs.insert(canonical.clone(), parsed);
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
        loaded.sort();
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
            if self.packs.contains_key(&candidate) {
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
            .find(|c| self.packs.contains_key(*c))
            .cloned()
            .unwrap_or_else(|| "en".to_string());

        let key_str = key.as_str();
        let template = chain
            .iter()
            .find_map(|tag| self.packs.get(tag).and_then(|m| m.get(key_str)))
            .or_else(|| self.packs.get("en").and_then(|m| m.get(key_str)))
            .map(String::as_str)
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

    fn validate_pack(
        &self,
        locale: &str,
        pack: &BTreeMap<String, String>,
    ) -> Result<(), PackError> {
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
            if let Some(expected_ph) = self.reference_placeholders.get(key) {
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

/// Extract named `{placeholder}` identifiers from a message template.
pub fn extract_placeholders(template: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let bytes = template.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{'
            && let Some(end_rel) = template[i + 1..].find('}')
        {
            let name = &template[i + 1..i + 1 + end_rel];
            if !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
                out.insert(name.to_string());
            }
            i += end_rel + 2;
            continue;
        }
        i += 1;
    }
    out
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
    let mut out = template.to_string();
    for (k, v) in params {
        let needle = format!("{{{k}}}");
        out = out.replace(&needle, v);
    }
    out
}
