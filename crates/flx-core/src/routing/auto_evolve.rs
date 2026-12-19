//! Wave 89B Self-Evolving Routing Engine (`AutoEvolveRoutingEngine`).
//!
//! Pure-integer deterministic scoring (0 float/random jitter, bounded LRU capacity)
//! with three iron laws:
//! 1. **0 ms Human Explicit Rule Absolute Priority**
//! 2. **Seamless Failover + Cooldown Hysteresis + StrictHold** (never silently degrades to `direct`)
//! 3. **Full Observability + One-Click Reset + 0600 Persistence**

use std::sync::{Arc, Mutex as StdMutex};

use crate::config::RoutingMode;
use crate::routing::RouteQuery;
use crate::routing::auto_evolve_persist::{
    PersistedEvolveEntry, export_entries, restore_entries, sanitize_evolve_target,
};
use crate::routing::auto_evolve_select::{
    collect_top_preferences, ensure_target_entry, evaluate_healthy_switch, no_evolve_decision,
    pick_failover_candidate, sync_entry_from_exit, update_exit_stats,
};
use crate::routing::auto_evolve_types::{
    TargetEntry, is_valid_proxy_candidate, validate_exit_name,
};
use crate::routing::engine::RoutingEngine;
use crate::routing::node_policy::MatchedLayer;
use crate::routing::protocol_ladder_types::ProtocolTier;
use crate::safety::GuardrailError;
use crate::vec_map::VecMap;

pub use crate::routing::auto_evolve_persist::{
    load_auto_evolve_with_recovery, save_auto_evolve_atomic,
};
pub use crate::routing::auto_evolve_types::{
    AutoEvolveCandidate, AutoEvolveConfig, AutoEvolveObservation, AutoEvolveObserveOutcome,
    AutoEvolvePreferenceView, AutoEvolveRouteDecision, AutoEvolveStatusView,
    DEFAULT_EVOLVE_BASE_COOLDOWN_MS, DEFAULT_EVOLVE_HYSTERESIS_MARGIN,
    DEFAULT_EVOLVE_LOSS_FAILOVER_BPS, DEFAULT_EVOLVE_MAX_COOLDOWN_MS, DEFAULT_EVOLVE_RST_THRESHOLD,
    DEFAULT_EVOLVE_SWITCH_COOLDOWN_MS, MAX_AUTO_EVOLVE_EXITS_PER_TARGET, MAX_AUTO_EVOLVE_LOSS_BPS,
    MAX_AUTO_EVOLVE_RST_COUNT, MAX_AUTO_EVOLVE_TARGETS, MAX_AUTO_EVOLVE_TTFB_MS,
    compute_auto_evolve_score, parse_protocol_tier,
};

/// Normalize and validate an auto-evolve target (canonical domain or `app:<name>`).
pub fn normalize_evolve_target(raw: &str) -> Result<String, GuardrailError> {
    sanitize_evolve_target(raw)
}

#[derive(Debug)]
struct AutoEvolveInner {
    config: AutoEvolveConfig,
    tick: u64,
    total_observations: u64,
    total_switches: u64,
    total_failovers: u64,
    entries: VecMap<String, TargetEntry>,
}

/// Thread-safe, bounded LRU self-evolving routing engine.
#[derive(Debug, Clone)]
pub struct AutoEvolveRoutingEngine {
    inner: Arc<StdMutex<AutoEvolveInner>>,
}

impl Default for AutoEvolveRoutingEngine {
    fn default() -> Self {
        Self::new(AutoEvolveConfig::default())
    }
}

impl AutoEvolveRoutingEngine {
    pub fn new(config: AutoEvolveConfig) -> Self {
        Self {
            inner: Arc::new(StdMutex::new(AutoEvolveInner {
                config: config.sanitized(),
                tick: 0,
                total_observations: 0,
                total_switches: 0,
                total_failovers: 0,
                entries: VecMap::new(),
            })),
        }
    }

    pub fn config(&self) -> AutoEvolveConfig {
        self.inner
            .lock()
            .map(|g| g.config)
            .unwrap_or_else(|_| AutoEvolveConfig::default())
    }

    pub fn set_enabled(&self, enabled: bool) {
        if let Ok(mut g) = self.inner.lock() {
            g.config.enabled = enabled;
        }
    }

    /// Record a real data-plane observation (`ttfb_ms >= 1`, `loss_bps`, `rst_count`, `dpi_intercepted`)
    /// and immediately select the optimal exit or execute seamless anti-censorship failover.
    #[inline(never)]
    pub fn observe(
        &self,
        obs: &AutoEvolveObservation,
        candidates: &[AutoEvolveCandidate],
    ) -> Result<AutoEvolveObserveOutcome, GuardrailError> {
        if obs.ttfb_ms == 0 || obs.ttfb_ms > MAX_AUTO_EVOLVE_TTFB_MS {
            return Err(GuardrailError::invalid_argument(
                "ttfb_ms",
                "ttfb_ms must be a real positive measurement in 1..=60000 (0ms fake values rejected)",
            ));
        }
        if obs.loss_bps > MAX_AUTO_EVOLVE_LOSS_BPS {
            return Err(GuardrailError::invalid_argument(
                "loss_bps",
                "loss_bps must be in 0..=10000",
            ));
        }
        if obs.rst_count > MAX_AUTO_EVOLVE_RST_COUNT {
            return Err(GuardrailError::invalid_argument(
                "rst_count",
                "rst_count exceeds limit 10000",
            ));
        }
        let target = sanitize_evolve_target(&obs.target)?;
        let Ok(mut g) = self.inner.lock() else {
            return Err(GuardrailError::invalid_argument(
                "auto_evolve",
                "auto-evolve state lock poisoned",
            ));
        };
        let cfg = g.config;
        let exit_name = validate_exit_name(&obs.exit_name, cfg.strict_hold)?;

        g.tick = g.tick.saturating_add(1);
        g.total_observations = g.total_observations.saturating_add(1);
        let tick = g.tick;

        let entry = ensure_target_entry(
            &mut g.entries,
            &target,
            &exit_name,
            obs,
            cfg.max_targets,
            tick,
        );

        let (severe_failure, severe_rst, severe_dpi, cooldown_until_ms, obs_tier) =
            update_exit_stats(entry, &exit_name, obs, &cfg);

        let prev_exit = entry.best_exit.clone();
        let prev_tier = entry.ladder_tier;
        let mut switched = false;
        let mut failover_triggered = false;
        let mut strict_hold_exhausted = false;
        let mut escalated_tier = false;

        if severe_failure && entry.best_exit == exit_name {
            failover_triggered = true;
            let desired_tier = obs_tier.next_lower().unwrap_or(ProtocolTier::Fallback);
            if let Some((nx, nt, ns, nttfb, nloss, nrst, ndpi)) = pick_failover_candidate(
                &entry.exits,
                candidates,
                &exit_name,
                desired_tier,
                obs.now_ms,
                cfg.strict_hold,
            ) {
                entry.best_exit = nx;
                entry.ladder_tier = nt;
                entry.score = ns;
                entry.ttfb_ms = nttfb;
                entry.loss_bps = nloss;
                entry.rst_count = nrst;
                entry.dpi_hits = ndpi;
                entry.strict_hold_active = false;
                entry.switch_count = entry.switch_count.saturating_add(1);
                entry.failover_count = entry.failover_count.saturating_add(1);
                entry.last_switch_ms = obs.now_ms;
                entry.reason = if severe_dpi {
                    "failover_dpi_intercepted"
                } else if severe_rst {
                    "failover_consecutive_rst"
                } else {
                    "failover_high_loss"
                }
                .to_string();
                switched = entry.best_exit != prev_exit;
                escalated_tier = nt > prev_tier;
            } else {
                strict_hold_exhausted = true;
                entry.strict_hold_active = true;
                entry.failover_count = entry.failover_count.saturating_add(1);
                entry.ladder_tier = desired_tier;
                escalated_tier = desired_tier > prev_tier;
                sync_entry_from_exit(entry, &exit_name);
                entry.reason = "strict_hold_no_healthy_exit".to_string();
            }
        } else {
            switched = evaluate_healthy_switch(entry, &exit_name, obs.now_ms, severe_failure, &cfg);
        }

        let outcome = AutoEvolveObserveOutcome {
            target,
            observed_exit: exit_name,
            best_exit: entry.best_exit.clone(),
            previous_exit: switched.then_some(prev_exit),
            switched,
            failover_triggered,
            strict_hold_exhausted,
            escaped_to_direct: false,
            ladder_tier: entry.ladder_tier,
            escalated_tier,
            score: entry.score,
            ttfb_ms: entry.ttfb_ms,
            loss_bps: entry.loss_bps,
            rst_count: entry.rst_count,
            sample_count: entry.sample_count,
            cooldown_until_ms,
            reason: entry.reason.clone(),
            updated_at: entry.updated_at,
        };
        if switched {
            g.total_switches = g.total_switches.saturating_add(1);
        }
        if failover_triggered {
            g.total_failovers = g.total_failovers.saturating_add(1);
        }
        Ok(outcome)
    }

    /// Iron Law #1 (0 ms Human Explicit Rule Absolute Priority).
    #[inline(never)]
    pub fn resolve_with_human_priority(
        &self,
        engine: &RoutingEngine,
        mode: RoutingMode,
        primary_outbound: &str,
        query: &RouteQuery,
        available_proxy_exits: &[String],
    ) -> AutoEvolveRouteDecision {
        let base = engine.resolve(mode, primary_outbound, query);
        let human_explicit = base.matched_layer != MatchedLayer::GlobalDefault
            || mode == RoutingMode::Direct
            || base.matched_rule.starts_with("builtin:")
            || base.outbound.eq_ignore_ascii_case("direct")
            || base.outbound.eq_ignore_ascii_case("reject")
            || base.outbound.eq_ignore_ascii_case("block");

        if human_explicit {
            return no_evolve_decision(base, true, "human_explicit_rule_priority");
        }
        let Ok(g) = self.inner.lock() else {
            return no_evolve_decision(base, false, "auto_evolve_unavailable");
        };
        if !g.config.enabled {
            return no_evolve_decision(base, false, "auto_evolve_disabled");
        }
        let d_key = query
            .domain
            .as_deref()
            .and_then(|d| sanitize_evolve_target(d).ok());
        let a_key = query
            .app_name
            .as_deref()
            .and_then(|a| sanitize_evolve_target(&format!("app:{a}")).ok());
        let matched = d_key
            .as_deref()
            .and_then(|k| g.entries.get(k).map(|e| (k, e)))
            .or_else(|| {
                a_key
                    .as_deref()
                    .and_then(|k| g.entries.get(k).map(|e| (k, e)))
            });

        if let Some((key, entry)) = matched
            && is_valid_proxy_candidate(&entry.best_exit, g.config.strict_hold)
            && (available_proxy_exits.is_empty()
                || available_proxy_exits.iter().any(|n| n == &entry.best_exit))
        {
            return AutoEvolveRouteDecision {
                outbound: entry.best_exit.clone(),
                base_decision: base,
                evolve_applied: true,
                yielded_to_human_rule: false,
                evolved_target: Some(key.to_string()),
                ladder_tier: Some(entry.ladder_tier),
                score: Some(entry.score),
                reason: "auto_evolve_preference",
            };
        }
        no_evolve_decision(base, false, "no_evolved_preference")
    }

    /// Return full observability snapshot sorted deterministically (Top preferences).
    #[inline(never)]
    pub fn status_snapshot(&self, top_limit: usize) -> AutoEvolveStatusView {
        let Ok(g) = self.inner.lock() else {
            return AutoEvolveStatusView {
                enabled: false,
                strict_hold: true,
                max_targets: MAX_AUTO_EVOLVE_TARGETS,
                entry_count: 0,
                total_observations: 0,
                total_switches: 0,
                total_failovers: 0,
                preferences: Vec::new(),
            };
        };
        let prefs = collect_top_preferences(&g.entries, top_limit);
        AutoEvolveStatusView {
            enabled: g.config.enabled,
            strict_hold: g.config.strict_hold,
            max_targets: g.config.max_targets,
            entry_count: g.entries.len(),
            total_observations: g.total_observations,
            total_switches: g.total_switches,
            total_failovers: g.total_failovers,
            preferences: prefs,
        }
    }

    /// One-click reset: clear a single normalized target or all targets atomically.
    #[inline(never)]
    pub fn reset(&self, target: Option<&str>) -> Result<(usize, usize), GuardrailError> {
        let normalized = match target {
            Some(raw) => Some(sanitize_evolve_target(raw)?),
            None => None,
        };
        let Ok(mut g) = self.inner.lock() else {
            return Err(GuardrailError::invalid_argument(
                "auto_evolve",
                "auto-evolve state lock poisoned",
            ));
        };
        let cleared = match normalized {
            Some(ref key) => usize::from(g.entries.remove(key).is_some()),
            None => {
                let n = g.entries.len();
                g.entries.clear();
                n
            }
        };
        Ok((cleared, g.entries.len()))
    }

    pub(crate) fn export_persisted(&self) -> (bool, Vec<PersistedEvolveEntry>) {
        let Ok(g) = self.inner.lock() else {
            return (true, Vec::new());
        };
        (g.config.enabled, export_entries(&g.entries))
    }

    pub(crate) fn restore_persisted(&self, enabled: bool, entries: Vec<PersistedEvolveEntry>) {
        let Ok(mut g) = self.inner.lock() else { return };
        g.config.enabled = enabled;
        let cap = g.config.max_targets;
        let inner = &mut *g;
        restore_entries(&mut inner.entries, &mut inner.tick, cap, entries);
    }
}
