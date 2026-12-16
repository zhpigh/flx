//! Pure-Rust EWMA RTT + Jitter + Exponential Failure Penalty + Cooldown Decay
//! scoring core for `AdaptiveNodeScorer` (zero external dependencies).

use std::time::{Duration, Instant};

use crate::config::is_info_placeholder_name;
use crate::routing::adaptive_region::{CircuitState, CircuitStateKind};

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
    pub(crate) last_touched_tick: u64,
}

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
            last_touched_tick: tick,
        }
    }

    pub(crate) fn record_success(&mut self, rtt_ms: u64, alpha: f64, jitter_alpha: f64) {
        let sample = rtt_ms as f64;
        match self.ema_rtt_ms {
            Some(prev) => {
                let deviation = (sample - prev).abs();
                self.ema_jitter_ms =
                    jitter_alpha * deviation + (1.0 - jitter_alpha) * self.ema_jitter_ms;
                self.ema_rtt_ms = Some(alpha * sample + (1.0 - alpha) * prev);
            }
            None => {
                self.ema_rtt_ms = Some(sample);
                self.ema_jitter_ms = 0.0;
            }
        }
        self.total_successes = self.total_successes.saturating_add(1);
        self.recent_successes += 1.0;
        self.decay_recent();
        self.consecutive_failures = 0;
        self.circuit = CircuitState::Closed;
    }

    pub(crate) fn record_failure(
        &mut self,
        now: Instant,
        threshold: u32,
        base_cd: Duration,
        max_cd: Duration,
    ) {
        self.total_failures = self.total_failures.saturating_add(1);
        self.recent_failures += 1.0;
        self.decay_recent();
        self.consecutive_failures = self.consecutive_failures.saturating_add(1);
        let was_half_open = matches!(self.circuit, CircuitState::HalfOpen { .. });
        if was_half_open || self.consecutive_failures >= threshold {
            let exp = self.consecutive_failures.saturating_sub(threshold).min(6);
            let cooldown = base_cd.saturating_mul(1u32 << exp).min(max_cd);
            self.circuit = CircuitState::Open {
                cooldown_until: now + cooldown,
            };
        }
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
            .or_else(|| fallback_rtt_ms.map(|v| v as f64))
            .unwrap_or(DEFAULT_FALLBACK_RTT_MS)
            .max(0.0);
        let jitter_penalty = (self.ema_jitter_ms * jitter_weight.max(0.0)).max(0.0);
        let effective_rtt = rtt + jitter_penalty;
        let latency_component = 1000.0 / (1.0 + effective_rtt / 100.0);
        let reliability = (1.0 - self.failure_rate()).clamp(0.05, 1.0);
        let consec_penalty = 0.5_f64.powi(self.consecutive_failures.min(6) as i32);
        (latency_component * reliability * consec_penalty * circuit_mult).clamp(0.0, 1000.0)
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
        let threshold = inc_score * (1.0 + hysteresis_margin.max(0.0));
        if best_score < threshold {
            let entry = scored.remove(pos);
            scored.insert(0, entry);
        }
    }
    scored.into_iter().map(|(_, _, n)| n).collect()
}
