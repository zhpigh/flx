//! Pure-Rust EWMA RTT + Jitter + Exponential Failure Penalty + Cooldown Decay
//! scoring core for `AdaptiveNodeScorer` (zero external dependencies).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::config::is_info_placeholder_name;
use crate::routing::adaptive_region::{CircuitState, CircuitStateKind};
use crate::routing::auto_quarantine::{AutoQuarantineConfig, QuarantineReason};
use crate::vec_map::VecMap;

pub(crate) fn finite_clamp(v: f64, lo: f64, hi: f64, default: f64) -> f64 {
    if v.is_finite() {
        v.clamp(lo, hi)
    } else {
        default
    }
}

pub(crate) const DEFAULT_FALLBACK_RTT_MS: f64 = 150.0;
const RECENT_DECAY_WINDOW: f64 = 20.0;
const RECENT_DECAY_FACTOR: f64 = 0.85;
pub(crate) const DEFAULT_JITTER_ALPHA: f64 = 0.25;
pub(crate) const DEFAULT_JITTER_WEIGHT: f64 = 1.5;
pub(crate) const DEFAULT_HYSTERESIS_MARGIN: f64 = 0.12;

#[derive(Debug, Clone)]
pub(crate) struct NodeScoreEntry {
    pub(crate) ema_rtt_ms: Option<f64>,
    pub(crate) ema_jitter_ms: f64,
    pub(crate) total_successes: u64,
    pub(crate) total_failures: u64,
    pub(crate) recent_successes: f64,
    pub(crate) recent_failures: f64,
    pub(crate) consecutive_failures: u32,
    pub(crate) circuit: CircuitState,
    pub(crate) quarantined_until: Option<Instant>,
    pub(crate) quarantine_reason: Option<QuarantineReason>,
    pub(crate) quarantine_strikes: u32,
    pub(crate) last_touched_tick: u64,
}

const MAX_COOLDOWN_DURATION: Duration = Duration::from_secs(86_400);

impl NodeScoreEntry {
    pub(crate) fn new(tick: u64) -> Self {
        Self {
            ema_rtt_ms: None,
            ema_jitter_ms: 0.0,
            total_successes: 0,
            total_failures: 0,
            recent_successes: 0.0,
            recent_failures: 0.0,
            consecutive_failures: 0,
            circuit: CircuitState::Closed,
            quarantined_until: None,
            quarantine_reason: None,
            quarantine_strikes: 0,
            last_touched_tick: tick,
        }
    }

    pub(crate) fn is_quarantined(&self, now: Instant) -> bool {
        self.quarantined_until.is_some_and(|until| now < until)
    }

    pub(crate) fn record_success(
        &mut self,
        rtt_ms: u64,
        alpha: f64,
        jitter_alpha: f64,
        now: Instant,
        q_cfg: &AutoQuarantineConfig,
    ) {
        let alpha = if alpha.is_finite() {
            alpha.clamp(0.05, 0.95)
        } else {
            0.30
        };
        let jitter_alpha = if jitter_alpha.is_finite() {
            jitter_alpha.clamp(0.05, 0.95)
        } else {
            DEFAULT_JITTER_ALPHA
        };
        let sample = rtt_ms as f64;
        let recovering_from_quarantine = self.quarantined_until.is_some()
            || matches!(self.circuit, CircuitState::HalfOpen { .. });
        if recovering_from_quarantine {
            self.ema_rtt_ms = Some(sample);
            self.ema_jitter_ms = 0.0;
        } else {
            match self.ema_rtt_ms.filter(|v| v.is_finite()) {
                Some(prev) => {
                    let prev_j = if self.ema_jitter_ms.is_finite() {
                        self.ema_jitter_ms.max(0.0)
                    } else {
                        0.0
                    };
                    let deviation = (sample - prev).abs();
                    self.ema_jitter_ms = jitter_alpha * deviation + (1.0 - jitter_alpha) * prev_j;
                    self.ema_rtt_ms = Some(alpha * sample + (1.0 - alpha) * prev);
                }
                None => {
                    self.ema_rtt_ms = Some(sample);
                    self.ema_jitter_ms = 0.0;
                }
            }
        }
        self.total_successes = self.total_successes.saturating_add(1);
        self.recent_successes += 1.0;
        self.decay_recent();
        self.consecutive_failures = 0;

        if !recovering_from_quarantine
            && self.total_successes >= 2
            && self.ema_jitter_ms > q_cfg.max_jitter_ms
        {
            self.enter_quarantine(now, QuarantineReason::HighJitter, q_cfg);
        } else {
            self.quarantined_until = None;
            self.quarantine_reason = None;
            self.quarantine_strikes = 0;
            self.circuit = CircuitState::Closed;
        }
    }

    pub(crate) fn record_failure(
        &mut self,
        now: Instant,
        threshold: u32,
        base_cd: Duration,
        max_cd: Duration,
        q_cfg: &AutoQuarantineConfig,
    ) {
        self.total_failures = self.total_failures.saturating_add(1);
        self.recent_failures += 1.0;
        self.decay_recent();
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        let was_half_open = matches!(self.circuit, CircuitState::HalfOpen { .. });
        let was_quarantined = self.quarantined_until.is_some();
        if self.consecutive_failures >= q_cfg.consecutive_failure_threshold || was_quarantined {
            self.enter_quarantine(now, QuarantineReason::ConsecutiveFailures, q_cfg);
            return;
        }
        if was_half_open || self.consecutive_failures >= threshold {
            let exp = self.consecutive_failures.saturating_sub(threshold).min(6);
            let capped_max = max_cd.min(MAX_COOLDOWN_DURATION);
            let capped_base = base_cd.min(capped_max);
            let cooldown = capped_base
                .saturating_mul(1u32 << exp)
                .min(capped_max)
                .min(MAX_COOLDOWN_DURATION);
            let cooldown_until = now.checked_add(cooldown).unwrap_or(now);
            self.circuit = CircuitState::Open { cooldown_until };
        }
    }

    fn enter_quarantine(
        &mut self,
        now: Instant,
        reason: QuarantineReason,
        q_cfg: &AutoQuarantineConfig,
    ) {
        self.quarantine_strikes = self.quarantine_strikes.saturating_add(1);
        let cooldown = q_cfg.compute_cooldown(self.quarantine_strikes);
        let until = now.checked_add(cooldown).unwrap_or(now);
        self.quarantined_until = Some(until);
        self.quarantine_reason = Some(reason);
        self.circuit = CircuitState::Open {
            cooldown_until: until,
        };
    }

    pub(crate) fn refresh_circuit(&mut self, now: Instant, probe_timeout: Duration) {
        let reset_half_open = match self.circuit {
            CircuitState::Open { cooldown_until } => now >= cooldown_until,
            CircuitState::HalfOpen {
                probe_in_flight: true,
                probe_started_at: Some(started),
            } => now.saturating_duration_since(started) >= probe_timeout,
            _ => false,
        };
        if reset_half_open {
            self.circuit = CircuitState::HalfOpen {
                probe_in_flight: false,
                probe_started_at: None,
            };
        }
    }

    pub(crate) fn effective_state_kind(&self, now: Instant) -> CircuitStateKind {
        match self.circuit {
            CircuitState::Closed => CircuitStateKind::Closed,
            CircuitState::Open { cooldown_until } if now >= cooldown_until => {
                CircuitStateKind::HalfOpen
            }
            CircuitState::Open { .. } => CircuitStateKind::Open,
            CircuitState::HalfOpen { .. } => CircuitStateKind::HalfOpen,
        }
    }

    pub(crate) fn failure_rate(&self) -> f64 {
        let total = self.recent_successes + self.recent_failures;
        if total <= 0.0 {
            0.0
        } else {
            (self.recent_failures / total).clamp(0.0, 1.0)
        }
    }

    fn decay_recent(&mut self) {
        if self.recent_successes + self.recent_failures > RECENT_DECAY_WINDOW {
            self.recent_successes *= RECENT_DECAY_FACTOR;
            self.recent_failures *= RECENT_DECAY_FACTOR;
        }
    }

    pub(crate) fn score(
        &self,
        now: Instant,
        probe_timeout: Duration,
        base_cooldown: Duration,
        jitter_weight: f64,
        fallback_rtt_ms: Option<u64>,
    ) -> f64 {
        let circuit_mult = match self.circuit {
            CircuitState::Closed => 1.0,
            CircuitState::Open { cooldown_until } if now >= cooldown_until => {
                // Smooth cooldown decay recovery: rises from 0.35 toward 0.55 after cooldown expires.
                let over_secs = now.saturating_duration_since(cooldown_until).as_secs_f64();
                let scale = base_cooldown.as_secs_f64().max(1.0);
                let decay = 1.0 - (-over_secs / scale).exp();
                0.35 + 0.20 * decay
            }
            CircuitState::Open { .. } => 0.0,
            CircuitState::HalfOpen {
                probe_in_flight: true,
                probe_started_at,
            } if !probe_started_at
                .is_some_and(|s| now.saturating_duration_since(s) >= probe_timeout) =>
            {
                0.0
            }
            CircuitState::HalfOpen { .. } => 0.35,
        };
        if circuit_mult == 0.0 {
            return 0.0;
        }
        let rtt = self
            .ema_rtt_ms
            .filter(|v| v.is_finite())
            .or_else(|| fallback_rtt_ms.map(|v| v as f64))
            .unwrap_or(DEFAULT_FALLBACK_RTT_MS)
            .max(0.0);
        let jw = if jitter_weight.is_finite() {
            jitter_weight.max(0.0)
        } else {
            DEFAULT_JITTER_WEIGHT
        };
        let ema_j = if self.ema_jitter_ms.is_finite() {
            self.ema_jitter_ms.max(0.0)
        } else {
            0.0
        };
        let jitter_penalty = (ema_j * jw).max(0.0);
        let effective_rtt = rtt + jitter_penalty;
        let latency_component = 1000.0 / (1.0 + effective_rtt / 100.0);
        let reliability = (1.0 - self.failure_rate()).clamp(0.05, 1.0);
        let consec_penalty = 0.5_f64.powi(self.consecutive_failures.min(6) as i32);
        let raw = latency_component * reliability * consec_penalty * circuit_mult;
        if raw.is_finite() {
            raw.clamp(0.0, 1000.0)
        } else {
            0.0
        }
    }

    pub(crate) fn to_snapshot(
        &self,
        name: &str,
        now: Instant,
        probe_timeout: Duration,
        base_cd: Duration,
        jitter_w: f64,
    ) -> crate::routing::adaptive_region::NodeHealthSnapshot {
        crate::routing::adaptive_region::NodeHealthSnapshot {
            name: name.to_string(),
            circuit_state: self.effective_state_kind(now),
            health_score: self
                .score(now, probe_timeout, base_cd, jitter_w, None)
                .round() as u32,
            ema_rtt_ms: self.ema_rtt_ms.map(|v| v.round() as u64),
            ema_jitter_ms: self.ema_jitter_ms.round() as u64,
            success_count: self.total_successes,
            failure_count: self.total_failures,
            consecutive_failures: self.consecutive_failures,
            failure_rate_bps: (self.failure_rate() * 10_000.0).round() as u32,
            cooldown_remaining_ms: self.cooldown_remaining_ms(now),
        }
    }

    pub(crate) fn cooldown_remaining_ms(&self, now: Instant) -> u64 {
        match self.circuit {
            CircuitState::Open { cooldown_until } if cooldown_until > now => {
                cooldown_until.saturating_duration_since(now).as_millis() as u64
            }
            _ => 0,
        }
    }
}

pub(crate) fn default_rtt_score(name: &str, fallback_rtt_ms: Option<u64>) -> f64 {
    if is_info_placeholder_name(name) {
        return 0.0;
    }
    let rtt = fallback_rtt_ms
        .map(|v| v as f64)
        .unwrap_or(DEFAULT_FALLBACK_RTT_MS);
    (1000.0 / (1.0 + rtt / 100.0)).clamp(0.0, 1000.0)
}

/// Apply anti-oscillation hysteresis to a pre-sorted `(score, is_closed, name)` list.
/// A healthy (`Closed`) incumbent remains primary unless the best challenger beats it by at least
/// `hysteresis_margin` (e.g., 12% higher composite score).
pub(crate) fn apply_hysteresis(
    mut scored: Vec<(f64, bool, String)>,
    current_incumbent: Option<&str>,
    hysteresis_margin: f64,
) -> Vec<String> {
    if let Some(incumbent) = current_incumbent
        && let Some(pos) = scored
            .iter()
            .position(|(s, closed, name)| name == incumbent && *closed && *s > 0.0)
        && pos > 0
    {
        let best_score = scored[0].0;
        let inc_score = scored[pos].0;
        let margin = if hysteresis_margin.is_finite() {
            hysteresis_margin.max(0.0)
        } else {
            DEFAULT_HYSTERESIS_MARGIN
        };
        let threshold = inc_score * (1.0 + margin);
        if best_score < threshold {
            let entry = scored.remove(pos);
            scored.insert(0, entry);
        }
    }
    scored.into_iter().map(|(_, _, n)| n).collect()
}

/// Last-resort safety fallback when every non-placeholder candidate is circuit-open/quarantined.
/// Selects the single candidate with earliest `cooldown_until` (ties: fewest `quarantine_strikes`,
/// lowest `fallback_rtt_ms`, then name) and transitions that one `Open` entry to `HalfOpen`.
pub(crate) fn select_last_resort_candidate(
    entries: &mut VecMap<String, NodeScoreEntry>,
    candidates: &[String],
    latency_cache: &HashMap<String, u64>,
    now: Instant,
) -> Option<String> {
    let mut best = None;
    for name in candidates {
        if is_info_placeholder_name(name) {
            continue;
        }
        let fallback_rtt = latency_cache.get(name).copied().unwrap_or(u64::MAX);
        let key = match entries.get(name) {
            Some(e) => match e.circuit {
                CircuitState::Open { cooldown_until } => (
                    1u8,
                    cooldown_until,
                    e.quarantine_strikes,
                    fallback_rtt,
                    name.as_str(),
                ),
                CircuitState::HalfOpen { .. } | CircuitState::Closed => {
                    (0u8, now, e.quarantine_strikes, fallback_rtt, name.as_str())
                }
            },
            None => (0u8, now, 0u32, fallback_rtt, name.as_str()),
        };
        if best.as_ref().is_none_or(|(bk, _)| key < *bk) {
            best = Some((key, name));
        }
    }
    let best_name = best?.1.clone();
    if let Some(entry) = entries.get_mut(&best_name)
        && matches!(entry.circuit, CircuitState::Open { .. })
    {
        entry.circuit = CircuitState::HalfOpen {
            probe_in_flight: false,
            probe_started_at: None,
        };
    }
    Some(best_name)
}
