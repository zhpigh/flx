//! Bounded, thread-safe self-evolving node scorer & circuit breaker (`AdaptiveNodeScorer`).
//!
//! Combines deterministic EWMA RTT, EWMA latency jitter (`ema_jitter_ms`), decayed recent failure
//! rate, exponential consecutive failure penalties, cooldown decay recovery, anti-oscillation
//! hysteresis, and automatic exemption/demotion of `is_info_placeholder_node` banners.

use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Instant;

use crate::config::{OutboundNode, is_info_placeholder_name, is_info_placeholder_node};
pub use crate::routing::adaptive_region::{
    AdaptiveScorerConfig, CircuitState, CircuitStateKind, NodeHealthSnapshot,
};
use crate::routing::adaptive_score::{
    DEFAULT_HYSTERESIS_MARGIN, DEFAULT_JITTER_ALPHA, DEFAULT_JITTER_WEIGHT, NodeScoreEntry,
    apply_hysteresis, default_rtt_score, finite_clamp, select_last_resort_candidate,
};
use crate::routing::auto_quarantine::{
    AutoQuarantineConfig, MultiSubscriptionHealthSummary, QuarantineReason,
    summarize_subscription_health_at,
};

/// Hard upper bound on tracked outbound entries in memory (anti-OOM / anti-slow-leak).
pub const MAX_ADAPTIVE_TRACKED_NODES: usize = 512;

/// Maximum in-region failover hops attempted per `auto:*` request in `MixedInbound`.
pub const MAX_AUTO_FAILOVER_HOPS: usize = 3;

#[derive(Debug)]
struct AdaptiveScorerInner {
    config: AdaptiveScorerConfig,
    quarantine: AutoQuarantineConfig,
    jitter_alpha: f64,
    jitter_weight: f64,
    hysteresis_margin: f64,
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
                let lru = self.entries.iter().min_by_key(|(_, e)| e.last_touched_tick);
                let Some(lru) = lru.map(|(k, _)| k.clone()) else {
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

    fn score_entry(&self, name: &str, now: Instant, fallback_rtt_ms: Option<u64>) -> (f64, bool) {
        if is_info_placeholder_name(name) {
            return (0.0, false);
        }
        match self.entries.get(name) {
            Some(entry) => {
                let s = entry.score(
                    now,
                    self.config.half_open_probe_timeout,
                    self.config.base_cooldown,
                    self.jitter_weight,
                    fallback_rtt_ms,
                );
                let closed = entry.effective_state_kind(now) == CircuitStateKind::Closed;
                (s, closed)
            }
            None => (default_rtt_score(name, fallback_rtt_ms), true),
        }
    }
}

/// Thread-safe, bounded adaptive node scorer & circuit breaker shared across routing,
/// `MixedInbound`, and `heal.run`.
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

    pub fn with_config(mut config: AdaptiveScorerConfig) -> Self {
        config.ema_alpha = finite_clamp(config.ema_alpha, 0.05, 0.95, 0.30);
        Self {
            inner: Arc::new(StdMutex::new(AdaptiveScorerInner {
                config,
                quarantine: AutoQuarantineConfig::default(),
                jitter_alpha: DEFAULT_JITTER_ALPHA,
                jitter_weight: DEFAULT_JITTER_WEIGHT,
                hysteresis_margin: DEFAULT_HYSTERESIS_MARGIN,
                tick: 0,
                entries: HashMap::new(),
            })),
        }
    }

    /// Configure automatic bad-node quarantine thresholds & backoff cooldowns.
    pub fn with_quarantine_config(self, cfg: AutoQuarantineConfig) -> Self {
        if let Ok(mut guard) = self.inner.lock() {
            guard.quarantine = cfg.sanitized();
        }
        self
    }

    /// Tune anti-oscillation hysteresis margin (e.g. `0.15` requires >= 15% score lead to switch).
    pub fn with_hysteresis_margin(self, margin: f64) -> Self {
        if let Ok(mut guard) = self.inner.lock() {
            guard.hysteresis_margin = finite_clamp(margin, 0.0, 2.0, DEFAULT_HYSTERESIS_MARGIN);
        }
        self
    }

    /// Tune EWMA jitter penalty multiplier applied onto `ema_jitter_ms`.
    pub fn with_jitter_weight(self, weight: f64) -> Self {
        if let Ok(mut guard) = self.inner.lock() {
            guard.jitter_weight = finite_clamp(weight, 0.0, 10.0, DEFAULT_JITTER_WEIGHT);
        }
        self
    }

    pub fn record_success(&self, name: &str, rtt_ms: u64) {
        self.record_success_at(name, rtt_ms, Instant::now());
    }

    pub fn record_success_at(&self, name: &str, rtt_ms: u64, now: Instant) {
        if is_info_placeholder_name(name) {
            return;
        }
        let Ok(mut g) = self.inner.lock() else { return };
        let alpha = finite_clamp(g.config.ema_alpha, 0.05, 0.95, 0.30);
        let jitter_alpha = finite_clamp(g.jitter_alpha, 0.05, 0.95, DEFAULT_JITTER_ALPHA);
        let q_cfg = g.quarantine;
        g.touch_or_insert(name)
            .record_success(rtt_ms, alpha, jitter_alpha, now, &q_cfg);
    }

    /// Record a dial/probe failure; trips the circuit to `Open(cooldown)` at `failure_threshold`.
    pub fn record_failure(&self, name: &str) {
        self.record_failure_at(name, Instant::now());
    }

    pub fn record_failure_at(&self, name: &str, now: Instant) {
        if is_info_placeholder_name(name) {
            return;
        }
        let Ok(mut g) = self.inner.lock() else { return };
        let threshold = g.config.failure_threshold.max(1);
        let base_cd = g.config.base_cooldown;
        let max_cd = g.config.max_cooldown.max(base_cd);
        let q_cfg = g.quarantine;
        g.touch_or_insert(name)
            .record_failure(now, threshold, base_cd, max_cd, &q_cfg);
    }

    pub fn is_quarantined_at(&self, name: &str, now: Instant) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.entries.get(name).map(|e| e.is_quarantined(now)))
            .unwrap_or(false)
    }

    pub fn quarantine_reason(&self, name: &str) -> Option<QuarantineReason> {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.entries.get(name).and_then(|e| e.quarantine_reason))
    }

    pub fn summarize_subscription_health(
        &self,
        nodes: &[OutboundNode],
    ) -> MultiSubscriptionHealthSummary {
        summarize_subscription_health_at(self, nodes, Instant::now())
    }

    /// Acquire permission to dial `name`: `true` for `Closed` or a SINGLE probe once `Open` expires.
    pub fn try_begin_attempt(&self, name: &str) -> bool {
        self.try_begin_attempt_at(name, Instant::now())
    }

    pub fn try_begin_attempt_at(&self, name: &str, now: Instant) -> bool {
        if is_info_placeholder_name(name) {
            return false;
        }
        let Ok(mut guard) = self.inner.lock() else {
            return true;
        };
        let probe_timeout = guard.config.half_open_probe_timeout;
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
        self.circuit_state_at(name, Instant::now())
    }

    pub fn circuit_state_at(&self, name: &str, now: Instant) -> CircuitStateKind {
        let Ok(guard) = self.inner.lock() else {
            return CircuitStateKind::Closed;
        };
        guard
            .entries
            .get(name)
            .map(|e| e.effective_state_kind(now))
            .unwrap_or(CircuitStateKind::Closed)
    }

    pub fn composite_score(&self, name: &str, fallback_rtt_ms: Option<u64>) -> f64 {
        self.composite_score_at(name, fallback_rtt_ms, Instant::now())
    }

    pub fn composite_score_at(
        &self,
        name: &str,
        fallback_rtt_ms: Option<u64>,
        now: Instant,
    ) -> f64 {
        let Ok(guard) = self.inner.lock() else {
            return 0.0;
        };
        guard.score_entry(name, now, fallback_rtt_ms).0
    }

    /// Rank strictly runnable candidates (`Closed` or probe-ready `HalfOpen`) by descending score.
    /// Automatically excludes airport info placeholders and never adds any node outside `candidates`.
    pub fn rank_runnable_candidates(
        &self,
        candidates: &[String],
        latency_cache: &HashMap<String, u64>,
    ) -> Vec<String> {
        self.select_with_hysteresis_at(candidates, None, latency_cache, Instant::now())
    }

    /// Rank runnable candidates with anti-oscillation hysteresis around `current_incumbent`.
    pub fn select_with_hysteresis(
        &self,
        candidates: &[String],
        current_incumbent: Option<&str>,
        latency_cache: &HashMap<String, u64>,
    ) -> Vec<String> {
        self.select_with_hysteresis_at(candidates, current_incumbent, latency_cache, Instant::now())
    }

    pub fn select_with_hysteresis_at(
        &self,
        candidates: &[String],
        current_incumbent: Option<&str>,
        latency_cache: &HashMap<String, u64>,
        now: Instant,
    ) -> Vec<String> {
        let Ok(mut guard) = self.inner.lock() else {
            return candidates
                .iter()
                .filter(|n| !is_info_placeholder_name(n))
                .cloned()
                .collect();
        };
        let mut scored: Vec<(f64, bool, String)> = Vec::with_capacity(candidates.len());
        for name in candidates {
            let fallback = latency_cache.get(name).copied();
            let (score, is_closed) = guard.score_entry(name, now, fallback);
            if score > 0.0 {
                scored.push((score, is_closed, name.clone()));
            }
        }
        if scored.is_empty() {
            return select_last_resort_candidate(
                &mut guard.entries,
                candidates,
                latency_cache,
                now,
            )
            .into_iter()
            .collect();
        }
        scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.2.cmp(&b.2)));
        apply_hysteresis(scored, current_incumbent, guard.hysteresis_margin)
    }

    /// Node-aware ranking that naturally exempts/demotes `is_info_placeholder_node` entries
    /// (both loopback/unspecified servers and airport banner names) before applying hysteresis.
    pub fn rank_outbound_nodes(
        &self,
        nodes: &[OutboundNode],
        current_incumbent: Option<&str>,
        latency_cache: &HashMap<String, u64>,
    ) -> Vec<String> {
        let names: Vec<String> = nodes
            .iter()
            .filter(|n| !is_info_placeholder_node(n))
            .map(|n| n.name.clone())
            .collect();
        self.select_with_hysteresis(&names, current_incumbent, latency_cache)
    }

    /// Reset all `Open` and busy `HalfOpen` circuits into probe-ready `HalfOpen` on sleep-wake / network change.
    pub fn reset_for_network_recovery(&self) -> usize {
        let Ok(mut guard) = self.inner.lock() else {
            return 0;
        };
        let mut reset = 0usize;
        for entry in guard.entries.values_mut() {
            if !matches!(entry.circuit, CircuitState::Closed)
                || entry.quarantined_until.is_some()
                || entry.quarantine_reason.is_some()
                || entry.quarantine_strikes > 0
            {
                entry.circuit = CircuitState::HalfOpen {
                    probe_in_flight: false,
                    probe_started_at: None,
                };
                entry.quarantined_until = None;
                entry.quarantine_reason = None;
                entry.quarantine_strikes = 0;
                entry.ema_jitter_ms = 0.0;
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
        let (probe_t, base_cd, jw) = (
            guard.config.half_open_probe_timeout,
            guard.config.base_cooldown,
            guard.jitter_weight,
        );
        let mut out: Vec<NodeHealthSnapshot> = guard
            .entries
            .iter()
            .map(|(name, e)| e.to_snapshot(name, now, probe_t, base_cd, jw))
            .collect();
        out.sort_by(|a, b| {
            b.health_score
                .cmp(&a.health_score)
                .then_with(|| a.name.cmp(&b.name))
        });
        out
    }
}
