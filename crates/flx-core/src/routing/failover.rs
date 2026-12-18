//! Bounded EWMA dead-node auto-failover engine with anti-flap hysteresis and strict
//! `StrictHold` exit-pool boundary enforcement (`EwmaAutoFailoverEngine`).

#[path = "failover_types.rs"]
mod types;

use std::sync::{Arc, Mutex as StdMutex};

use crate::routing::adaptive::CircuitStateKind;
use crate::safety::GuardrailError;
use crate::vec_map::VecMap;

pub use types::{
    DEFAULT_FAILOVER_COOLDOWN_MS, DEFAULT_FAILOVER_FAILURE_THRESHOLD, DEFAULT_FAILOVER_GROUP,
    FailoverConfig, FailoverEvalInput, FailoverEvalOutcome, FailoverNodeMetric, FailoverStatusView,
    FailoverSwitchRecord, GroupFailoverStatusView, MAX_FAILOVER_COOLDOWN_MS,
    MAX_FAILOVER_FAILURE_THRESHOLD, MAX_FAILOVER_GROUPS, MIN_FAILOVER_COOLDOWN_MS,
    MIN_FAILOVER_FAILURE_THRESHOLD,
};
use types::{
    is_dialable_node_name, no_switch_outcome, pick_lowest_ewma_candidate, pool_has_real_proxy_node,
};

#[derive(Debug, Clone)]
struct GroupFailoverState {
    active_outbound: Option<String>,
    total_switches: u64,
    suppressed_flaps: u64,
    pool_exhausted_count: u64,
    last_switch_at_ms: Option<u64>,
    last_switch: Option<FailoverSwitchRecord>,
    last_reason: Option<String>,
    strict_hold: bool,
    last_touched_tick: u64,
}

impl GroupFailoverState {
    fn new(tick: u64) -> Self {
        Self {
            active_outbound: None,
            total_switches: 0,
            suppressed_flaps: 0,
            pool_exhausted_count: 0,
            last_switch_at_ms: None,
            last_switch: None,
            last_reason: None,
            strict_hold: false,
            last_touched_tick: tick,
        }
    }

    fn to_view(&self, group: &str) -> GroupFailoverStatusView {
        GroupFailoverStatusView {
            group: group.to_string(),
            active_outbound: self.active_outbound.clone(),
            total_switches: self.total_switches,
            suppressed_flaps: self.suppressed_flaps,
            pool_exhausted_count: self.pool_exhausted_count,
            last_switch_at_ms: self.last_switch_at_ms,
            last_switch: self.last_switch.clone(),
            last_reason: self.last_reason.clone(),
            strict_hold: self.strict_hold,
        }
    }
}

#[derive(Debug)]
struct FailoverInner {
    config: FailoverConfig,
    tick: u64,
    groups: VecMap<String, GroupFailoverState>,
}

impl FailoverInner {
    fn group_mut(&mut self, group: &str) -> &mut GroupFailoverState {
        self.tick = self.tick.saturating_add(1);
        let tick = self.tick;
        let key = normalize_group(group);
        if !self.groups.contains_key(key) {
            while self.groups.len() >= MAX_FAILOVER_GROUPS {
                let Some(lru) = self
                    .groups
                    .iter()
                    .min_by_key(|(_, st)| st.last_touched_tick)
                    .map(|(k, _)| k.clone())
                else {
                    break;
                };
                self.groups.remove(&lru);
            }
            self.groups
                .insert(key.to_string(), GroupFailoverState::new(tick));
        }
        let st = self.groups.get_mut(key).expect("group just inserted");
        st.last_touched_tick = tick;
        st
    }
}

fn normalize_group(group: &str) -> &str {
    let t = group.trim();
    if t.is_empty() {
        DEFAULT_FAILOVER_GROUP
    } else {
        t
    }
}

/// Thread-safe, bounded EWMA auto-failover state machine for policy groups & default exit.
#[derive(Debug, Clone)]
pub struct EwmaAutoFailoverEngine {
    inner: Arc<StdMutex<FailoverInner>>,
}

impl Default for EwmaAutoFailoverEngine {
    fn default() -> Self {
        Self::new(FailoverConfig::default())
    }
}

impl EwmaAutoFailoverEngine {
    pub fn new(config: FailoverConfig) -> Self {
        Self {
            inner: Arc::new(StdMutex::new(FailoverInner {
                config: config.sanitized(),
                tick: 0,
                groups: VecMap::new(),
            })),
        }
    }

    pub fn config(&self) -> FailoverConfig {
        self.inner
            .lock()
            .map(|g| g.config)
            .unwrap_or_else(|_| FailoverConfig::default())
    }

    pub fn set_config(&self, config: FailoverConfig) -> Result<FailoverConfig, GuardrailError> {
        let valid = FailoverConfig::validate(config.failure_threshold, config.cooldown_ms)?;
        if let Ok(mut g) = self.inner.lock() {
            g.config = valid;
        }
        Ok(valid)
    }

    pub fn group_active_outbound(&self, group: &str) -> Option<String> {
        let key = normalize_group(group);
        self.inner
            .lock()
            .ok()?
            .groups
            .get(key)?
            .active_outbound
            .clone()
    }

    pub fn has_group(&self, group: &str) -> bool {
        let key = normalize_group(group);
        self.inner.lock().is_ok_and(|g| g.groups.contains_key(key))
    }

    /// Side-effect-free evaluation preview: determines whether `current_outbound` should fail over
    /// to the lowest-EWMA dialable healthy candidate strictly within `pool_node_ids`, without
    /// mutating tracked group state or persistent `config` (any `config_override` applies ONLY to
    /// this single evaluation).
    #[inline(never)]
    pub fn preview_evaluate(&self, input: &FailoverEvalInput<'_>) -> FailoverEvalOutcome {
        let group = normalize_group(input.group).to_string();
        let Ok(guard) = self.inner.lock() else {
            return no_switch_outcome(
                (&group, input.current_outbound),
                FailoverConfig::default(),
                (false, input.strict_hold, false),
                (0, 0),
                None,
                "failover_lock_poisoned",
            );
        };

        let cfg = input
            .config_override
            .map(FailoverConfig::sanitized)
            .unwrap_or(guard.config);
        let default_st = GroupFailoverState::new(0);
        let st = guard.groups.get(&group).unwrap_or(&default_st);

        let current = input.current_outbound;
        let counts = (st.total_switches, st.suppressed_flaps);
        if input.scorer.is_poisoned() {
            return no_switch_outcome(
                (&group, current),
                cfg,
                (false, input.strict_hold, false),
                counts,
                st.last_switch.clone(),
                "scorer_poisoned",
            );
        }

        let tracked_failures = input
            .metrics
            .get(current)
            .map_or(0, |m| m.consecutive_failures);
        let eff_failures = input.consecutive_failures.unwrap_or(tracked_failures);
        let pool_has_real = pool_has_real_proxy_node(input.pool_node_ids, input.available_nodes);
        let current_unhealthy = input.metrics.get(current).is_some_and(|m| !m.healthy)
            || input.scorer.is_quarantined_at(current, input.now_instant)
            || input.scorer.circuit_state_at(current, input.now_instant) == CircuitStateKind::Open
            || !is_dialable_node_name(current, input.available_nodes, pool_has_real);
        let needs_failover = eff_failures >= cfg.failure_threshold
            || (input.consecutive_failures.is_none() && current_unhealthy);

        if !needs_failover {
            return no_switch_outcome(
                (&group, current),
                cfg,
                (false, input.strict_hold, false),
                counts,
                st.last_switch.clone(),
                "healthy_below_threshold",
            );
        }

        if let Some(last_ms) = st.last_switch_at_ms
            && input.now_ms.saturating_sub(last_ms) < cfg.cooldown_ms
        {
            return no_switch_outcome(
                (&group, current),
                cfg,
                (true, input.strict_hold, false),
                counts,
                st.last_switch.clone(),
                "suppressed_by_cooldown",
            );
        }

        let best = pick_lowest_ewma_candidate(
            current,
            input.pool_node_ids,
            input.available_nodes,
            input.metrics,
            input.scorer,
            cfg.failure_threshold,
            input.now_instant,
        );

        let Some((best_name, best_ewma_ms)) = best else {
            return no_switch_outcome(
                (&group, current),
                cfg,
                (false, input.strict_hold, true),
                counts,
                st.last_switch.clone(),
                "pool_exhausted",
            );
        };

        let record = FailoverSwitchRecord {
            from_node: current.to_string(),
            to_node: best_name.clone(),
            reason: "ewma_failover".to_string(),
            switched_at_ms: input.now_ms,
            candidate_ewma_ms: best_ewma_ms,
        };
        FailoverEvalOutcome {
            group,
            switched: true,
            previous_outbound: current.to_string(),
            selected_outbound: best_name,
            suppressed_by_cooldown: false,
            strict_hold_preserved: input.strict_hold,
            pool_exhausted: false,
            reason: "ewma_failover".to_string(),
            selected_ewma_ms: best_ewma_ms,
            total_switches: st.total_switches,
            suppressed_flaps: st.suppressed_flaps,
            failure_threshold: cfg.failure_threshold,
            cooldown_ms: cfg.cooldown_ms,
            last_switch: Some(record),
        }
    }

    /// Commit a previously previewed failover outcome to bounded group state after control-plane
    /// authorization succeeds. Never modifies persistent `config`.
    #[inline(never)]
    pub fn commit_evaluation(&self, preview: &FailoverEvalOutcome) -> FailoverEvalOutcome {
        let Ok(mut guard) = self.inner.lock() else {
            return preview.clone();
        };
        let st = guard.group_mut(&preview.group);
        st.strict_hold = preview.strict_hold_preserved;
        if st.active_outbound.is_none() && !preview.previous_outbound.is_empty() {
            st.active_outbound = Some(preview.previous_outbound.clone());
        }
        if preview.switched {
            st.active_outbound = Some(preview.selected_outbound.clone());
            st.total_switches = st.total_switches.saturating_add(1);
            if let Some(ref record) = preview.last_switch {
                st.last_switch_at_ms = Some(record.switched_at_ms);
                st.last_switch = Some(record.clone());
            }
        } else if preview.suppressed_by_cooldown {
            st.suppressed_flaps = st.suppressed_flaps.saturating_add(1);
        } else if preview.pool_exhausted {
            st.pool_exhausted_count = st.pool_exhausted_count.saturating_add(1);
        }
        st.last_reason = Some(preview.reason.clone());

        let mut committed = preview.clone();
        committed.total_switches = st.total_switches;
        committed.suppressed_flaps = st.suppressed_flaps;
        committed.last_switch = st.last_switch.clone();
        committed
    }

    /// Evaluate and immediately commit `current_outbound` failover state (for direct callers).
    /// Persistent `config` is never overwritten by `input.config_override`.
    #[inline(never)]
    pub fn evaluate(&self, input: &FailoverEvalInput<'_>) -> FailoverEvalOutcome {
        let preview = self.preview_evaluate(input);
        if preview.reason == "failover_lock_poisoned" {
            return preview;
        }
        self.commit_evaluation(&preview)
    }

    /// Read-only status snapshot across all tracked groups (or a single group).
    pub fn status_snapshot(&self, group_filter: Option<&str>) -> FailoverStatusView {
        let Ok(guard) = self.inner.lock() else {
            return FailoverStatusView {
                config: FailoverConfig::default(),
                total_switches: 0,
                suppressed_flaps: 0,
                pool_exhausted_count: 0,
                groups: Vec::new(),
            };
        };
        let target = group_filter.map(normalize_group);
        let mut groups = Vec::new();
        let mut total_switches = 0u64;
        let mut suppressed_flaps = 0u64;
        let mut pool_exhausted_count = 0u64;
        for (name, st) in &guard.groups {
            if target.is_some_and(|t| t != name.as_str()) {
                continue;
            }
            total_switches = total_switches.saturating_add(st.total_switches);
            suppressed_flaps = suppressed_flaps.saturating_add(st.suppressed_flaps);
            pool_exhausted_count = pool_exhausted_count.saturating_add(st.pool_exhausted_count);
            groups.push(st.to_view(name));
        }
        crate::compact_sort_by(&mut groups, |a, b| a.group.cmp(&b.group));
        FailoverStatusView {
            config: guard.config,
            total_switches,
            suppressed_flaps,
            pool_exhausted_count,
            groups,
        }
    }
}

#[cfg(test)]
#[path = "failover_tests.rs"]
mod tests;
