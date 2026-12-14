//! Bounded, thread-safe self-evolving node scorer & circuit breaker (`AdaptiveNodeScorer`).
//!
//! Solves `mihomo#933` / `v2rayN#4247` ("url-test stuck on first broken node") by scoring every
//! outbound node using EMA latency, decayed recent failure rate, consecutive failure penalties,
//! and a three-state circuit breaker (`Closed` -> `Open(cooldown)` -> `HalfOpen` single probe).

use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

pub use crate::routing::adaptive_region::{
    AdaptiveScorerConfig, CircuitState, CircuitStateKind, NodeHealthSnapshot,
};

/// Hard upper bound on tracked outbound entries in memory (anti-OOM / anti-slow-leak).
pub const MAX_ADAPTIVE_TRACKED_NODES: usize = 512;

/// Maximum in-region failover hops attempted per `auto:*` request in `MixedInbound`.
pub const MAX_AUTO_FAILOVER_HOPS: usize = 3;

const DEFAULT_FALLBACK_RTT_MS: f64 = 150.0;
const RECENT_DECAY_WINDOW: f64 = 20.0;
const RECENT_DECAY_FACTOR: f64 = 0.85;

#[derive(Debug, Clone)]
struct NodeScoreEntry {
    ema_rtt_ms: Option<f64>,
    total_successes: u64,
    total_failures: u64,
    recent_successes: f64,
    recent_failures: f64,
    consecutive_failures: u32,
    circuit: CircuitState,
    last_touched_tick: u64,
}

impl NodeScoreEntry {
    fn new(tick: u64) -> Self {
        Self {
            ema_rtt_ms: None,
            total_successes: 0,
            total_failures: 0,
            recent_successes: 0.0,
            recent_failures: 0.0,
            consecutive_failures: 0,
            circuit: CircuitState::Closed,
            last_touched_tick: tick,
        }
    }

    fn refresh_circuit(&mut self, now: Instant, probe_timeout: Duration) {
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

    fn effective_state_kind(&self, now: Instant) -> CircuitStateKind {
        match self.circuit {
            CircuitState::Closed => CircuitStateKind::Closed,
            CircuitState::Open { cooldown_until } if now >= cooldown_until => {
                CircuitStateKind::HalfOpen
            }
            CircuitState::Open { .. } => CircuitStateKind::Open,
            CircuitState::HalfOpen { .. } => CircuitStateKind::HalfOpen,
        }
    }

    fn failure_rate(&self) -> f64 {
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

    fn score(&self, now: Instant, probe_timeout: Duration, fallback_rtt_ms: Option<u64>) -> f64 {
        let circuit_mult = match self.circuit {
            CircuitState::Closed => 1.0,
            CircuitState::Open { cooldown_until } if now >= cooldown_until => 0.35,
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
        let latency_component = 1000.0 / (1.0 + rtt / 100.0);
        let reliability = (1.0 - self.failure_rate()).clamp(0.05, 1.0);
        let consec_penalty = 0.5_f64.powi(self.consecutive_failures.min(6) as i32);
        (latency_component * reliability * consec_penalty * circuit_mult).clamp(0.0, 1000.0)
    }

    fn cooldown_remaining_ms(&self, now: Instant) -> u64 {
        match self.circuit {
            CircuitState::Open { cooldown_until } if cooldown_until > now => {
                cooldown_until.saturating_duration_since(now).as_millis() as u64
            }
            _ => 0,
        }
    }
}

#[derive(Debug)]
struct AdaptiveScorerInner {
    config: AdaptiveScorerConfig,
    tick: u64,
    entries: HashMap<String, NodeScoreEntry>,
}

impl AdaptiveScorerInner {
    fn touch_or_insert(&mut self, name: &str) -> &mut NodeScoreEntry {
        self.tick = self.tick.saturating_add(1);
        let tick = self.tick;
        if !self.entries.contains_key(name) {
            let cap = self.config.max_nodes.max(1);
            while self.entries.len() >= cap {
                let Some(lru) = self
                    .entries
                    .iter()
                    .min_by_key(|(_, e)| e.last_touched_tick)
                    .map(|(k, _)| k.clone())
                else {
                    break;
                };
                self.entries.remove(&lru);
            }
            self.entries
                .insert(name.to_string(), NodeScoreEntry::new(tick));
        }
        let entry = self.entries.get_mut(name).expect("entry just inserted");
        entry.last_touched_tick = tick;
        entry
    }
}

/// Thread-safe, bounded adaptive node scorer & circuit breaker shared across routing and `MixedInbound`.
#[derive(Debug, Clone)]
pub struct AdaptiveNodeScorer {
    inner: Arc<StdMutex<AdaptiveScorerInner>>,
}

impl Default for AdaptiveNodeScorer {
    fn default() -> Self {
        Self::new()
    }
}

impl AdaptiveNodeScorer {
    pub fn new() -> Self {
        Self::with_config(AdaptiveScorerConfig::default())
    }

    pub fn with_config(config: AdaptiveScorerConfig) -> Self {
        Self {
            inner: Arc::new(StdMutex::new(AdaptiveScorerInner {
                config,
                tick: 0,
                entries: HashMap::new(),
            })),
        }
    }

    /// Record a successful dial/probe with observed latency `rtt_ms`; closes `HalfOpen` circuits.
    pub fn record_success(&self, name: &str, rtt_ms: u64) {
        let Ok(mut guard) = self.inner.lock() else {
            return;
        };
        let alpha = guard.config.ema_alpha.clamp(0.05, 0.95);
        let entry = guard.touch_or_insert(name);
        let sample = rtt_ms as f64;
        entry.ema_rtt_ms = Some(match entry.ema_rtt_ms {
            Some(prev) => alpha * sample + (1.0 - alpha) * prev,
            None => sample,
        });
        entry.total_successes = entry.total_successes.saturating_add(1);
        entry.recent_successes += 1.0;
        entry.decay_recent();
        entry.consecutive_failures = 0;
        entry.circuit = CircuitState::Closed;
    }

    /// Record a dial/probe failure; trips the circuit to `Open(cooldown)` at `failure_threshold`.
    pub fn record_failure(&self, name: &str) {
        let Ok(mut guard) = self.inner.lock() else {
            return;
        };
        let threshold = guard.config.failure_threshold.max(1);
        let base_cd = guard.config.base_cooldown;
        let max_cd = guard.config.max_cooldown.max(base_cd);
        let entry = guard.touch_or_insert(name);
        entry.total_failures = entry.total_failures.saturating_add(1);
        entry.recent_failures += 1.0;
        entry.decay_recent();
        entry.consecutive_failures = entry.consecutive_failures.saturating_add(1);
        let was_half_open = matches!(entry.circuit, CircuitState::HalfOpen { .. });
        if was_half_open || entry.consecutive_failures >= threshold {
            let exp = entry.consecutive_failures.saturating_sub(threshold).min(6);
            let cooldown = base_cd.saturating_mul(1u32 << exp).min(max_cd);
            entry.circuit = CircuitState::Open {
                cooldown_until: Instant::now() + cooldown,
            };
        }
    }

    /// Acquire permission to dial `name`: `true` for `Closed` or a SINGLE probe once `Open` expires.
    pub fn try_begin_attempt(&self, name: &str) -> bool {
        let Ok(mut guard) = self.inner.lock() else {
            return true;
        };
        let probe_timeout = guard.config.half_open_probe_timeout;
        let now = Instant::now();
        let Some(entry) = guard.entries.get_mut(name) else {
            return true;
        };
        entry.refresh_circuit(now, probe_timeout);
        match entry.circuit {
            CircuitState::Closed => true,
            CircuitState::Open { .. }
            | CircuitState::HalfOpen {
                probe_in_flight: true,
                ..
            } => false,
            CircuitState::HalfOpen {
                probe_in_flight: false,
                ..
            } => {
                entry.circuit = CircuitState::HalfOpen {
                    probe_in_flight: true,
                    probe_started_at: Some(now),
                };
                true
            }
        }
    }

    pub fn circuit_state(&self, name: &str) -> CircuitStateKind {
        let Ok(guard) = self.inner.lock() else {
            return CircuitStateKind::Closed;
        };
        let now = Instant::now();
        guard
            .entries
            .get(name)
            .map(|e| e.effective_state_kind(now))
            .unwrap_or(CircuitStateKind::Closed)
    }

    pub fn composite_score(&self, name: &str, fallback_rtt_ms: Option<u64>) -> f64 {
        let Ok(guard) = self.inner.lock() else {
            return 0.0;
        };
        let now = Instant::now();
        match guard.entries.get(name) {
            Some(entry) => entry.score(now, guard.config.half_open_probe_timeout, fallback_rtt_ms),
            None => default_rtt_score(fallback_rtt_ms),
        }
    }

    /// Rank strictly runnable candidates (`Closed` or probe-ready `HalfOpen`) by descending score.
    /// Never adds any node outside `candidates` (strict anti-drift invariant).
    pub fn rank_runnable_candidates(
        &self,
        candidates: &[String],
        latency_cache: &HashMap<String, u64>,
    ) -> Vec<String> {
        let Ok(guard) = self.inner.lock() else {
            return candidates.to_vec();
        };
        let now = Instant::now();
        let probe_timeout = guard.config.half_open_probe_timeout;
        let mut scored: Vec<(f64, String)> = Vec::with_capacity(candidates.len());
        for name in candidates {
            let fallback = latency_cache.get(name).copied();
            let score = match guard.entries.get(name) {
                Some(e) => e.score(now, probe_timeout, fallback),
                None => default_rtt_score(fallback),
            };
            if score > 0.0 {
                scored.push((score, name.clone()));
            }
        }
        scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        scored.into_iter().map(|(_, n)| n).collect()
    }

    /// Reset all `Open` and busy `HalfOpen` circuits into probe-ready `HalfOpen` on sleep-wake / network change.
    pub fn reset_for_network_recovery(&self) -> usize {
        let Ok(mut guard) = self.inner.lock() else {
            return 0;
        };
        let mut reset = 0usize;
        for entry in guard.entries.values_mut() {
            if !matches!(entry.circuit, CircuitState::Closed) {
                entry.circuit = CircuitState::HalfOpen {
                    probe_in_flight: false,
                    probe_started_at: None,
                };
                entry.consecutive_failures = entry.consecutive_failures.min(1);
                reset += 1;
            }
        }
        reset
    }

    pub fn remove_node(&self, name: &str) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|mut g| g.entries.remove(name))
            .is_some()
    }

    pub fn tracked_count(&self) -> usize {
        self.inner.lock().map(|g| g.entries.len()).unwrap_or(0)
    }

    pub fn snapshot_all(&self) -> Vec<NodeHealthSnapshot> {
        let Ok(guard) = self.inner.lock() else {
            return Vec::new();
        };
        let now = Instant::now();
        let probe_timeout = guard.config.half_open_probe_timeout;
        let mut out: Vec<NodeHealthSnapshot> = guard
            .entries
            .iter()
            .map(|(name, e)| NodeHealthSnapshot {
                name: name.clone(),
                circuit_state: e.effective_state_kind(now),
                health_score: e.score(now, probe_timeout, None).round() as u32,
                ema_rtt_ms: e.ema_rtt_ms.map(|v| v.round() as u64),
                success_count: e.total_successes,
                failure_count: e.total_failures,
                consecutive_failures: e.consecutive_failures,
                failure_rate_bps: (e.failure_rate() * 10_000.0).round() as u32,
                cooldown_remaining_ms: e.cooldown_remaining_ms(now),
            })
            .collect();
        out.sort_by(|a, b| {
            b.health_score
                .cmp(&a.health_score)
                .then_with(|| a.name.cmp(&b.name))
        });
        out
    }
}

fn default_rtt_score(fallback_rtt_ms: Option<u64>) -> f64 {
    let rtt = fallback_rtt_ms
        .map(|v| v as f64)
        .unwrap_or(DEFAULT_FALLBACK_RTT_MS);
    (1000.0 / (1.0 + rtt / 100.0)).clamp(0.0, 1000.0)
}
