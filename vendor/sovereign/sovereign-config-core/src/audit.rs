//! Unified append-only per-app audit & undo log (`apps/<app>/audit.jsonl`).
//!
//! Security & privacy invariants (`sovereign.dual-iceberg.v1` §4.8 & §4.9):
//! - Physically isolated per app (`apps/<app>/audit.jsonl`, `0600`, `O_NOFOLLOW` + `fstat`).
//! - Bounded rotation: strictly `<= 2000` entries AND `<= 10 MB`.
//! - Automatic secret redaction via [`sovereign_proto::Redactor`] plus sensitive key-name scrubbing
//!   (`password`, `token`, `secret`, `api_key`, `private_key`, `credential`, `authorization`).
//! - Append-only: protocol layer HARD-FORBIDS AI/system from deleting, clearing, or modifying logs
//!   ([`ConfigError::AuditTamperForbidden`]). Only `ActorKind::Human` with a valid local `R3`
//!   confirmation token may clear the log.
//! - Read queries (`AuditLog::query`) are strictly confined to the current [`AppScope`].

use crate::confirm::{canonical_action_hash, Actor, ActorKind, ConfirmGate};
use crate::error::ConfigError;
use crate::schema::RiskLevel;
use crate::scope::{AppId, AppScope};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sovereign_brain_core::{epoch_now_ms, quarantine_corrupt_file_0600};
use sovereign_proto::{Redactor, REDACTED_MARKER};
use std::collections::BTreeMap;
use std::sync::Mutex;

/// Process-wide write lock serializing read-modify-write updates to `audit.jsonl`
/// so concurrent threads sharing the same [`AppScope`] never suffer lost updates.
static AUDIT_WRITE_LOCK: Mutex<()> = Mutex::new(());

/// Maximum retained entries in `apps/<app>/audit.jsonl` before FIFO rotation.
pub const MAX_AUDIT_ENTRIES: usize = 2000;

/// Maximum file size in bytes for `apps/<app>/audit.jsonl` (10 MiB).
pub const MAX_AUDIT_BYTES: u64 = 10 * 1024 * 1024;

/// Sensitive key substrings whose values are always scrubbed to `[REDACTED]`.
const SENSITIVE_KEY_FRAGMENTS: &[&str] = &[
    "password",
    "passwd",
    "secret",
    "token",
    "api_key",
    "apikey",
    "private_key",
    "privkey",
    "credential",
    "authorization",
    "cookie",
];

/// Status of an audited transaction or action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditStatus {
    Ok,
    Denied,
    Failed,
    RolledBack,
}

/// Single JSONL record in `~/.config/sovereign/apps/<app>/audit.jsonl`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditEntry {
    pub ts: u64,
    pub id: String,
    pub app: AppId,
    pub actor_kind: ActorKind,
    pub actor_detail: String,
    pub kind: String,
    pub action: String,
    pub summary: String,
    pub risk: RiskLevel,
    pub approval: String,
    pub before: Value,
    pub after: Value,
    pub status: AuditStatus,
    pub latency_ms: f64,
    pub reversible: bool,
    pub trace_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_to: Option<String>,
}

/// Filter parameters for read-only [`AuditLog::query`] (strictly scoped to current app).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AuditFilter {
    #[serde(default)]
    pub actor_kind: Option<ActorKind>,
    #[serde(default)]
    pub risk_min: Option<RiskLevel>,
    #[serde(default)]
    pub status: Option<AuditStatus>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub keyword: Option<String>,
    #[serde(default)]
    pub limit: Option<usize>,
}

/// Returns `true` if a config/JSON key name indicates secret material.
pub fn is_sensitive_key_name(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    SENSITIVE_KEY_FRAGMENTS
        .iter()
        .any(|frag| lower.contains(frag))
}

/// Recursively redacts any secret pattern or sensitive key value into `[REDACTED]`.
pub fn redact_sensitive_value(value: &Value) -> Value {
    let redactor = Redactor::new();
    redact_value_recursive(&redactor, value)
}

/// Scrubs secret literals from free-form text (such as `OverrideMeta.reason` or `AuditEntry.summary`):
/// applies `sovereign_proto::Redactor::redact_str` plus extended `api_key=`/`token=` key-value pairs
/// and additional prefixed tokens (`github_pat_`, `xoxb-`, `xoxp-`, `AKIA`, `mgo_bot_`, `sk_live_`, `sk_test_`).
pub fn redact_text_secrets(input: &str) -> String {
    let redactor = Redactor::new();
    redact_text_with_redactor(&redactor, input)
}

fn redact_text_with_redactor(redactor: &Redactor, input: &str) -> String {
    let s = redactor.redact_str(input);
    let s = redact_extended_kv_pairs(&s);
    redact_extended_prefixed_tokens(&s)
}

fn is_ascii_word_before(bytes: &[u8], i: usize) -> bool {
    i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_')
}

fn redact_extended_kv_pairs(input: &str) -> String {
    const KEYS: &[&str] = &[
        "api_key",
        "apikey",
        "access_token",
        "refresh_token",
        "bearer_token",
        "client_secret",
        "private_key",
        "session_key",
        "token",
    ];
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        let mut matched = false;
        if is_ascii_word_before(bytes, i) {
            for &key in KEYS {
                let klen = key.len();
                if i + klen < bytes.len()
                    && bytes[i..i + klen].eq_ignore_ascii_case(key.as_bytes())
                    && (bytes[i + klen] == b'=' || bytes[i + klen] == b':')
                {
                    let sep = bytes[i + klen] as char;
                    out.push_str(&input[i..i + klen]);
                    out.push(sep);
                    let mut j = i + klen + 1;
                    while j < bytes.len() && (bytes[j] == b' ' || bytes[j] == b'\t') {
                        out.push(bytes[j] as char);
                        j += 1;
                    }
                    if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                        let q = bytes[j];
                        out.push(q as char);
                        j += 1;
                        let inner_start = j;
                        while j < bytes.len() && bytes[j] != q {
                            j += 1;
                        }
                        if j > inner_start {
                            out.push_str(REDACTED_MARKER);
                        }
                        if j < bytes.len() && bytes[j] == q {
                            out.push(q as char);
                            j += 1;
                        }
                    } else {
                        let val_start = j;
                        while j < bytes.len()
                            && !bytes[j].is_ascii_whitespace()
                            && !matches!(bytes[j], b';' | b',' | b'&' | b'"' | b'\'' | b')' | b'}')
                        {
                            j += 1;
                        }
                        if j > val_start {
                            out.push_str(REDACTED_MARKER);
                        }
                    }
                    i = j;
                    matched = true;
                    break;
                }
            }
        }
        if !matched {
            let ch = input[i..].chars().next().expect("valid utf8 boundary");
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn redact_extended_prefixed_tokens(input: &str) -> String {
    const PREFIXES: &[(&str, usize)] = &[
        ("github_pat_", 10),
        ("mgo_bot_", 8),
        ("sk_live_", 8),
        ("sk_test_", 8),
        ("xoxb-", 8),
        ("xoxp-", 8),
        ("AKIA", 12),
        ("glpat-", 8),
    ];
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        let mut matched = false;
        if is_ascii_word_before(bytes, i) {
            for &(prefix, min_len) in PREFIXES {
                if input[i..].starts_with(prefix) {
                    let mut j = i + prefix.len();
                    while j < bytes.len()
                        && (bytes[j].is_ascii_alphanumeric() || matches!(bytes[j], b'_' | b'-'))
                    {
                        j += 1;
                    }
                    if j - (i + prefix.len()) >= min_len {
                        out.push_str(REDACTED_MARKER);
                        i = j;
                        matched = true;
                        break;
                    }
                }
            }
        }
        if !matched {
            let ch = input[i..].chars().next().expect("valid utf8 boundary");
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

fn redact_value_recursive(redactor: &Redactor, value: &Value) -> Value {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => value.clone(),
        Value::String(s) => Value::String(redact_text_with_redactor(redactor, s)),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|v| redact_value_recursive(redactor, v))
                .collect(),
        ),
        Value::Object(map) => {
            let mut out = Map::with_capacity(map.len());
            for (k, v) in map {
                if is_sensitive_key_name(k) {
                    match v {
                        Value::Null => {
                            out.insert(k.clone(), Value::Null);
                        }
                        Value::String(s) if s.is_empty() => {
                            out.insert(k.clone(), Value::String(String::new()));
                        }
                        _ => {
                            out.insert(k.clone(), Value::String(REDACTED_MARKER.to_string()));
                        }
                    }
                } else {
                    out.insert(k.clone(), redact_value_recursive(redactor, v));
                }
            }
            Value::Object(out)
        }
    }
}

/// Redacts a flat config key-value map (honoring both key-name patterns and explicit `sensitive_keys`).
pub fn redact_config_map(
    map: &BTreeMap<String, Value>,
    sensitive_keys: &std::collections::HashSet<String>,
) -> BTreeMap<String, Value> {
    let redactor = Redactor::new();
    let mut out = BTreeMap::new();
    for (k, v) in map {
        if sensitive_keys.contains(k) || is_sensitive_key_name(k) {
            match v {
                Value::Null => {
                    out.insert(k.clone(), Value::Null);
                }
                Value::String(s) if s.is_empty() => {
                    out.insert(k.clone(), Value::String(String::new()));
                }
                _ => {
                    out.insert(k.clone(), Value::String(REDACTED_MARKER.to_string()));
                }
            }
        } else {
            out.insert(k.clone(), redact_value_recursive(&redactor, v));
        }
    }
    out
}

/// Canonical ops hash used to bind a local `R3` confirmation token for [`AuditLog::clear_log`].
pub fn clear_log_ops_hash(app: AppId) -> String {
    canonical_action_hash(app, "audit.clear_log", &json!({ "app": app.as_str() }))
}

/// Per-app append-only audit log manager.
#[derive(Debug, Clone)]
pub struct AuditLog {
    scope: AppScope,
}

impl AuditLog {
    pub fn new(scope: AppScope) -> Self {
        Self { scope }
    }

    pub fn scope(&self) -> &AppScope {
        &self.scope
    }

    /// Reads all valid entries from `apps/<app>/audit.jsonl` (strictly scoped to current app).
    ///
    /// Line-by-line fault tolerance: skips corrupted/truncated/garbage lines while preserving all
    /// valid historical records. If the entire file consists solely of unparseable garbage, safely
    /// quarantines it to `audit.jsonl.corrupt.<epoch_ms>` (`0600`) and recovers with an empty log.
    pub fn read_all(&self) -> Result<Vec<AuditEntry>, ConfigError> {
        Ok(self.read_all_with_stats()?.0)
    }

    /// Reads all valid entries alongside the count of corrupted/skipped lines.
    pub fn read_all_with_stats(&self) -> Result<(Vec<AuditEntry>, usize), ConfigError> {
        let path = self.scope.audit_path();
        let Some(raw) = self.scope.read_scoped_0600(&path, MAX_AUDIT_BYTES)? else {
            return Ok((Vec::new(), 0));
        };
        let text = String::from_utf8_lossy(&raw);
        let mut entries = Vec::new();
        let mut skipped_corrupt = 0usize;
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            match serde_json::from_str::<serde_json::Value>(trimmed)
                .and_then(serde_json::from_value::<AuditEntry>)
            {
                Ok(entry) => entries.push(entry),
                Err(_) => {
                    skipped_corrupt = skipped_corrupt.saturating_add(1);
                }
            }
        }
        if skipped_corrupt > 0 && entries.is_empty() {
            let _ = quarantine_corrupt_file_0600(&path);
        }
        Ok((entries, skipped_corrupt))
    }

    /// Appends a single redacted entry with automatic bounded rotation (`<= 2000` entries, `<= 10 MB`).
    pub fn append(&self, mut entry: AuditEntry) -> Result<AuditEntry, ConfigError> {
        let redactor = Redactor::new();
        entry.app = self.scope.app_id();
        entry.actor_detail = redact_text_with_redactor(&redactor, &entry.actor_detail);
        entry.summary = redact_text_with_redactor(&redactor, &entry.summary);
        entry.before = redact_value_recursive(&redactor, &entry.before);
        entry.after = redact_value_recursive(&redactor, &entry.after);

        let _guard = AUDIT_WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut entries = self.read_all()?;
        entries.push(entry.clone());
        if entries.len() > MAX_AUDIT_ENTRIES {
            let drain_count = entries.len() - MAX_AUDIT_ENTRIES;
            entries.drain(0..drain_count);
        }

        let mut encoded_lines: Vec<String> = Vec::with_capacity(entries.len());
        let mut total_bytes: usize = 0;
        for e in &entries {
            let val = serde_json::to_value(e)?;
            let line = serde_json::to_string(&val)?;
            total_bytes = total_bytes.saturating_add(line.len() + 1);
            encoded_lines.push(line);
        }

        // Enforce hard <= 10 MiB ceiling by dropping oldest entries first.
        let mut start_idx = 0usize;
        while total_bytes as u64 > MAX_AUDIT_BYTES && start_idx + 1 < encoded_lines.len() {
            total_bytes = total_bytes.saturating_sub(encoded_lines[start_idx].len() + 1);
            start_idx += 1;
        }

        let mut buf = Vec::with_capacity(total_bytes);
        for line in &encoded_lines[start_idx..] {
            buf.extend_from_slice(line.as_bytes());
            buf.push(b'\n');
        }
        self.scope
            .write_scoped_0600(&self.scope.audit_path(), &buf)?;
        Ok(entry)
    }

    /// Queries the current app's audit log (newest first, strictly isolated from sibling apps).
    pub fn query(&self, filter: &AuditFilter) -> Result<Vec<AuditEntry>, ConfigError> {
        let all = self.read_all()?;
        let kw_lower = filter
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase);
        let limit = filter.limit.unwrap_or(50).min(MAX_AUDIT_ENTRIES);

        let mut out = Vec::new();
        for entry in all.into_iter().rev() {
            if let Some(ak) = filter.actor_kind {
                if entry.actor_kind != ak {
                    continue;
                }
            }
            if let Some(rmin) = filter.risk_min {
                if entry.risk < rmin {
                    continue;
                }
            }
            if let Some(st) = filter.status {
                if entry.status != st {
                    continue;
                }
            }
            if let Some(ref kind) = filter.kind {
                if !entry.kind.eq_ignore_ascii_case(kind) {
                    continue;
                }
            }
            if let Some(ref kw) = kw_lower {
                let hay = format!(
                    "{} {} {} {} {}",
                    entry.id, entry.kind, entry.action, entry.summary, entry.actor_detail
                )
                .to_ascii_lowercase();
                if !hay.contains(kw) {
                    continue;
                }
            }
            out.push(entry);
            if out.len() >= limit {
                break;
            }
        }
        Ok(out)
    }

    /// Finds an entry by `tx_id` within the current app's log.
    pub fn find_by_id(&self, tx_id: &str) -> Result<Option<AuditEntry>, ConfigError> {
        let all = self.read_all()?;
        Ok(all.into_iter().rev().find(|e| e.id == tx_id))
    }

    /// Clears the current app's audit log.
    ///
    /// Protocol-level red lines:
    /// - Any AI or System caller is ALWAYS hard-rejected with [`ConfigError::AuditTamperForbidden`].
    /// - Human caller MUST supply a valid one-shot local `R3` confirmation token bound to
    ///   [`clear_log_ops_hash`].
    pub fn clear_log(
        &self,
        actor: &Actor,
        confirm_gate: &ConfirmGate,
        remote_confirm_flag: bool,
        confirm_token: Option<&str>,
    ) -> Result<(), ConfigError> {
        if actor.kind != ActorKind::Human {
            return Err(ConfigError::AuditTamperForbidden {
                reason: format!(
                    "actor {} is forbidden from deleting or modifying audit.jsonl (append-only; human R3 only)",
                    actor.display_label()
                ),
            });
        }
        let hash = clear_log_ops_hash(self.scope.app_id());
        confirm_gate.authorize(
            actor,
            RiskLevel::R3,
            &hash,
            remote_confirm_flag,
            confirm_token,
            epoch_now_ms(),
        )?;
        let _guard = AUDIT_WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        self.scope
            .write_scoped_0600(&self.scope.audit_path(), b"")?;
        Ok(())
    }
}
