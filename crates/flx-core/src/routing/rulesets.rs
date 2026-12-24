//! Remote rule-sets store (`rulesets.json`) and GeoSite source/auto-update settings.
//!
//! Persists with RSI #09 `0600` atomic write + validated `.bak` dual-generation recovery.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::config::{
    ConfigError, LoadRecoveryMeta, read_regular_file_nofollow, sanitize_control_text,
    write_atomic_restricted_file_checked,
};
use crate::safety::GuardrailError;

pub const DEFAULT_GEOSITE_URL: &str = "https://rules.flx.dev/geosite-geoip.dat";
pub const MAX_REMOTE_RULESETS: usize = 64;
pub const MAX_RULESET_NAME_LEN: usize = 128;
pub const MAX_RULESET_URL_LEN: usize = 2048;

/// Built-in GeoSite/GeoIP automatic update cadence.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RulesetAutoUpdate {
    #[default]
    Daily,
    Weekly,
    Manual,
}

impl RulesetAutoUpdate {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Daily => "daily",
            Self::Weekly => "weekly",
            Self::Manual => "manual",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, GuardrailError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "daily" => Ok(Self::Daily),
            "weekly" => Ok(Self::Weekly),
            "manual" => Ok(Self::Manual),
            _ => Err(GuardrailError::invalid_argument(
                "auto_update",
                "must be daily|weekly|manual",
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RulesetBehavior {
    Domain,
    IpCidr,
    #[default]
    Classical,
}
impl RulesetBehavior {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Domain => "domain",
            Self::IpCidr => "ipcidr",
            Self::Classical => "classical",
        }
    }
    pub fn parse(raw: &str) -> Result<Self, GuardrailError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "classical" => Ok(Self::Classical),
            "domain" => Ok(Self::Domain),
            "ipcidr" | "ip_cidr" | "ip-cidr" => Ok(Self::IpCidr),
            _ => Err(GuardrailError::invalid_argument(
                "behavior",
                "must be domain|ipcidr|classical",
            )),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RulesetFormat {
    #[default]
    Yaml,
    Text,
    Mrs,
}
impl RulesetFormat {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Yaml => "yaml",
            Self::Text => "text",
            Self::Mrs => "mrs",
        }
    }
    pub fn parse(raw: &str) -> Result<Self, GuardrailError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "yaml" | "yml" => Ok(Self::Yaml),
            "text" | "txt" | "list" => Ok(Self::Text),
            "mrs" => Ok(Self::Mrs),
            _ => Err(GuardrailError::invalid_argument(
                "format",
                "must be yaml|text|mrs",
            )),
        }
    }
}

/// Persisted remote rule-set entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteRuleSetEntry {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub behavior: RulesetBehavior,
    #[serde(default)]
    pub format: RulesetFormat,
    #[serde(default)]
    pub entry_count: usize,
    #[serde(default)]
    pub updated_at: u64,
    #[serde(default)]
    pub sync_error: Option<String>,
}

/// Persisted GeoSite settings and remote rule-set collection (`rulesets.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleSetsStore {
    pub geosite_version: String,
    pub geosite_url: String,
    pub auto_update: RulesetAutoUpdate,
    pub remote_sets: Vec<RemoteRuleSetEntry>,
}

impl Default for RuleSetsStore {
    fn default() -> Self {
        Self {
            geosite_version: "builtin".to_string(),
            geosite_url: DEFAULT_GEOSITE_URL.to_string(),
            auto_update: RulesetAutoUpdate::Daily,
            remote_sets: Vec::new(),
        }
    }
}

impl RuleSetsStore {
    /// Insert or update a remote rule-set entry with strict validation and bounded capacity.
    pub fn upsert(
        &mut self,
        id: Option<&str>,
        name: &str,
        url: &str,
        behavior: Option<RulesetBehavior>,
        format: Option<RulesetFormat>,
    ) -> Result<RemoteRuleSetEntry, GuardrailError> {
        let (clean_name, _) = sanitize_control_text(name);
        if clean_name.is_empty() || clean_name.len() > MAX_RULESET_NAME_LEN {
            return Err(GuardrailError::invalid_argument(
                "name",
                "ruleset name must be 1..=128 printable characters",
            ));
        }
        let clean_url = validate_http_url("url", url)?;
        let resolved_id = match id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(explicit) => {
                if !crate::is_valid_identifier_slug(explicit) {
                    return Err(GuardrailError::invalid_argument(
                        "id",
                        "ruleset id must be a valid identifier slug",
                    ));
                }
                explicit.to_string()
            }
            None => self.next_auto_id(),
        };

        if let Some(existing) = self.remote_sets.iter_mut().find(|r| r.id == resolved_id) {
            existing.name = clean_name;
            existing.url = clean_url;
            if let Some(b) = behavior {
                existing.behavior = b;
            }
            if let Some(f) = format {
                existing.format = f;
            }
            return Ok(existing.clone());
        }

        if self.remote_sets.len() >= MAX_REMOTE_RULESETS {
            return Err(GuardrailError::invalid_argument(
                "remote_sets",
                "maximum remote ruleset capacity (64) reached",
            ));
        }
        let inferred_format = format.unwrap_or_else(|| infer_format_from_url(&clean_url));
        let entry = RemoteRuleSetEntry {
            id: resolved_id,
            name: clean_name,
            url: clean_url,
            behavior: behavior.unwrap_or_default(),
            format: inferred_format,
            entry_count: 0,
            updated_at: 0,
            sync_error: None,
        };
        self.remote_sets.push(entry.clone());
        Ok(entry)
    }

    pub fn remove(&mut self, id: &str) -> Result<RemoteRuleSetEntry, GuardrailError> {
        let trimmed = id.trim();
        let Some(pos) = self.remote_sets.iter().position(|r| r.id == trimmed) else {
            return Err(GuardrailError::not_found(trimmed));
        };
        Ok(self.remote_sets.remove(pos))
    }

    pub fn set_geosite(
        &mut self,
        url: Option<&str>,
        auto_update: Option<RulesetAutoUpdate>,
    ) -> Result<(), GuardrailError> {
        if let Some(raw_url) = url {
            let trimmed = raw_url.trim();
            if trimmed.is_empty() {
                self.geosite_url = DEFAULT_GEOSITE_URL.to_string();
            } else {
                self.geosite_url = validate_http_url("url", trimmed)?;
            }
        }
        if let Some(cadence) = auto_update {
            self.auto_update = cadence;
        }
        Ok(())
    }

    pub fn record_refresh(
        &mut self,
        id: &str,
        entry_count: Option<usize>,
        updated_at: u64,
        sync_error: Option<String>,
    ) -> Option<RemoteRuleSetEntry> {
        let entry = self.remote_sets.iter_mut().find(|r| r.id == id)?;
        if let Some(cnt) = entry_count {
            entry.entry_count = cnt;
            entry.updated_at = updated_at;
        }
        entry.sync_error = sync_error;
        Some(entry.clone())
    }

    fn next_auto_id(&self) -> String {
        let mut seq = self.remote_sets.len().saturating_add(1);
        loop {
            let candidate = format!("rs_{seq}");
            if !self.remote_sets.iter().any(|r| r.id == candidate) {
                return candidate;
            }
            seq = seq.saturating_add(1);
        }
    }
}

/// Count valid rule entries in a fetched remote rule-set payload.
pub fn count_ruleset_entries(raw: &[u8], format: RulesetFormat) -> usize {
    if raw.is_empty() {
        return 0;
    }
    if matches!(format, RulesetFormat::Mrs) {
        return (raw.len() / 16).max(1);
    }
    let text = String::from_utf8_lossy(raw);
    let lines = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("//"));
    if matches!(format, RulesetFormat::Yaml) {
        let yaml_items = lines
            .clone()
            .filter(|l| l.strip_prefix('-').is_some_and(|r| !r.trim().is_empty()))
            .count();
        if yaml_items > 0 {
            return yaml_items;
        }
        return lines.filter(|l| *l != "payload:").count();
    }
    lines.count()
}

fn infer_format_from_url(url: &str) -> RulesetFormat {
    let lower = url
        .split(['?', '#'])
        .next()
        .unwrap_or(url)
        .to_ascii_lowercase();
    if lower.ends_with(".mrs") {
        RulesetFormat::Mrs
    } else if lower.ends_with(".txt") || lower.ends_with(".list") {
        RulesetFormat::Text
    } else {
        RulesetFormat::Yaml
    }
}

fn validate_http_url(field: &'static str, raw: &str) -> Result<String, GuardrailError> {
    let t = raw.trim();
    let bad_len = t.is_empty() || t.len() > MAX_RULESET_URL_LEN || t.chars().any(char::is_control);
    let Some((scheme, rest)) = (!bad_len).then(|| t.split_once("://")).flatten() else {
        return Err(GuardrailError::invalid_argument(
            field,
            "invalid http(s) URL",
        ));
    };
    if (!scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https"))
        || rest.trim().is_empty()
    {
        return Err(GuardrailError::invalid_argument(
            field,
            "only http(s) URLs allowed",
        ));
    }
    Ok(t.to_string())
}

#[derive(Debug, Serialize)]
struct PersistedRuleSets<'a> {
    version: u32,
    #[serde(flatten)]
    store: &'a RuleSetsStore,
}

fn parse_rulesets_bytes(raw: &[u8]) -> Result<RuleSetsStore, ConfigError> {
    let val: Value = crate::parse_json_utf8(raw)?;
    let obj = crate::JsonObj::from_value(&val, false)
        .map_err(|e| ConfigError::ParseError(e.to_string()))?;
    let mut store = RuleSetsStore::default();
    if let Ok(Some(v)) = obj.opt_str("geosite_version")
        && !v.trim().is_empty()
    {
        store.geosite_version = v.trim().to_string();
    }
    if let Ok(Some(u)) = obj.opt_str("geosite_url") {
        let _ = store.set_geosite(Some(&u), None);
    }
    if let Ok(Some(a)) = obj.opt_str("auto_update")
        && let Ok(parsed) = RulesetAutoUpdate::parse(&a)
    {
        store.auto_update = parsed;
    }
    if let Some(arr) = obj.get("remote_sets").and_then(Value::as_array) {
        store.remote_sets = arr
            .iter()
            .take(MAX_REMOTE_RULESETS)
            .filter_map(|i| serde_json::from_value::<RemoteRuleSetEntry>(i.clone()).ok())
            .filter(|e| {
                crate::is_valid_identifier_slug(&e.id) && validate_http_url("url", &e.url).is_ok()
            })
            .collect();
    }
    Ok(store)
}

fn is_valid_rulesets_bytes(raw: &[u8]) -> bool {
    parse_rulesets_bytes(raw).is_ok()
}

/// Atomically persist `rulesets.json` (`0600` + CSPRNG temp + `fsync` + `.bak`).
pub fn save_rulesets_atomic(path: &Path, store: &RuleSetsStore) -> Result<(), ConfigError> {
    let body = crate::to_pretty_json_string(&PersistedRuleSets { version: 1, store })?;
    write_atomic_restricted_file_checked(path, body.as_bytes(), is_valid_rulesets_bytes)
}

/// Load `rulesets.json` with RSI #09 `.bak` recovery.
pub fn load_rulesets_with_recovery(
    path: &Path,
) -> Result<(RuleSetsStore, LoadRecoveryMeta), ConfigError> {
    crate::config::persistence::load_file_with_bak_recovery(
        path,
        "primary rulesets file missing",
        RuleSetsStore::default,
        |p| {
            let raw = read_regular_file_nofollow(p)?;
            Ok((parse_rulesets_bytes(&raw)?, 0))
        },
    )
}
