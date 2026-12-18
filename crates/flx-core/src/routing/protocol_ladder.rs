//! Adaptive anti-censorship protocol escalation ladder (`ProtocolLadder`).
//!
//! Automatically demotes across protocol tiers (`QuicHighThroughput` -> `StealthTcpUtls` ->
//! `CovertTunnel` -> `Fallback`) upon real failure signals (`QuicBlocked`, `DpiReset`,
//! `TlsHandshakeTimeout`, `ConsecutiveTimeout`), with anti-flap hysteresis, exponential backoff
//! cooldowns, probe-gated recovery back to the optimal tier, and strict `StrictHold` exit-pool
//! boundary enforcement (never escaping the user's explicit pool).

use std::sync::{Arc, Mutex as StdMutex};
use std::time::Instant;

use crate::config::OutboundNode;
use crate::routing::adaptive::AdaptiveNodeScorer;
use crate::routing::outbound_group_types::OutagePolicy;
use crate::routing::protocol_ladder_select::{
    ScopeLadderState, build_status_view, fail_closed_outcome, select_with_state,
};
pub use crate::routing::protocol_ladder_types::{
    DEFAULT_DEMOTE_THRESHOLD, DEFAULT_LADDER_BASE_COOLDOWN, DEFAULT_LADDER_MAX_COOLDOWN,
    DEFAULT_LADDER_MIN_DWELL, DEFAULT_LADDER_SCOPE, DEFAULT_QUIC_BLOCK_WEIGHT,
    DEFAULT_RECOVERY_PROBES, LadderConfig, LadderFailureSignal, LadderSelectionOutcome,
    LadderTierState, LadderTransition, MAX_LADDER_SCOPES, ProtocolLadderStatusView, ProtocolTier,
    ProtocolTierStatusView, classify_node_tier,
};
use crate::vec_map::VecMap;

#[derive(Debug)]
struct ProtocolLadderInner {
    config: LadderConfig,
    tick: u64,
    scopes: VecMap<String, ScopeLadderState>,
}

impl ProtocolLadderInner {
    fn scope_mut(&mut self, scope: &str) -> &mut ScopeLadderState {
        self.tick = self.tick.saturating_add(1);
        let tick = self.tick;
        let key = normalize_scope(scope);
        if !self.scopes.contains_key(key) {
            let cap = self.config.max_scopes.max(1);
            while self.scopes.len() >= cap {
                let Some(lru) = self
                    .scopes
                    .iter()
                    .min_by_key(|(_, s)| s.last_touched_tick)
                    .map(|(k, _)| k.clone())
                else {
                    break;
                };
                self.scopes.remove(&lru);
            }
            self.scopes
                .insert(key.to_string(), ScopeLadderState::new(tick));
        }
        let st = self.scopes.get_mut(key).expect("scope just inserted");
        st.last_touched_tick = tick;
        st
    }
}

fn normalize_scope(scope: &str) -> &str {
    let t = scope.trim();
    if t.is_empty() {
        DEFAULT_LADDER_SCOPE
    } else {
        t
    }
}

/// Bounded, thread-safe anti-censorship protocol escalation ladder.
#[derive(Debug, Clone)]
pub struct ProtocolLadder {
    inner: Arc<StdMutex<ProtocolLadderInner>>,
}

impl Default for ProtocolLadder {
    fn default() -> Self {
        Self::new()
    }
}

impl ProtocolLadder {
    pub fn new() -> Self {
        Self::with_config(LadderConfig::default())
    }

    pub fn with_config(config: LadderConfig) -> Self {
        Self {
            inner: Arc::new(StdMutex::new(ProtocolLadderInner {
                config: config.sanitized(),
                tick: 0,
                scopes: VecMap::new(),
            })),
        }
    }

    pub fn is_poisoned(&self) -> bool {
        self.inner.is_poisoned()
    }

    #[cfg(test)]
    pub(crate) fn poison_for_test(&self) {
        let inner = Arc::clone(&self.inner);
        let _ = std::thread::spawn(move || {
            let _g = inner.lock().unwrap();
            panic!("poison");
        })
        .join();
    }

    /// Record steady-state traffic success on `tier` (resets failure streak for anti-flap hysteresis).
    pub fn record_success(&self, scope: &str, tier: ProtocolTier) {
        self.record_success_at(scope, tier, Instant::now());
    }

    pub fn record_success_at(&self, scope: &str, tier: ProtocolTier, _now: Instant) {
        let Ok(mut g) = self.inner.lock() else { return };
        let st = g.scope_mut(scope);
        st.tiers[tier.index()].failure_streak = 0;
    }

    /// Record a real failure signal on `tier`, applying hysteresis and smooth tier demotion.
    pub fn record_signal(
        &self,
        scope: &str,
        tier: ProtocolTier,
        signal: LadderFailureSignal,
    ) -> LadderTransition {
        self.record_signal_at(scope, tier, signal, Instant::now())
    }

    #[inline(never)]
    pub fn record_signal_at(
        &self,
        scope: &str,
        tier: ProtocolTier,
        signal: LadderFailureSignal,
        now: Instant,
    ) -> LadderTransition {
        let Ok(mut g) = self.inner.lock() else {
            return LadderTransition::Poisoned;
        };
        let cfg = g.config;
        let st = g.scope_mut(scope);
        let weight = if signal == LadderFailureSignal::QuicBlocked
            && tier == ProtocolTier::QuicHighThroughput
        {
            cfg.quic_block_weight
        } else {
            1
        };
        let ts = &mut st.tiers[tier.index()];
        ts.failure_streak = ts.failure_streak.saturating_add(weight);
        ts.recovery_streak = 0;
        ts.probe_in_flight = false;
        ts.last_signal = Some(signal);

        if ts.failure_streak < cfg.demote_threshold {
            return LadderTransition::HeldByHysteresis {
                tier,
                failure_streak: ts.failure_streak,
                threshold: cfg.demote_threshold,
            };
        }

        ts.failure_streak = 0;
        ts.strike_count = ts.strike_count.saturating_add(1);
        let cd = cfg.compute_cooldown(ts.strike_count);
        ts.cooldown_until = Some(now + cd);

        let from = st.active_tier;
        let active_is_cooled = st.tiers[from.index()].is_in_cooldown(now);
        if tier != from && !active_is_cooled {
            return LadderTransition::HeldByCooldown {
                tier,
                cooldown_remaining_secs: cd.as_secs(),
            };
        }

        let next_start = from.next_lower().unwrap_or(ProtocolTier::Fallback);
        let (to, all_degraded) = match st.first_available_tier_from(next_start, now) {
            Some(next) => (next, false),
            None => match st.first_available_tier_from(ProtocolTier::QuicHighThroughput, now) {
                Some(any) => (any, false),
                None => (ProtocolTier::Fallback, true),
            },
        };
        st.active_tier = to;
        st.all_tiers_degraded = all_degraded;
        st.last_demotion_reason = Some(signal);
        st.last_transition_at = Some(now);
        st.demotions_count = st.demotions_count.saturating_add(1);
        if to != from {
            st.transitions_count = st.transitions_count.saturating_add(1);
        }

        LadderTransition::Demoted {
            from,
            to,
            signal,
            cooldown_secs: cd.as_secs(),
            all_tiers_degraded: all_degraded,
        }
    }

    /// Gate a single recovery probe for a previously cooled higher-priority tier after cooldown & dwell.
    pub fn try_begin_recovery_probe_at(
        &self,
        scope: &str,
        tier: ProtocolTier,
        now: Instant,
    ) -> bool {
        let Ok(mut g) = self.inner.lock() else {
            return false;
        };
        let min_dwell = g.config.min_dwell_time;
        let st = g.scope_mut(scope);
        if !st.dwell_elapsed(min_dwell, now) {
            return false;
        }
        let ts = &mut st.tiers[tier.index()];
        if ts.cooldown_until.is_none() || ts.is_in_cooldown(now) || ts.probe_in_flight {
            return false;
        }
        ts.probe_in_flight = true;
        true
    }

    /// Record the outcome of a recovery probe on `tier`; promotes back to optimal tier after hysteresis.
    #[inline(never)]
    pub fn record_recovery_probe_at(
        &self,
        scope: &str,
        tier: ProtocolTier,
        success: bool,
        now: Instant,
    ) -> LadderTransition {
        let Ok(mut g) = self.inner.lock() else {
            return LadderTransition::Poisoned;
        };
        let cfg = g.config;
        let st = g.scope_mut(scope);
        let dwell_ok = st.dwell_elapsed(cfg.min_dwell_time, now);
        let ts = &mut st.tiers[tier.index()];
        ts.probe_in_flight = false;

        if !success {
            ts.recovery_streak = 0;
            ts.strike_count = ts.strike_count.saturating_add(1);
            let cd = cfg.compute_cooldown(ts.strike_count);
            ts.cooldown_until = Some(now + cd);
            return LadderTransition::ProbeFailed {
                tier,
                cooldown_secs: cd.as_secs(),
            };
        }

        if ts.is_in_cooldown(now) {
            return LadderTransition::HeldByCooldown {
                tier,
                cooldown_remaining_secs: ts.cooldown_remaining_secs(now),
            };
        }

        ts.recovery_streak = ts.recovery_streak.saturating_add(1);
        if ts.recovery_streak < cfg.recovery_probes_required || !dwell_ok {
            return LadderTransition::ProbeProgress {
                tier,
                recovery_streak: ts.recovery_streak,
                required: cfg.recovery_probes_required,
            };
        }

        ts.cooldown_until = None;
        ts.strike_count = 0;
        ts.failure_streak = 0;
        ts.recovery_streak = 0;
        let from = st.active_tier;
        if tier < st.active_tier || st.all_tiers_degraded {
            st.active_tier = tier;
            st.all_tiers_degraded = false;
            st.last_transition_at = Some(now);
            st.recoveries_count = st.recoveries_count.saturating_add(1);
            st.transitions_count = st.transitions_count.saturating_add(1);
            if tier == st.preferred_tier {
                st.last_demotion_reason = None;
            }
        }
        LadderTransition::Recovered {
            from,
            to: st.active_tier,
        }
    }

    /// Select the best healthy outbound honoring active tier, cooldowns, and `StrictHold` pool boundary.
    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    pub fn select_outbound_at(
        &self,
        scope: &str,
        pool_node_ids: Option<&[String]>,
        outage_policy: OutagePolicy,
        available_nodes: &[OutboundNode],
        scorer: &AdaptiveNodeScorer,
        default_outbound: Option<&str>,
        now: Instant,
    ) -> LadderSelectionOutcome {
        let norm_scope = normalize_scope(scope).to_string();
        if self.is_poisoned() || scorer.is_poisoned() {
            return fail_closed_outcome(norm_scope, pool_node_ids, outage_policy);
        }
        let Ok(g) = self.inner.lock() else {
            return fail_closed_outcome(norm_scope, pool_node_ids, outage_policy);
        };
        let state = g
            .scopes
            .get(&norm_scope)
            .cloned()
            .unwrap_or_else(|| ScopeLadderState::new(0));
        drop(g);
        select_with_state(
            &norm_scope,
            &state,
            pool_node_ids,
            outage_policy,
            available_nodes,
            scorer,
            default_outbound,
            now,
        )
    }

    /// Build a complete read-only observability snapshot for `route.ladder_status`.
    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    pub fn status_snapshot_at(
        &self,
        scope: &str,
        pool_node_ids: Option<&[String]>,
        outage_policy: Option<OutagePolicy>,
        available_nodes: &[OutboundNode],
        scorer: &AdaptiveNodeScorer,
        default_outbound: Option<&str>,
        now: Instant,
    ) -> ProtocolLadderStatusView {
        let norm_scope = normalize_scope(scope).to_string();
        let state = self
            .inner
            .lock()
            .ok()
            .and_then(|g| g.scopes.get(&norm_scope).cloned())
            .unwrap_or_else(|| ScopeLadderState::new(0));
        build_status_view(
            norm_scope,
            &state,
            self.is_poisoned(),
            pool_node_ids,
            outage_policy,
            available_nodes,
            scorer,
            default_outbound,
            now,
        )
    }

    /// Gently refresh cooldown/backoff state after a network switch or sleep-wake roam so
    /// higher-priority tiers can be re-probed immediately on the new link.
    ///
    /// Strictly preserves `StrictHold` exit-pool boundaries (never alters group pools or policies).
    /// Returns the number of scopes whose backoff/degraded state was refreshed.
    pub fn soft_refresh_for_roam(&self, scope: Option<&str>) -> usize {
        let Ok(mut g) = self.inner.lock() else {
            return 0;
        };
        let target = scope.map(normalize_scope);
        let mut refreshed = 0usize;
        for (k, st) in &mut g.scopes {
            if target.is_none_or(|exp| k.as_str() == exp) && st.soft_refresh_for_roam() {
                refreshed += 1;
            }
        }
        refreshed
    }
}
