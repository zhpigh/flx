//! Bounded subscription silent auto-refresh scheduler (`SubScheduler`).
//!
//! Security & privacy invariants:
//! - Hard table cap `MAX_SCHEDULED_SUBS = 64` (matching `MAX_SUBSCRIPTION_GROUPS`).
//! - Interval strictly bounded to `900..=604_800` secs (`15m..=7d`, default `43_200` / `12h`).
//! - Exponential backoff on consecutive errors: `min(300 * 2^(fail - 1), 21_600)` (max 6h).
//! - ZERO raw subscription URL/token storage, logging, or exposure in views/errors (RSI #06).
//! - Concurrency-safe: uses `std::sync::Mutex` (never held across `.await`) + per-sub `in_flight`
//!   deduplication set.

pub mod runner;
mod types;

use std::collections::HashSet;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{SystemTime, UNIX_EPOCH};

use flx_core::{GuardrailError, MAX_SUBSCRIPTION_GROUP_LEN, VecMap};
use flx_i18n::MessageKey;

use crate::tunnel::guard::contains_control_or_invisible;
pub use types::{
    SubScheduleView, SubSchedulerStatusView, SubTickItemOutcome, SubTickItemResult, SubTickReport,
};

pub const MAX_SCHEDULED_SUBS: usize = 64;
pub const MIN_SUB_SCHEDULE_INTERVAL_SECS: u64 = 900;
pub const MAX_SUB_SCHEDULE_INTERVAL_SECS: u64 = 604_800;
pub const DEFAULT_SUB_SCHEDULE_INTERVAL_SECS: u64 = 43_200;
pub const SUB_BACKOFF_BASE_SECS: u64 = 300;
pub const SUB_BACKOFF_MAX_SECS: u64 = 21_600;

/// Compute bounded exponential retry backoff in seconds:
/// `min(300 * 2^(consecutive_failures - 1), 21_600)` (0 when `consecutive_failures == 0`).
pub const fn compute_backoff_secs(consecutive_failures: u32) -> u64 {
    if consecutive_failures == 0 {
        return 0;
    }
    let exp = consecutive_failures - 1;
    let shift = if exp > 16 { 16 } else { exp };
    let raw = SUB_BACKOFF_BASE_SECS.saturating_mul(1u64 << shift);
    if raw > SUB_BACKOFF_MAX_SECS {
        SUB_BACKOFF_MAX_SECS
    } else {
        raw
    }
}

/// Validate a subscription identifier (`sub_id` == subscription group label) with strict trim.
pub fn validate_sub_id(raw: &str) -> Result<String, GuardrailError> {
    if raw.is_empty()
        || raw.trim() != raw
        || raw.len() > MAX_SUBSCRIPTION_GROUP_LEN
        || contains_control_or_invisible(raw)
    {
        return Err(GuardrailError::invalid_argument(
            "sub_id",
            "sub_id must be 1..=128 trimmed printable bytes without control/invisible chars",
        ));
    }
    Ok(raw.to_string())
}

/// Validate auto-refresh interval bounds (`900..=604_800` secs).
pub fn validate_interval_secs(interval_secs: u64) -> Result<u64, GuardrailError> {
    if !(MIN_SUB_SCHEDULE_INTERVAL_SECS..=MAX_SUB_SCHEDULE_INTERVAL_SECS).contains(&interval_secs) {
        return Err(GuardrailError::invalid_argument(
            "interval_secs",
            "interval_secs must be within 900..=604800 seconds (15m..=7d)",
        ));
    }
    Ok(interval_secs)
}

/// Map a `GuardrailError` to a fixed machine-stable error code with ZERO URL/host leakage.
pub fn map_guardrail_error_code(err: &GuardrailError) -> &'static str {
    match err.message_key {
        MessageKey::ErrSubSsrfBlocked => "ERR_SUB_SSRF_BLOCKED",
        MessageKey::ErrSubFetchTimeout => "ERR_SUB_FETCH_TIMEOUT",
        MessageKey::ErrSubDnsFailed => "ERR_SUB_DNS_FAILED",
        MessageKey::ErrSubHttpError => "ERR_SUB_HTTP_ERROR",
        MessageKey::ErrSubFetchFailed => "ERR_SUB_FETCH_FAILED",
        MessageKey::ErrInvalidArgument => "ERR_SUB_INVALID_PAYLOAD",
        MessageKey::ErrNotFound => "ERR_SUB_NOT_FOUND",
        _ => "ERR_SUB_REFRESH_FAILED",
    }
}

pub(crate) fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
struct SubScheduleRecord {
    enabled: bool,
    interval_secs: u64,
    next_run_at_ms: Option<u64>,
    last_attempt_at_ms: Option<u64>,
    last_success_at_ms: Option<u64>,
    last_error_code: Option<String>,
    consecutive_failures: u32,
    backoff_secs: u64,
    total_refreshes: u64,
    total_preserved_on_error: u64,
}

impl SubScheduleRecord {
    fn to_view(&self, sub_id: &str) -> SubScheduleView {
        SubScheduleView {
            sub_id: sub_id.to_string(),
            enabled: self.enabled,
            interval_secs: self.interval_secs,
            next_run_at_ms: self.next_run_at_ms,
            last_attempt_at_ms: self.last_attempt_at_ms,
            last_success_at_ms: self.last_success_at_ms,
            last_error_code: self.last_error_code.clone(),
            consecutive_failures: self.consecutive_failures,
            backoff_secs: self.backoff_secs,
            total_refreshes: self.total_refreshes,
            total_preserved_on_error: self.total_preserved_on_error,
        }
    }
}

#[derive(Debug, Default)]
struct SubSchedulerInner {
    entries: VecMap<String, SubScheduleRecord>,
    in_flight: HashSet<String>,
}

/// Thread-safe bounded subscription auto-refresh scheduler.
#[derive(Debug, Clone, Default)]
pub struct SubScheduler {
    inner: Arc<StdMutex<SubSchedulerInner>>,
}

impl SubScheduler {
    pub fn new() -> Self {
        Self::default()
    }

    /// Create or update a schedule entry for an existing subscription `sub_id`.
    pub fn set_schedule(
        &self,
        sub_id: &str,
        enabled: Option<bool>,
        interval_secs: Option<u64>,
        now_ms: u64,
    ) -> Result<SubScheduleView, GuardrailError> {
        let clean_id = validate_sub_id(sub_id)?;
        let valid_interval = interval_secs.map(validate_interval_secs).transpose()?;
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| GuardrailError::conflict("subscription scheduler lock poisoned"))?;
        if let Some(existing) = guard.entries.get_mut(&clean_id) {
            if let Some(en) = enabled {
                existing.enabled = en;
            }
            if let Some(iv) = valid_interval {
                existing.interval_secs = iv;
            }
            existing.next_run_at_ms = if existing.enabled {
                Some(now_ms.saturating_add(existing.interval_secs.saturating_mul(1_000)))
            } else {
                None
            };
            return Ok(existing.to_view(&clean_id));
        }
        if guard.entries.len() >= MAX_SCHEDULED_SUBS {
            return Err(GuardrailError::conflict(
                "maximum scheduled subscriptions (64) reached",
            ));
        }
        let en = enabled.unwrap_or(true);
        let iv = valid_interval.unwrap_or(DEFAULT_SUB_SCHEDULE_INTERVAL_SECS);
        let rec = SubScheduleRecord {
            enabled: en,
            interval_secs: iv,
            next_run_at_ms: en.then(|| now_ms.saturating_add(iv.saturating_mul(1_000))),
            last_attempt_at_ms: None,
            last_success_at_ms: None,
            last_error_code: None,
            consecutive_failures: 0,
            backoff_secs: 0,
            total_refreshes: 0,
            total_preserved_on_error: 0,
        };
        let view = rec.to_view(&clean_id);
        guard.entries.insert(clean_id, rec);
        Ok(view)
    }

    /// Remove a schedule entry (e.g. when `sub.remove` deletes the subscription).
    pub fn remove_schedule(&self, sub_id: &str) -> bool {
        self.inner
            .lock()
            .is_ok_and(|mut g| g.entries.remove(sub_id).is_some())
    }

    /// Get a single schedule view.
    pub fn get_schedule(&self, sub_id: &str) -> Option<SubScheduleView> {
        let guard = self.inner.lock().ok()?;
        guard.entries.get(sub_id).map(|r| r.to_view(sub_id))
    }

    /// Return read-only global schedule status.
    pub fn status_all(&self) -> SubSchedulerStatusView {
        let Ok(guard) = self.inner.lock() else {
            return SubSchedulerStatusView {
                max_scheduled_subs: MAX_SCHEDULED_SUBS,
                scheduled_count: 0,
                enabled_count: 0,
                total_refreshes: 0,
                total_preserved_on_error: 0,
                schedules: Vec::new(),
            };
        };
        let mut schedules: Vec<SubScheduleView> =
            guard.entries.iter().map(|(k, v)| v.to_view(k)).collect();
        flx_core::compact_sort_by(&mut schedules, |a, b| a.sub_id.cmp(&b.sub_id));
        let enabled_count = schedules.iter().filter(|s| s.enabled).count();
        let total_refreshes = schedules.iter().map(|s| s.total_refreshes).sum();
        let total_preserved_on_error = schedules.iter().map(|s| s.total_preserved_on_error).sum();
        SubSchedulerStatusView {
            max_scheduled_subs: MAX_SCHEDULED_SUBS,
            scheduled_count: schedules.len(),
            enabled_count,
            total_refreshes,
            total_preserved_on_error,
            schedules,
        }
    }

    /// Fast O(N <= 64) check whether any enabled subscription is due at `now_ms`.
    pub fn has_due(&self, now_ms: u64) -> bool {
        let Ok(guard) = self.inner.lock() else {
            return false;
        };
        guard.entries.iter().any(|(id, r)| {
            r.enabled
                && !guard.in_flight.contains(id)
                && r.next_run_at_ms.is_some_and(|next| next <= now_ms)
        })
    }

    pub(crate) fn try_acquire_in_flight(&self, sub_id: &str) -> Option<InFlightGuard> {
        let mut guard = self.inner.lock().ok()?;
        if !guard.in_flight.insert(sub_id.to_string()) {
            return None;
        }
        Some(InFlightGuard {
            inner: Arc::clone(&self.inner),
            sub_id: sub_id.to_string(),
        })
    }

    pub(crate) fn record_success(&self, sub_id: &str, now_ms: u64) -> Option<SubScheduleView> {
        let mut guard = self.inner.lock().ok()?;
        let rec = guard.entries.get_mut(sub_id)?;
        rec.last_attempt_at_ms = Some(now_ms);
        rec.last_success_at_ms = Some(now_ms);
        rec.last_error_code = None;
        rec.consecutive_failures = 0;
        rec.backoff_secs = 0;
        rec.total_refreshes = rec.total_refreshes.saturating_add(1);
        rec.next_run_at_ms = rec
            .enabled
            .then(|| now_ms.saturating_add(rec.interval_secs.saturating_mul(1_000)));
        Some(rec.to_view(sub_id))
    }

    pub(crate) fn record_failure(
        &self,
        sub_id: &str,
        now_ms: u64,
        error_code: &str,
    ) -> Option<SubScheduleView> {
        let mut guard = self.inner.lock().ok()?;
        let rec = guard.entries.get_mut(sub_id)?;
        rec.last_attempt_at_ms = Some(now_ms);
        rec.last_error_code = Some(error_code.to_string());
        rec.consecutive_failures = rec.consecutive_failures.saturating_add(1);
        rec.backoff_secs = compute_backoff_secs(rec.consecutive_failures);
        rec.total_preserved_on_error = rec.total_preserved_on_error.saturating_add(1);
        rec.next_run_at_ms = rec
            .enabled
            .then(|| now_ms.saturating_add(rec.backoff_secs.saturating_mul(1_000)));
        Some(rec.to_view(sub_id))
    }
}

pub(crate) struct InFlightGuard {
    inner: Arc<StdMutex<SubSchedulerInner>>,
    sub_id: String,
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.in_flight.remove(&self.sub_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_is_exponential_and_capped_at_six_hours() {
        assert_eq!(compute_backoff_secs(0), 0);
        assert_eq!(compute_backoff_secs(1), 300);
        assert_eq!(compute_backoff_secs(2), 600);
        assert_eq!(compute_backoff_secs(3), 1_200);
        assert_eq!(compute_backoff_secs(7), 19_200);
        assert_eq!(compute_backoff_secs(8), 21_600);
        assert_eq!(compute_backoff_secs(100), 21_600);
    }

    #[test]
    fn schedule_table_enforces_bounds_and_64_cap() {
        let sched = SubScheduler::new();
        assert!(
            sched
                .set_schedule("  padded ", Some(true), Some(900), 1000)
                .is_err()
        );
        assert!(
            sched
                .set_schedule("ok", Some(true), Some(899), 1000)
                .is_err()
        );
        assert!(
            sched
                .set_schedule("ok", Some(true), Some(604_801), 1000)
                .is_err()
        );
        for i in 0..MAX_SCHEDULED_SUBS {
            sched
                .set_schedule(&format!("sub-{i:02}"), Some(true), Some(900), 1000)
                .unwrap();
        }
        assert!(
            sched
                .set_schedule("sub-overflow", Some(true), Some(900), 1000)
                .is_err()
        );
    }
}
