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
use types::{is_dialable_node_name, pick_lowest_ewma_candidate};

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

    /// Evaluate whether `current_outbound` has reached failure threshold or become unavailable,
    /// and if so select the lowest-EWMA dialable healthy candidate strictly within `pool_node_ids`.
    #[inline(never)]
    pub fn evaluate(&self, input: &FailoverEvalInput<'_>) -> FailoverEvalOutcome {
        let group = normalize_group(input.group).to_string();
        let Ok(mut guard) = self.inner.lock() else {
            return FailoverEvalOutcome {
                group,
                switched: false,
                previous_outbound: input.current_outbound.to_string(),
                selected_outbound: input.current_outbound.to_string(),
                suppressed_by_cooldown: false,
                strict_hold_preserved: input.strict_hold,
                pool_exhausted: false,
                reason: "failover_lock_poisoned".to_string(),
                selected_ewma_ms: None,
                total_switches: 0,
                suppressed_flaps: 0,
                failure_threshold: DEFAULT_FAILOVER_FAILURE_THRESHOLD,
                cooldown_ms: DEFAULT_FAILOVER_COOLDOWN_MS,
                last_switch: None,
            };
        };

        let cfg = if let Some(ov) = input.config_override {
            let s = ov.sanitized();
            guard.config = s;
            s
        } else {
            guard.config
        };

        let st = guard.group_mut(&group);
        st.strict_hold = input.strict_hold;
        if st.active_outbound.is_none() && !input.current_outbound.is_empty() {
            st.active_outbound = Some(input.current_outbound.to_string());
        }

        let current = input.current_outbound;
        if input.scorer.is_poisoned() {
            st.last_reason = Some("scorer_poisoned".to_string());
            return build_no_switch(
                &group,
                current,
                st,
                cfg,
                false,
                input.strict_hold,
                false,
                "scorer_poisoned",
            );
        }

        let tracked_failures = input
            .metrics
            .get(current)
            .map_or(0, |m| m.consecutive_failures);
        let eff_failures = input.consecutive_failures.unwrap_or(tracked_failures);
        let current_unhealthy = input.metrics.get(current).is_some_and(|m| !m.healthy)
            || input.scorer.is_quarantined_at(current, input.now_instant)
            || input.scorer.circuit_state_at(current, input.now_instant) == CircuitStateKind::Open
            || !is_dialable_node_name(current, input.available_nodes);
        let needs_failover = eff_failures >= cfg.failure_threshold
            || (input.consecutive_failures.is_none() && current_unhealthy);

        if !needs_failover {
            st.last_reason = Some("healthy_below_threshold".to_string());
            return build_no_switch(
                &group,
                current,
                st,
                cfg,
                false,
                input.strict_hold,
                false,
                "healthy_below_threshold",
            );
        }

        if let Some(last_ms) = st.last_switch_at_ms
            && input.now_ms.saturating_sub(last_ms) < cfg.cooldown_ms
        {
            st.suppressed_flaps = st.suppressed_flaps.saturating_add(1);
            st.last_reason = Some("suppressed_by_cooldown".to_string());
            return build_no_switch(
                &group,
                current,
                st,
                cfg,
                true,
                input.strict_hold,
                false,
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
            st.pool_exhausted_count = st.pool_exhausted_count.saturating_add(1);
            st.last_reason = Some("pool_exhausted".to_string());
            return build_no_switch(
                &group,
                current,
                st,
                cfg,
                false,
                input.strict_hold,
                true,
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
        st.active_outbound = Some(best_name.clone());
        st.total_switches = st.total_switches.saturating_add(1);
        st.last_switch_at_ms = Some(input.now_ms);
        st.last_switch = Some(record.clone());
        st.last_reason = Some("ewma_failover".to_string());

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

#[allow(clippy::too_many_arguments)]
fn build_no_switch(
    group: &str,
    current: &str,
    st: &GroupFailoverState,
    cfg: FailoverConfig,
    suppressed_by_cooldown: bool,
    strict_hold_preserved: bool,
    pool_exhausted: bool,
    reason: &str,
) -> FailoverEvalOutcome {
    FailoverEvalOutcome {
        group: group.to_string(),
        switched: false,
        previous_outbound: current.to_string(),
        selected_outbound: current.to_string(),
        suppressed_by_cooldown,
        strict_hold_preserved,
        pool_exhausted,
        reason: reason.to_string(),
        selected_ewma_ms: None,
        total_switches: st.total_switches,
        suppressed_flaps: st.suppressed_flaps,
        failure_threshold: cfg.failure_threshold,
        cooldown_ms: cfg.cooldown_ms,
        last_switch: st.last_switch.clone(),
    }
}

#[cfg(test)]
#[path = "failover_tests.rs"]
mod tests;
