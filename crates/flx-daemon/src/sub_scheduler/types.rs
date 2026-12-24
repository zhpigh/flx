//! Wire-safe read-only types for `SubScheduler` (RSI #06 Serialize-only; ZERO URL leakage).

use serde::Serialize;

/// Redacted per-subscription schedule view (RSI #06 Serialize-only; ZERO raw URL/token).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubScheduleView {
    pub sub_id: String,
    pub enabled: bool,
    pub interval_secs: u64,
    pub next_run_at_ms: Option<u64>,
    pub last_attempt_at_ms: Option<u64>,
    pub last_success_at_ms: Option<u64>,
    pub last_error_code: Option<String>,
    pub consecutive_failures: u32,
    pub backoff_secs: u64,
    pub total_refreshes: u64,
    pub total_preserved_on_error: u64,
}

/// Read-only global scheduler telemetry view (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubSchedulerStatusView {
    pub max_scheduled_subs: usize,
    pub scheduled_count: usize,
    pub enabled_count: usize,
    pub total_refreshes: u64,
    pub total_preserved_on_error: u64,
    pub schedules: Vec<SubScheduleView>,
}

/// Outcome of ticking a single scheduled subscription (RSI #06 Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SubTickItemOutcome {
    Refreshed,
    PreservedOnError,
    SkippedNotDue,
    SkippedDisabled,
    SkippedInFlight,
}

/// Per-subscription tick report entry (RSI #06 Serialize-only; ZERO raw URL/token).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubTickItemResult {
    pub sub_id: String,
    pub outcome: SubTickItemOutcome,
    pub preserved_existing_nodes: bool,
    pub imported_count: usize,
    pub removed_count: usize,
    pub total_nodes: usize,
    pub error_code: Option<String>,
    pub consecutive_failures: u32,
    pub backoff_secs: u64,
    pub next_run_at_ms: Option<u64>,
}

/// Aggregated tick execution summary (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubTickReport {
    pub now_ms: u64,
    pub checked_count: usize,
    pub refreshed_count: usize,
    pub preserved_on_error_count: usize,
    pub skipped_count: usize,
    pub results: Vec<SubTickItemResult>,
}
