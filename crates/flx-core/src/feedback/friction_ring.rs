//! Local-only bounded AI/CLI friction ring log (`<= 256` sanitized entries, zero network I/O).
//!
//! Captures structured routing/network failures, timeouts, retry bursts, human preemptions,
//! and capability gaps for local RSI clustering without ever transmitting data off-device.

use crate::VecMap;
use std::collections::VecDeque;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::config::persistence::{read_regular_file_nofollow_bounded, write_atomic_file_no_backup};
use crate::feedback::builder::generate_feedback_id;
use crate::feedback::fs_guard::ensure_secure_parent_for_file;
use crate::feedback::sanitizer::FeedbackSanitizer;
use crate::feedback::schema::{
    DEFAULT_FRICTION_RING_CAPACITY, FEEDBACK_SCHEMA_VERSION, FeedbackError, FeedbackProduct,
    FeedbackSource,
};

/// Maximum serialized byte size of the persisted JSONL friction ring log (512 KiB).
pub const MAX_FRICTION_LOG_BYTES: u64 = 512 * 1024;
/// Maximum serialized byte size of a single JSONL friction event including trailing `\n`
/// (`256 * 1536 = 384 KiB <= 512 KiB`, mathematically preventing write > read self-DoS).
pub const MAX_FRICTION_EVENT_BYTES: usize = 1536;
const MAX_PARAM_SKELETON_KEYS: usize = 12;
const MAX_PARAM_KEY_BYTES: usize = 32;
const MAX_TOOL_BYTES: usize = 96;
const MAX_ERROR_CODE_BYTES: usize = 64;
const MAX_SUMMARY_BYTES: usize = 384;

/// Structured friction category for AI/CLI RSI clustering.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum FrictionCategory {
    RouteFailure,
    Timeout,
    RetryBurst,
    UnexpectedError,
    HumanPreempted,
    CapabilityGap,
    #[default]
    Other,
}

impl FrictionCategory {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "route_failure" | "route-failure" | "route" => Some(Self::RouteFailure),
            "timeout" => Some(Self::Timeout),
            "retry_burst" | "retry-burst" | "retry" => Some(Self::RetryBurst),
            "unexpected_error" | "unexpected-error" | "error" => Some(Self::UnexpectedError),
            "human_preempted" | "human-preempted" | "preempted" => Some(Self::HumanPreempted),
            "capability_gap" | "capability-gap" | "gap" => Some(Self::CapabilityGap),
            "other" => Some(Self::Other),
            _ => None,
        }
    }
}

/// Sanitized structured friction event stored in the local bounded ring.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrictionEvent {
    pub schema: String,
    pub id: String,
    pub timestamp_unix_secs: u64,
    pub source: FeedbackSource,
    pub product: FeedbackProduct,
    pub tool_or_cmd: String,
    pub category: FrictionCategory,
    pub error_code: Option<String>,
    pub latency_ms: Option<u64>,
    pub retry_count: u32,
    pub summary: String,
    pub param_skeleton: Vec<String>,
    pub redaction_verified: bool,
}

/// Raw friction input prior to fail-closed local sanitization.
#[derive(Debug, Clone, Default)]
pub struct FrictionEventDraft {
    pub source: FeedbackSource,
    pub tool_or_cmd: String,
    pub category: FrictionCategory,
    pub error_code: Option<String>,
    pub latency_ms: Option<u64>,
    pub retry_count: u32,
    pub summary: String,
    pub param_skeleton: Vec<String>,
}

/// Aggregated RSI cluster for inspecting repeated AI/CLI friction patterns locally.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrictionCluster {
    pub tool_or_cmd: String,
    pub category: FrictionCategory,
    pub error_code: Option<String>,
    pub hits: usize,
    pub max_latency_ms: Option<u64>,
    pub total_retries: u64,
}

/// Bounded local-only FIFO friction ring (`capacity <= 256`, strictly zero outbound I/O).
#[derive(Debug, Clone)]
pub struct FrictionRing {
    capacity: usize,
    events: VecDeque<FrictionEvent>,
    persist_path: Option<PathBuf>,
}

impl Default for FrictionRing {
    fn default() -> Self {
        Self::new(DEFAULT_FRICTION_RING_CAPACITY, None)
    }
}

impl FrictionRing {
    pub fn new(capacity: usize, persist_path: Option<PathBuf>) -> Self {
        let bounded = capacity.clamp(1, DEFAULT_FRICTION_RING_CAPACITY);
        Self {
            capacity: bounded,
            events: VecDeque::with_capacity(bounded.min(64)),
            persist_path,
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    pub fn persist_path(&self) -> Option<&Path> {
        self.persist_path.as_deref()
    }

    pub fn set_persist_path(&mut self, path: Option<PathBuf>) {
        self.persist_path = path;
    }

    /// Load existing sanitized JSONL entries from disk (refuses symlinks, symlinked parents & oversized files).
    pub fn load_from_disk(&mut self) -> Result<usize, FeedbackError> {
        let Some(ref path) = self.persist_path else {
            return Ok(0);
        };
        ensure_secure_parent_for_file(path, false)?;
        let bytes = match read_regular_file_nofollow_bounded(path, MAX_FRICTION_LOG_BYTES) {
            Ok(b) => b,
            Err(crate::ConfigError::Io(ref err)) if err.kind() == ErrorKind::NotFound => {
                return Ok(0);
            }
            Err(err) => return Err(FeedbackError::Config(err)),
        };
        let text = String::from_utf8_lossy(&bytes);
        self.events.clear();
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(val) = crate::parse_json_utf8::<serde_json::Value>(trimmed.as_bytes())
                && let Some(ev) = crate::feedback::crash_store::parse_friction_event_val(&val)
                && ev.redaction_verified
            {
                if self.events.len() >= self.capacity {
                    self.events.pop_front();
                }
                self.events.push_back(ev);
            }
        }
        Ok(self.events.len())
    }

    /// Sanitize, fail-closed verify, append to the bounded ring, and atomically flush to disk.
    pub fn record(
        &mut self,
        draft: &FrictionEventDraft,
        sanitizer: &FeedbackSanitizer,
    ) -> Result<FrictionEvent, FeedbackError> {
        let (tool_or_cmd, _) = sanitizer.sanitize_text(draft.tool_or_cmd.trim(), 64);
        let tool_or_cmd = truncate_utf8_bytes(tool_or_cmd.trim(), MAX_TOOL_BYTES);
        let tool_or_cmd = if tool_or_cmd.is_empty() {
            "unknown_tool".to_string()
        } else {
            tool_or_cmd
        };
        let (summary_raw, _) = sanitizer.sanitize_text(draft.summary.trim(), 240);
        let summary = truncate_utf8_bytes(summary_raw.trim(), MAX_SUMMARY_BYTES);
        if summary.trim().is_empty() {
            return Err(FeedbackError::EmptySummary);
        }
        let error_code = draft.error_code.as_deref().and_then(|c| {
            let (clean, _) = sanitizer.sanitize_text(c.trim(), 48);
            let bounded = truncate_utf8_bytes(clean.trim(), MAX_ERROR_CODE_BYTES);
            (!bounded.is_empty()).then_some(bounded)
        });
        let param_skeleton = sanitize_param_skeleton(&draft.param_skeleton, sanitizer);

        let mut event = FrictionEvent {
            schema: FEEDBACK_SCHEMA_VERSION.to_string(),
            id: generate_feedback_id("fr"),
            timestamp_unix_secs: unix_now_secs(),
            source: draft.source,
            product: FeedbackProduct::Flx,
            tool_or_cmd,
            category: draft.category,
            error_code,
            latency_ms: draft.latency_ms,
            retry_count: draft.retry_count,
            summary,
            param_skeleton,
            redaction_verified: false,
        };

        enforce_event_byte_cap(&mut event)?;
        let verify_json = crate::to_compact_json_string(&event)?;
        sanitizer
            .verify_clean(&verify_json)
            .map_err(FeedbackError::RedactionVerificationFailed)?;
        event.redaction_verified = true;
        if crate::to_compact_json_string(&event)?.len() + 1 > MAX_FRICTION_EVENT_BYTES {
            return Err(FeedbackError::PayloadTooLarge {
                actual: crate::to_compact_json_string(&event)?.len() + 1,
                max: MAX_FRICTION_EVENT_BYTES,
            });
        }

        if self.events.len() >= self.capacity {
            self.events.pop_front();
        }
        self.events.push_back(event.clone());
        self.flush_to_disk()?;
        Ok(event)
    }

    /// Return a snapshot of all retained local friction events (oldest to newest).
    pub fn list_events(&self) -> Vec<FrictionEvent> {
        self.events.iter().cloned().collect()
    }

    /// Aggregate friction events by `(tool_or_cmd, category, error_code)` for RSI clustering.
    pub fn cluster_summary(&self) -> Vec<FrictionCluster> {
        let mut grouped: VecMap<(String, FrictionCategory, Option<String>), FrictionCluster> =
            VecMap::new();
        for ev in &self.events {
            let key = (ev.tool_or_cmd.clone(), ev.category, ev.error_code.clone());
            let entry = grouped.entry(key).or_insert_with(|| FrictionCluster {
                tool_or_cmd: ev.tool_or_cmd.clone(),
                category: ev.category,
                error_code: ev.error_code.clone(),
                hits: 0,
                max_latency_ms: None,
                total_retries: 0,
            });
            entry.hits += 1;
            entry.total_retries += u64::from(ev.retry_count);
            if let Some(lat) = ev.latency_ms {
                entry.max_latency_ms = Some(entry.max_latency_ms.map_or(lat, |m| m.max(lat)));
            }
        }
        let mut clusters: Vec<FrictionCluster> = grouped.into_values().collect();
        crate::compact_sort_by(&mut clusters, |a, b| {
            b.hits
                .cmp(&a.hits)
                .then_with(|| a.tool_or_cmd.cmp(&b.tool_or_cmd))
        });
        clusters
    }

    fn flush_to_disk(&mut self) -> Result<(), FeedbackError> {
        let Some(ref path) = self.persist_path else {
            return Ok(());
        };
        ensure_secure_parent_for_file(path, true)?;
        let max_bytes = MAX_FRICTION_LOG_BYTES as usize;
        let mut lines: Vec<String> = Vec::with_capacity(self.events.len());
        let mut total_bytes = 0usize;
        for ev in &self.events {
            let line = crate::to_compact_json_string(ev)?;
            total_bytes += line.len() + 1;
            lines.push(line);
        }
        let mut drop_count = 0usize;
        while total_bytes > max_bytes && drop_count + 1 < lines.len() {
            total_bytes -= lines[drop_count].len() + 1;
            drop_count += 1;
        }
        for _ in 0..drop_count {
            self.events.pop_front();
        }
        if total_bytes > max_bytes {
            return Err(FeedbackError::PayloadTooLarge {
                actual: total_bytes,
                max: max_bytes,
            });
        }
        let mut out = String::with_capacity(total_bytes);
        for line in lines.into_iter().skip(drop_count) {
            out.push_str(&line);
            out.push('\n');
        }
        write_atomic_file_no_backup(path, out.as_bytes())?;
        Ok(())
    }
}

fn enforce_event_byte_cap(event: &mut FrictionEvent) -> Result<(), FeedbackError> {
    let mut encoded_len = crate::to_compact_json_string(event)?.len() + 1;
    if encoded_len <= MAX_FRICTION_EVENT_BYTES {
        return Ok(());
    }
    while encoded_len > MAX_FRICTION_EVENT_BYTES && !event.param_skeleton.is_empty() {
        event.param_skeleton.pop();
        encoded_len = crate::to_compact_json_string(event)?.len() + 1;
    }
    while encoded_len > MAX_FRICTION_EVENT_BYTES && event.summary.len() > 16 {
        let next_cap = event.summary.len().saturating_mul(3) / 4;
        event.summary = truncate_utf8_bytes(&event.summary, next_cap.max(16));
        encoded_len = crate::to_compact_json_string(event)?.len() + 1;
    }
    if encoded_len > MAX_FRICTION_EVENT_BYTES {
        return Err(FeedbackError::PayloadTooLarge {
            actual: encoded_len,
            max: MAX_FRICTION_EVENT_BYTES,
        });
    }
    Ok(())
}

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

fn sanitize_param_skeleton(keys: &[String], sanitizer: &FeedbackSanitizer) -> Vec<String> {
    let mut out = Vec::new();
    for raw in keys.iter().take(MAX_PARAM_SKELETON_KEYS) {
        let key_only = raw.split(['=', ':']).next().unwrap_or(raw).trim();
        let (clean, _) = sanitizer.sanitize_text(key_only, MAX_PARAM_KEY_BYTES);
        let filtered: String = clean
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
            .take(MAX_PARAM_KEY_BYTES)
            .collect();
        if !filtered.is_empty() && !out.contains(&filtered) {
            out.push(filtered);
        }
    }
    out
}

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
