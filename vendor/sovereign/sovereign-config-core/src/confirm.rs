//! R0–R3 risk classification, one-shot content-hash-bound local confirmation tokens, and
//! batch merged previews (`sovereign.dual-iceberg.v1` §4.5 & §6.3).
//!
//! Three non-negotiable protocol gates:
//! 1. **Hard reject AI/remote self-confirm**: any non-human caller supplying `confirm: true` or
//!    `force: true` on `R2`/`R3` returns [`ConfigError::RemoteConfirmForbidden`].
//! 2. **One-shot CSPRNG content-hash token**: only local UI may call
//!    [`ConfirmGate::issue_local_confirm_token`], binding `SHA-256(canonical_ops)`, risk tier,
//!    and short expiry (default 60s). Tokens are burned on first verification. `R3` is NEVER
//!    auto-allowed or exempt from confirmation.
//! 3. **Batch merged preview**: multi-op transactions produce a single [`PreviewBatch`] highlighting
//!    R2/R3 items so the user confirms once with clear human-readable diffs.

use crate::error::ConfigError;
use crate::schema::{ApplyMode, CapabilityKind, ConfigSchema, RiskLevel};
use crate::scope::AppId;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sovereign_brain_core::{constant_time_eq, epoch_now_ms, fill_csprng};
use std::collections::{BTreeMap, HashMap};
use std::sync::RwLock;

/// Default lifetime for a one-shot local confirmation token (60 seconds).
pub const DEFAULT_CONFIRM_TOKEN_TTL_SEC: u64 = 60;

/// Maximum retained active confirmation tokens in memory to prevent unbounded growth.
const MAX_ACTIVE_TOKENS: usize = 256;

/// Distinguishes human, AI, and system actors in every transaction and audit log entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActorKind {
    Human,
    Ai,
    System,
}

impl ActorKind {
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Human => "human",
            Self::Ai => "ai",
            Self::System => "system",
        }
    }
}

/// Full actor attribution (`actor_kind` + `actor_detail`, e.g. `human` + `ui`, `ai` + `mcp:jvs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Actor {
    pub kind: ActorKind,
    pub detail: String,
}

impl Actor {
    pub fn human(detail: impl Into<String>) -> Self {
        Self {
            kind: ActorKind::Human,
            detail: detail.into(),
        }
    }

    pub fn ai(detail: impl Into<String>) -> Self {
        Self {
            kind: ActorKind::Ai,
            detail: detail.into(),
        }
    }

    pub fn system(detail: impl Into<String>) -> Self {
        Self {
            kind: ActorKind::System,
            detail: detail.into(),
        }
    }

    pub fn display_label(&self) -> String {
        format!("{}:{}", self.kind.as_str(), self.detail)
    }
}

/// Single configuration mutation operation inside a transaction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ConfigOp {
    Set { key: String, value: Value },
    Reset { key: String },
}

impl ConfigOp {
    pub fn set(key: impl Into<String>, value: Value) -> Self {
        Self::Set {
            key: key.into(),
            value,
        }
    }

    pub fn reset(key: impl Into<String>) -> Self {
        Self::Reset { key: key.into() }
    }

    pub fn key(&self) -> &str {
        match self {
            Self::Set { key, .. } | Self::Reset { key } => key,
        }
    }
}

/// Canonical JSON serialization with recursively sorted object keys for deterministic SHA-256 hashing.
pub fn canonical_json_value(value: &Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.iter().map(canonical_json_value).collect()),
        Value::Object(map) => {
            let mut sorted: BTreeMap<String, Value> = BTreeMap::new();
            for (k, v) in map {
                sorted.insert(k.clone(), canonical_json_value(v));
            }
            let mut out = serde_json::Map::with_capacity(sorted.len());
            for (k, v) in sorted {
                out.insert(k, v);
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// Computes `SHA-256` hex hash bound to `(app, canonical_ops)` for local confirmation tokens.
pub fn canonical_ops_hash(app: AppId, ops: &[ConfigOp]) -> String {
    let payload = canonical_json_value(&json!({
        "app": app.as_str(),
        "ops": ops,
    }));
    let bytes = serde_json::to_vec(&payload).unwrap_or_default();
    hex::encode(Sha256::digest(bytes))
}

/// Computes `SHA-256` hex hash bound to `(app, domain, canonical_payload)` for actions, keybindings,
/// audit log clearing, or explicit cross-app sync.
pub fn canonical_action_hash(app: AppId, domain: &str, payload: &Value) -> String {
    let envelope = canonical_json_value(&json!({
        "app": app.as_str(),
        "domain": domain,
        "payload": payload,
    }));
    let bytes = serde_json::to_vec(&envelope).unwrap_or_default();
    hex::encode(Sha256::digest(bytes))
}

/// One-shot short-lived local confirmation token issued exclusively by the local UI layer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalConfirmToken {
    pub token: String,
    pub ops_hash: String,
    pub risk: RiskLevel,
    pub issued_at_ms: u64,
    pub expires_at_ms: u64,
}

/// Audit-friendly approval receipt returned by [`ConfirmGate::authorize`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalRecord {
    pub mode: String,
    pub risk: RiskLevel,
}

/// Thread-safe registry enforcing R0–R3 confirmation rules and one-shot token verification.
#[derive(Debug, Default)]
pub struct ConfirmGate {
    tokens: RwLock<HashMap<String, LocalConfirmToken>>,
}

impl ConfirmGate {
    pub fn new() -> Self {
        Self::default()
    }

    /// Issues a one-shot CSPRNG confirmation token bound to `ops_hash` and `risk`.
    ///
    /// Intended strictly for the local native UI layer after human approval (Touch ID / button /
    /// confirmation phrase). Never exposed to remote MCP callers.
    pub fn issue_local_confirm_token(
        &self,
        ops_hash: impl Into<String>,
        risk: RiskLevel,
        ttl_sec: u64,
    ) -> Result<LocalConfirmToken, ConfigError> {
        let now = epoch_now_ms();
        self.issue_local_confirm_token_at(ops_hash, risk, ttl_sec, now)
    }

    /// Deterministic-timestamp variant of [`issue_local_confirm_token`] for tests.
    pub fn issue_local_confirm_token_at(
        &self,
        ops_hash: impl Into<String>,
        risk: RiskLevel,
        ttl_sec: u64,
        now_ms: u64,
    ) -> Result<LocalConfirmToken, ConfigError> {
        let mut raw = [0u8; 16];
        fill_csprng(&mut raw)?;
        let token_str = format!("lct-{}", hex::encode(raw));
        let effective_ttl = if ttl_sec == 0 {
            DEFAULT_CONFIRM_TOKEN_TTL_SEC
        } else {
            ttl_sec.min(300)
        };
        let tok = LocalConfirmToken {
            token: token_str.clone(),
            ops_hash: ops_hash.into(),
            risk,
            issued_at_ms: now_ms,
            expires_at_ms: now_ms.saturating_add(effective_ttl.saturating_mul(1000)),
        };

        let mut guard = self.tokens.write().expect("confirm gate lock poisoned");
        guard.retain(|_, v| v.expires_at_ms > now_ms);
        if guard.len() >= MAX_ACTIVE_TOKENS {
            // Evict oldest expiring entry to stay strictly bounded.
            if let Some(oldest_key) = guard
                .iter()
                .min_by_key(|(_, v)| v.expires_at_ms)
                .map(|(k, _)| k.clone())
            {
                guard.remove(&oldest_key);
            }
        }
        guard.insert(token_str, tok.clone());
        Ok(tok)
    }

    /// Enforces R0–R3 risk rules before any mutation commits.
    ///
    /// - AI / external callers passing `remote_confirm_flag == true` (`confirm: true` or
    ///   `force: true`) on `R2`/`R3` are ALWAYS hard-rejected with `RemoteConfirmForbidden`.
    /// - `R0` and `R1` proceed immediately without confirmation tokens.
    /// - `R2` requires a valid one-shot `LocalConfirmToken` matching `ops_hash` (for AI and
    ///   standard confirm flows).
    /// - `R3` ALWAYS requires a valid one-shot `LocalConfirmToken` with `risk == R3` matching
    ///   `ops_hash` — NEVER auto-allowed or exempt!
    pub fn authorize(
        &self,
        actor: &Actor,
        required_risk: RiskLevel,
        ops_hash: &str,
        remote_confirm_flag: bool,
        token: Option<&str>,
        now_ms: u64,
    ) -> Result<ApprovalRecord, ConfigError> {
        // Gate 1: Hard reject AI / non-human self-confirmation on R2/R3.
        if actor.kind != ActorKind::Human && remote_confirm_flag && required_risk >= RiskLevel::R2 {
            return Err(ConfigError::RemoteConfirmForbidden {
                risk: required_risk.to_string(),
                reason: "AI/remote callers cannot self-confirm R2/R3 with confirm:true or force:true; local UI one-shot token required".to_string(),
            });
        }

        // System-initiated automatic rollbacks / TTL reverts are trusted internal safety paths
        // (except R3 destructive operations, which system may never invoke without token).
        if actor.kind == ActorKind::System && required_risk < RiskLevel::R3 {
            return Ok(ApprovalRecord {
                mode: "system_safety_revert".to_string(),
                risk: required_risk,
            });
        }

        match required_risk {
            RiskLevel::R0 => Ok(ApprovalRecord {
                mode: "auto_r0".to_string(),
                risk: RiskLevel::R0,
            }),
            RiskLevel::R1 => Ok(ApprovalRecord {
                mode: "auto_r1_reversible".to_string(),
                risk: RiskLevel::R1,
            }),
            RiskLevel::R2 | RiskLevel::R3 => {
                let Some(tok_str) = token.filter(|s| !s.trim().is_empty()) else {
                    return Err(ConfigError::ConfirmationRequired {
                        risk: required_risk.to_string(),
                        ops_hash: ops_hash.to_string(),
                    });
                };

                // Look up and immediately burn token on verification attempt if present.
                let mut guard = self.tokens.write().expect("confirm gate lock poisoned");
                guard.retain(|_, v| v.expires_at_ms > now_ms);
                let Some(stored) = guard.remove(tok_str) else {
                    return Err(ConfigError::InvalidConfirmToken {
                        reason: "token unknown, already consumed, or expired".to_string(),
                    });
                };

                if stored.expires_at_ms <= now_ms {
                    return Err(ConfigError::InvalidConfirmToken {
                        reason: "token expired".to_string(),
                    });
                }
                if stored.risk < required_risk {
                    return Err(ConfigError::InvalidConfirmToken {
                        reason: format!(
                            "token risk {} is lower than required {}",
                            stored.risk, required_risk
                        ),
                    });
                }
                if !constant_time_eq(stored.ops_hash.as_bytes(), ops_hash.as_bytes()) {
                    return Err(ConfigError::InvalidConfirmToken {
                        reason: "content hash mismatch (parameters modified after confirmation)"
                            .to_string(),
                    });
                }

                Ok(ApprovalRecord {
                    mode: if required_risk == RiskLevel::R3 {
                        "local_r3_strong_token".to_string()
                    } else {
                        "local_r2_token".to_string()
                    },
                    risk: required_risk,
                })
            }
        }
    }
}

/// Single diff row inside a merged [`PreviewBatch`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreviewDiffItem {
    pub key: String,
    pub label_key: String,
    pub kind: CapabilityKind,
    pub risk_level: RiskLevel,
    pub highlighted: bool,
    pub apply_mode: ApplyMode,
    pub confirm_window_sec: u32,
    pub before: Value,
    pub after: Value,
    pub reversible: bool,
    pub summary: String,
}

/// Merged human-readable confirmation preview for a multi-op transaction (`§4.5` Gate 2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreviewBatch {
    pub app: AppId,
    pub ops_hash: String,
    pub highest_risk: RiskLevel,
    pub effective_apply_mode: ApplyMode,
    pub requires_confirmation: bool,
    pub deadman_confirm_window_sec: u32,
    pub reversible: bool,
    pub highlighted_count: usize,
    pub human_summary: String,
    pub items: Vec<PreviewDiffItem>,
}

/// Builds a merged [`PreviewBatch`] after dry-run validating every operation against `schema`.
pub fn build_preview_batch(
    schema: &ConfigSchema,
    current_effective: &BTreeMap<String, Value>,
    ops: &[ConfigOp],
) -> Result<PreviewBatch, ConfigError> {
    if ops.is_empty() {
        return Err(ConfigError::ValidationFailed {
            key: "ops".to_string(),
            reason: "transaction must contain at least one operation".to_string(),
        });
    }

    let mut items = Vec::with_capacity(ops.len());
    let mut highest_risk = RiskLevel::R0;
    let mut effective_mode = ApplyMode::Instant;
    let mut max_window = 0u32;
    let mut all_reversible = true;

    for op in ops {
        let spec = schema
            .get(op.key())
            .ok_or_else(|| ConfigError::UnknownKey {
                key: op.key().to_string(),
            })?;
        if spec.kind != CapabilityKind::Config {
            return Err(ConfigError::ValidationFailed {
                key: spec.key.clone(),
                reason: format!(
                    "capability kind is {:?}, not config; use action.invoke instead",
                    spec.kind
                ),
            });
        }
        let after = match op {
            ConfigOp::Set { value, .. } => {
                spec.validate_value(value)?;
                value.clone()
            }
            ConfigOp::Reset { .. } => spec.default.clone(),
        };
        let before = current_effective
            .get(&spec.key)
            .cloned()
            .unwrap_or_else(|| spec.default.clone());

        if spec.risk_level > highest_risk {
            highest_risk = spec.risk_level;
        }
        if spec.apply_mode > effective_mode {
            effective_mode = spec.apply_mode;
        }
        if spec.confirm_window_sec > max_window {
            max_window = spec.confirm_window_sec;
        }
        let reversible = spec.risk_level != RiskLevel::R3;
        if !reversible {
            all_reversible = false;
        }
        let highlighted = spec.risk_level >= RiskLevel::R2;
        let summary = if spec.sensitive {
            format!("将 {} 从 [REDACTED] 改为 [REDACTED]", spec.key)
        } else {
            format!("将 {} 从 {} 改为 {}", spec.key, before, after)
        };
        items.push(PreviewDiffItem {
            key: spec.key.clone(),
            label_key: spec.label_key.clone(),
            kind: spec.kind,
            risk_level: spec.risk_level,
            highlighted,
            apply_mode: spec.apply_mode,
            confirm_window_sec: spec.confirm_window_sec,
            before: if spec.sensitive {
                Value::String("[REDACTED]".to_string())
            } else {
                before
            },
            after: if spec.sensitive {
                Value::String("[REDACTED]".to_string())
            } else {
                after
            },
            reversible,
            summary,
        });
    }

    let highlighted_count = items.iter().filter(|i| i.highlighted).count();
    let requires_confirmation = highest_risk >= RiskLevel::R2;
    let rev_note = if all_reversible {
        "可撤销"
    } else {
        "不可逆"
    };
    let dm_note = if max_window > 0 {
        format!("，含 {max_window} 秒未确认自动回滚")
    } else {
        String::new()
    };
    let human_summary = format!(
        "共 {} 项变更（最高风险 {}，重点高危 {} 项，{}，生效方式 {}{}）",
        items.len(),
        highest_risk,
        highlighted_count,
        rev_note,
        effective_mode.as_str(),
        dm_note
    );

    Ok(PreviewBatch {
        app: schema.app(),
        ops_hash: canonical_ops_hash(schema.app(), ops),
        highest_risk,
        effective_apply_mode: effective_mode,
        requires_confirmation,
        deadman_confirm_window_sec: max_window,
        reversible: all_reversible,
        highlighted_count,
        human_summary,
        items,
    })
}
