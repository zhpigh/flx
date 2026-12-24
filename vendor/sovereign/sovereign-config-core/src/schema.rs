//! Single Source of Truth Schema (`sovereign.dual-iceberg.v1` §3, §4.4 & §6.1).
//!
//! Every capability across Use / Configure / Control is defined once in [`ConfigSchema`].
//! [`ConfigSchema::validate`] enforces static completeness:
//! - 100% of specs must have non-empty `key`, `domain`, `default_rationale`, `label_key`,
//!   `desc_key`, and `keywords`.
//! - `default` must match `value_type` (and enum/range constraints).
//! - `restart_required` specs must carry non-empty `restart_reason` AND make up strictly `< 1%`
//!   of the schema (or 0 when schema is empty).

use crate::error::ConfigError;
use crate::scope::AppId;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::str::FromStr;

/// 3×2 matrix dimension (`use | config | control`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityKind {
    Use,
    Config,
    Control,
}

impl CapabilityKind {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Use => "use",
            Self::Config => "config",
            Self::Control => "control",
        }
    }
}

impl FromStr for CapabilityKind {
    type Err = ConfigError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "use" => Ok(Self::Use),
            "config" => Ok(Self::Config),
            "control" => Ok(Self::Control),
            other => Err(ConfigError::ValidationFailed {
                key: "kind".to_string(),
                reason: format!("unknown capability kind {other:?}; expected use|config|control"),
            }),
        }
    }
}

/// Three-tier iceberg placement (`L1 | L2 | L3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum IcebergTier {
    L1,
    L2,
    L3,
}

impl IcebergTier {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::L1 => "L1",
            Self::L2 => "L2",
            Self::L3 => "L3",
        }
    }
}

/// Supported schema value types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueType {
    Bool,
    Int,
    Float,
    String,
    Enum,
    StringList,
    Json,
}

/// Four-tier hot-apply classification (`sovereign.dual-iceberg.v1` §4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApplyMode {
    Instant,
    Rebind,
    WorkerDrain,
    RestartRequired,
}

impl ApplyMode {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Instant => "instant",
            Self::Rebind => "rebind",
            Self::WorkerDrain => "worker_drain",
            Self::RestartRequired => "restart_required",
        }
    }
}

/// Four-level risk classification (`R0 < R1 < R2 < R3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RiskLevel {
    R0,
    R1,
    R2,
    R3,
}

impl RiskLevel {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::R0 => "R0",
            Self::R1 => "R1",
            Self::R2 => "R2",
            Self::R3 => "R3",
        }
    }
}

impl fmt::Display for RiskLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for RiskLevel {
    type Err = ConfigError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_uppercase().as_str() {
            "R0" => Ok(Self::R0),
            "R1" => Ok(Self::R1),
            "R2" => Ok(Self::R2),
            "R3" => Ok(Self::R3),
            other => Err(ConfigError::ValidationFailed {
                key: "risk_level".to_string(),
                reason: format!("unknown risk level {other:?}; expected R0|R1|R2|R3"),
            }),
        }
    }
}

/// Single capability or configuration item specification in the authoritative Schema.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CapabilitySpec {
    pub key: String,
    pub domain: String,
    pub kind: CapabilityKind,
    pub tier: IcebergTier,
    pub value_type: ValueType,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub enum_values: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    pub default: Value,
    pub default_rationale: String,
    pub apply_mode: ApplyMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restart_reason: Option<String>,
    pub risk_level: RiskLevel,
    #[serde(default)]
    pub confirm_window_sec: u32,
    pub label_key: String,
    pub desc_key: String,
    pub keywords: Vec<String>,
    /// Marks secret-bearing keys whose values are always replaced with `[REDACTED]` in audit/snapshots.
    #[serde(default)]
    pub sensitive: bool,
}

impl CapabilitySpec {
    /// Validates a candidate JSON value against this spec's `value_type`, `enum_values`, and numeric bounds.
    pub fn validate_value(&self, val: &Value) -> Result<(), ConfigError> {
        match self.value_type {
            ValueType::Bool => {
                if !val.is_boolean() {
                    return Err(ConfigError::ValidationFailed {
                        key: self.key.clone(),
                        reason: format!("expected boolean, got {val}"),
                    });
                }
            }
            ValueType::Int => {
                let Some(n) = val.as_i64() else {
                    return Err(ConfigError::ValidationFailed {
                        key: self.key.clone(),
                        reason: format!("expected integer, got {val}"),
                    });
                };
                if let Some(min) = self.min {
                    if (n as f64) < min {
                        return Err(ConfigError::ValidationFailed {
                            key: self.key.clone(),
                            reason: format!("value {n} below minimum {min}"),
                        });
                    }
                }
                if let Some(max) = self.max {
                    if (n as f64) > max {
                        return Err(ConfigError::ValidationFailed {
                            key: self.key.clone(),
                            reason: format!("value {n} exceeds maximum {max}"),
                        });
                    }
                }
            }
            ValueType::Float => {
                let Some(n) = val.as_f64() else {
                    return Err(ConfigError::ValidationFailed {
                        key: self.key.clone(),
                        reason: format!("expected number, got {val}"),
                    });
                };
                if !n.is_finite() {
                    return Err(ConfigError::ValidationFailed {
                        key: self.key.clone(),
                        reason: "number must be finite".to_string(),
                    });
                }
                if let Some(min) = self.min {
                    if n < min {
                        return Err(ConfigError::ValidationFailed {
                            key: self.key.clone(),
                            reason: format!("value {n} below minimum {min}"),
                        });
                    }
                }
                if let Some(max) = self.max {
                    if n > max {
                        return Err(ConfigError::ValidationFailed {
                            key: self.key.clone(),
                            reason: format!("value {n} exceeds maximum {max}"),
                        });
                    }
                }
            }
            ValueType::String => {
                if !val.is_string() {
                    return Err(ConfigError::ValidationFailed {
                        key: self.key.clone(),
                        reason: format!("expected string, got {val}"),
                    });
                }
            }
            ValueType::Enum => {
                let Some(s) = val.as_str() else {
                    return Err(ConfigError::ValidationFailed {
                        key: self.key.clone(),
                        reason: format!("expected enum string, got {val}"),
                    });
                };
                if !self.enum_values.iter().any(|allowed| allowed == s) {
                    return Err(ConfigError::ValidationFailed {
                        key: self.key.clone(),
                        reason: format!(
                            "invalid enum value {s:?}; allowed: [{}]",
                            self.enum_values.join(", ")
                        ),
                    });
                }
            }
            ValueType::StringList => {
                let Some(arr) = val.as_array() else {
                    return Err(ConfigError::ValidationFailed {
                        key: self.key.clone(),
                        reason: format!("expected string array, got {val}"),
                    });
                };
                if !arr.iter().all(Value::is_string) {
                    return Err(ConfigError::ValidationFailed {
                        key: self.key.clone(),
                        reason: "all elements in string_list must be strings".to_string(),
                    });
                }
            }
            ValueType::Json => {}
        }
        Ok(())
    }
}

/// Result returned by [`ConfigSchema::validate`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SchemaValidationReport {
    pub app: AppId,
    pub total_specs: usize,
    pub config_specs: usize,
    pub restart_required_count: usize,
    pub restart_required_ratio: f64,
    pub valid: bool,
}

/// Search hit returned by [`ConfigSchema::search`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchHit {
    pub key: String,
    pub domain: String,
    pub kind: CapabilityKind,
    pub tier: IcebergTier,
    pub apply_mode: ApplyMode,
    pub risk_level: RiskLevel,
    pub label_key: String,
    pub desc_key: String,
    pub score: u32,
}

/// Complete authoritative capability & configuration Schema for a single sovereign app.
#[derive(Debug, Clone)]
pub struct ConfigSchema {
    app: AppId,
    specs: Vec<CapabilitySpec>,
    index: BTreeMap<String, usize>,
}

impl ConfigSchema {
    pub fn new(app: AppId, specs: Vec<CapabilitySpec>) -> Self {
        let mut index = BTreeMap::new();
        for (i, s) in specs.iter().enumerate() {
            index.insert(s.key.clone(), i);
        }
        Self { app, specs, index }
    }

    pub const fn app(&self) -> AppId {
        self.app
    }

    pub fn specs(&self) -> &[CapabilitySpec] {
        &self.specs
    }

    pub fn get(&self, key: &str) -> Option<&CapabilitySpec> {
        self.index.get(key).and_then(|&idx| self.specs.get(idx))
    }

    /// Static completeness gate (`sovereign.dual-iceberg.v1` §6.1):
    /// - Unique non-empty keys.
    /// - 100% of items have non-empty `domain`, `default_rationale`, `label_key`, `desc_key`, and `keywords`.
    /// - `default` validates cleanly against `value_type` (and `enum_values` / bounds).
    /// - `restart_required` items carry non-empty `restart_reason` AND their ratio is strictly `< 1%`
    ///   (0 for empty schemas).
    pub fn validate(&self) -> Result<SchemaValidationReport, ConfigError> {
        let mut seen = HashSet::with_capacity(self.specs.len());
        let mut restart_required_count = 0usize;
        let mut config_specs = 0usize;

        for spec in &self.specs {
            if spec.key.trim().is_empty() {
                return Err(ConfigError::SchemaValidation {
                    reason: "capability spec has empty key".to_string(),
                });
            }
            if !seen.insert(spec.key.as_str()) {
                return Err(ConfigError::SchemaValidation {
                    reason: format!("duplicate capability key {:?}", spec.key),
                });
            }
            if spec.domain.trim().is_empty() {
                return Err(ConfigError::SchemaValidation {
                    reason: format!("{}: domain cannot be empty", spec.key),
                });
            }
            if spec.default_rationale.trim().is_empty() {
                return Err(ConfigError::SchemaValidation {
                    reason: format!("{}: default_rationale is mandatory", spec.key),
                });
            }
            if spec.label_key.trim().is_empty() || spec.desc_key.trim().is_empty() {
                return Err(ConfigError::SchemaValidation {
                    reason: format!("{}: label_key and desc_key are mandatory", spec.key),
                });
            }
            if spec.keywords.is_empty() || spec.keywords.iter().any(|k| k.trim().is_empty()) {
                return Err(ConfigError::SchemaValidation {
                    reason: format!("{}: non-empty keywords are mandatory", spec.key),
                });
            }
            if spec.value_type == ValueType::Enum && spec.enum_values.is_empty() {
                return Err(ConfigError::SchemaValidation {
                    reason: format!("{}: enum value_type requires enum_values", spec.key),
                });
            }
            if spec.kind == CapabilityKind::Config {
                config_specs += 1;
                spec.validate_value(&spec.default)
                    .map_err(|e| ConfigError::SchemaValidation {
                        reason: format!("invalid default for {}: {e}", spec.key),
                    })?;
            }
            if spec.apply_mode == ApplyMode::RestartRequired {
                restart_required_count += 1;
                let has_reason = spec
                    .restart_reason
                    .as_deref()
                    .is_some_and(|r| !r.trim().is_empty());
                if !has_reason {
                    return Err(ConfigError::SchemaValidation {
                        reason: format!(
                            "{}: apply_mode=restart_required requires non-empty restart_reason",
                            spec.key
                        ),
                    });
                }
            }
        }

        let total = self.specs.len();
        let ratio = if total == 0 {
            0.0
        } else {
            (restart_required_count as f64) / (total as f64)
        };
        if total > 0 && ratio >= 0.01 {
            return Err(ConfigError::SchemaValidation {
                reason: format!(
                    "restart_required ratio {:.2}% ({restart_required_count}/{total}) violates strict < 1% gate",
                    ratio * 100.0
                ),
            });
        }

        Ok(SchemaValidationReport {
            app: self.app,
            total_specs: total,
            config_specs,
            restart_required_count,
            restart_required_ratio: ratio,
            valid: true,
        })
    }

    /// Validates a value for an existing key in this schema.
    pub fn validate_value(&self, key: &str, value: &Value) -> Result<&CapabilitySpec, ConfigError> {
        let spec = self.get(key).ok_or_else(|| ConfigError::UnknownKey {
            key: key.to_string(),
        })?;
        spec.validate_value(value)?;
        Ok(spec)
    }

    /// Fuzzy search returning the top `max_results` (clamped to `1..=8`, default 8) matching
    /// capabilities across Chinese, English, pinyin initials, key segments, and domain.
    pub fn search(
        &self,
        query: &str,
        kind: Option<CapabilityKind>,
        max_results: usize,
    ) -> Vec<SearchHit> {
        let limit = max_results.clamp(1, 8);
        let q_trimmed = query.trim().to_ascii_lowercase();
        let tokens: Vec<&str> = q_trimmed
            .split_whitespace()
            .filter(|t| !t.is_empty())
            .collect();

        let mut scored: Vec<(u32, usize, &CapabilitySpec)> = Vec::new();
        for (idx, spec) in self.specs.iter().enumerate() {
            if let Some(k) = kind {
                if spec.kind != k {
                    continue;
                }
            }
            let score = if tokens.is_empty() {
                // Empty query returns L1 items prioritized, then others.
                match spec.tier {
                    IcebergTier::L1 => 50,
                    IcebergTier::L2 => 30,
                    IcebergTier::L3 => 10,
                }
            } else {
                score_spec(spec, &q_trimmed, &tokens)
            };
            if score > 0 {
                scored.push((score, idx, spec));
            }
        }

        scored.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        scored
            .into_iter()
            .take(limit)
            .map(|(score, _, s)| SearchHit {
                key: s.key.clone(),
                domain: s.domain.clone(),
                kind: s.kind,
                tier: s.tier,
                apply_mode: s.apply_mode,
                risk_level: s.risk_level,
                label_key: s.label_key.clone(),
                desc_key: s.desc_key.clone(),
                score,
            })
            .collect()
    }
}

fn score_spec(spec: &CapabilitySpec, full_query: &str, tokens: &[&str]) -> u32 {
    let key_l = spec.key.to_ascii_lowercase();
    let domain_l = spec.domain.to_ascii_lowercase();
    let label_l = spec.label_key.to_ascii_lowercase();
    let desc_l = spec.desc_key.to_ascii_lowercase();
    let keywords_l: Vec<String> = spec
        .keywords
        .iter()
        .map(|k| k.to_ascii_lowercase())
        .collect();

    let mut score = 0u32;
    if key_l == full_query {
        score += 200;
    } else if key_l.contains(full_query) {
        score += 100;
    }

    for kw in &keywords_l {
        if kw == full_query {
            score += 160;
        } else if kw.starts_with(full_query) {
            score += 90;
        } else if kw.contains(full_query) {
            score += 60;
        }
    }

    let mut matched_tokens = 0u32;
    for tok in tokens {
        let mut tok_best = 0u32;
        if key_l.contains(tok) {
            tok_best = tok_best.max(45);
        }
        if domain_l == *tok {
            tok_best = tok_best.max(40);
        } else if domain_l.contains(tok) {
            tok_best = tok_best.max(25);
        }
        if label_l.contains(tok) || desc_l.contains(tok) {
            tok_best = tok_best.max(20);
        }
        for kw in &keywords_l {
            if kw == tok {
                tok_best = tok_best.max(80);
            } else if kw.starts_with(tok) {
                tok_best = tok_best.max(55);
            } else if kw.contains(tok) {
                tok_best = tok_best.max(35);
            } else if is_subsequence(tok, kw) && tok.len() >= 2 {
                // Supports pinyin-initial or abbreviated fuzzy matches (e.g. "zt" -> "zhuti").
                tok_best = tok_best.max(18);
            }
        }
        if tok_best > 0 {
            matched_tokens += 1;
            score += tok_best;
        }
    }

    if matched_tokens == tokens.len() as u32 && tokens.len() > 1 {
        score += 30;
    }

    if score > 0 && spec.tier == IcebergTier::L1 {
        score += 5;
    }
    score
}

fn is_subsequence(needle: &str, haystack: &str) -> bool {
    let mut n_chars = needle.chars();
    let Some(mut cur) = n_chars.next() else {
        return true;
    };
    for hc in haystack.chars() {
        if hc == cur {
            if let Some(next) = n_chars.next() {
                cur = next;
            } else {
                return true;
            }
        }
    }
    false
}
