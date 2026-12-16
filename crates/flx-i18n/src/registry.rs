use std::env;

use crate::registry_data::{GLOBAL_LOCALE_REGISTRY, LocaleMeta, TextDirection};

const RTL_PRIMARY_LANGS: &[&str] = &[
    "ae", "ar", "ckb", "dv", "fa", "he", "ks", "ps", "sd", "ug", "ur", "yi",
];

/// Return the full compact global locale registry (200 ISO 639-1 + regional BCP-47 entries).
pub fn global_locale_registry() -> &'static [LocaleMeta] {
    GLOBAL_LOCALE_REGISTRY
}

/// Look up exact or primary-language metadata from the global locale registry.
pub fn lookup_locale(tag: &str) -> Option<&'static LocaleMeta> {
    let canonical = canonicalize_bcp47(tag)?;
    if let Some(found) = GLOBAL_LOCALE_REGISTRY
        .iter()
        .find(|m| m.bcp47_code.eq_ignore_ascii_case(&canonical))
    {
        return Some(found);
    }
    let primary = canonical.split('-').next()?;
    GLOBAL_LOCALE_REGISTRY
        .iter()
        .find(|m| m.bcp47_code.eq_ignore_ascii_case(primary))
}

/// Canonicalize a BCP-47 language tag (or POSIX locale string like `zh_CN.UTF-8`).
///
/// Rejects empty strings, whitespace, and malformed subtags.
pub fn canonicalize_bcp47(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("system") {
        return None;
    }
    // Strip POSIX encoding/modifier suffixes (e.g. `.UTF-8`, `@euro`)
    let core = trimmed.split(['.', '@']).next().unwrap_or("").trim();
    if core.is_empty() || core.eq_ignore_ascii_case("C") || core.eq_ignore_ascii_case("POSIX") {
        return None;
    }

    let raw_parts: Vec<&str> = core.split(['-', '_']).collect();
    if raw_parts.is_empty() || raw_parts.len() > 4 {
        return None;
    }

    // Primary language: 2..=3 ASCII letters
    let primary = raw_parts[0];
    if !(2..=3).contains(&primary.len()) || !primary.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let primary_lower = primary.to_ascii_lowercase();

    let mut formatted = Vec::with_capacity(raw_parts.len());
    formatted.push(primary_lower.clone());

    for &part in &raw_parts[1..] {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return None;
        }
        if part.len() == 4 && part.bytes().all(|b| b.is_ascii_alphabetic()) {
            // Script subtag: Titlecase (e.g. Hans, Hant, Latn)
            let mut chars = part.chars();
            let first = chars.next()?.to_ascii_uppercase();
            let rest: String = chars.map(|c| c.to_ascii_lowercase()).collect();
            formatted.push(format!("{first}{rest}"));
        } else if (part.len() == 2 && part.bytes().all(|b| b.is_ascii_alphabetic()))
            || (part.len() == 3 && part.bytes().all(|b| b.is_ascii_digit()))
        {
            // Region subtag: UPPERCASE or 3-digit UN M.49 (e.g. US, TW, 419)
            formatted.push(part.to_ascii_uppercase());
        } else if (5..=8).contains(&part.len()) {
            formatted.push(part.to_ascii_lowercase());
        } else {
            return None;
        }
    }

    // Normalize common Chinese POSIX/legacy forms cleanly
    let joined = formatted.join("-");
    let normalized = match joined.as_str() {
        "zh-CN" | "zh-Hans-CN" => "zh-Hans".to_string(),
        "zh-SG" | "zh-Hans-SG" => "zh-SG".to_string(),
        "zh-Hant-TW" => "zh-TW".to_string(),
        "zh-Hant-HK" => "zh-HK".to_string(),
        "zh-Hant-MO" => "zh-MO".to_string(),
        _ => joined,
    };

    Some(normalized)
}

/// Compute explicit multi-level BCP-47 fallback chain (never naive hyphen truncation).
///
/// Key guarantees:
/// - `zh-TW`, `zh-HK`, `zh-MO` -> `[tag, "zh-Hant", "en"]` (NEVER falls back to `zh-Hans`)
/// - `zh-CN`, `zh-SG`, `zh` -> `[tag, "zh-Hans", "en"]`
/// - `pt-BR` -> `["pt-BR", "pt", "en"]`
/// - `es-MX` -> `["es-MX", "es", "en"]`
/// - `ar-SA` -> `["ar-SA", "ar", "en"]`
pub fn fallback_chain(tag: &str) -> Vec<String> {
    let Some(canon) = canonicalize_bcp47(tag) else {
        return vec!["en".to_string()];
    };

    let explicit: Option<&[&str]> = match canon.as_str() {
        "zh-TW" => Some(&["zh-TW", "zh-Hant", "en"]),
        "zh-HK" => Some(&["zh-HK", "zh-Hant", "en"]),
        "zh-MO" => Some(&["zh-MO", "zh-Hant", "en"]),
        "zh-Hant" => Some(&["zh-Hant", "en"]),
        "zh-SG" => Some(&["zh-SG", "zh-Hans", "en"]),
        "zh-Hans" => Some(&["zh-Hans", "en"]),
        "zh" => Some(&["zh-Hans", "en"]),
        "pt-BR" => Some(&["pt-BR", "pt", "en"]),
        "pt-PT" => Some(&["pt-PT", "pt", "en"]),
        "es-MX" => Some(&["es-MX", "es", "en"]),
        "es-419" => Some(&["es-419", "es", "en"]),
        "ar-SA" => Some(&["ar-SA", "ar", "en"]),
        "ar-EG" => Some(&["ar-EG", "ar", "en"]),
        "nb" | "nn" => Some(&[if canon == "nb" { "nb" } else { "nn" }, "no", "en"]),
        _ => None,
    };

    if let Some(chain) = explicit {
        return chain.iter().map(|s| (*s).to_string()).collect();
    }

    let mut out = vec![canon.clone()];
    let parts: Vec<&str> = canon.split('-').collect();
    if parts.len() == 3 {
        let lang_script = format!("{}-{}", parts[0], parts[1]);
        if !out.contains(&lang_script) {
            out.push(lang_script);
        }
    }
    if parts.len() >= 2 {
        let primary = parts[0].to_string();
        // Never truncate zh-Hant-* into bare "zh"
        if primary != "zh" && !out.contains(&primary) {
            out.push(primary);
        }
    }
    if !out.iter().any(|t| t == "en") {
        out.push("en".to_string());
    }
    out
}

/// Return writing direction (`Ltr` or `Rtl`) for any BCP-47 locale tag.
pub fn direction_for(tag: &str) -> TextDirection {
    let Some(canon) = canonicalize_bcp47(tag) else {
        return TextDirection::Ltr;
    };
    let primary = canon.split('-').next().unwrap_or("");
    if canon.contains("-Arab") || canon.contains("-Hebr") || RTL_PRIMARY_LANGS.contains(&primary) {
        TextDirection::Rtl
    } else {
        TextDirection::Ltr
    }
}

/// Detect system locale (Follow System):
/// 1. `FLX_LOCALE` env override (if set and not `"system"`)
/// 2. Unix `LC_ALL` / `LC_MESSAGES` / `LANG`
/// 3. macOS `AppleLanguages` (only when POSIX env vars do not specify a non-C locale)
/// 4. Deterministic fallback to `"en"`
pub fn detect_system_locale() -> String {
    if let Ok(val) = env::var("FLX_LOCALE")
        && let Some(canon) = canonicalize_bcp47(&val)
    {
        return canon;
    }

    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = env::var(var)
            && let Some(canon) = canonicalize_bcp47(&val)
        {
            return canon;
        }
    }

    #[cfg(target_os = "macos")]
    if let Some(mac_lang) = crate::macos_locale::read_macos_apple_languages() {
        return mac_lang;
    }

    "en".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direction_for_matches_all_global_registry_entries() {
        for meta in GLOBAL_LOCALE_REGISTRY {
            assert_eq!(
                direction_for(meta.bcp47_code),
                meta.dir,
                "{}",
                meta.bcp47_code
            );
        }
    }
}
