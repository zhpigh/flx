//! Adaptive region-group ranking & read-only telemetry types for `AdaptiveNodeScorer`.

use crate::VecMap;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::config::{OutboundNode, filter_routable_proxy_nodes};
use crate::routing::adaptive::{AdaptiveNodeScorer, MAX_ADAPTIVE_TRACKED_NODES};
use crate::routing::region::{
    PolicyTarget, RegionGroupSummary, RegionSelectOutcome, detect_node_region, list_region_groups,
    resolve_policy_target,
};

/// Runtime circuit breaker state for an outbound node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CircuitState {
    Closed,
    Open {
        cooldown_until: Instant,
    },
    HalfOpen {
        probe_in_flight: bool,
        probe_started_at: Option<Instant>,
    },
}

/// Wire-safe circuit breaker state summary (RSI #06 Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CircuitStateKind {
    Closed,
    Open,
    HalfOpen,
}

/// Tunable configuration for `AdaptiveNodeScorer`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AdaptiveScorerConfig {
    pub max_nodes: usize,
    pub failure_threshold: u32,
    pub base_cooldown: Duration,
    pub max_cooldown: Duration,
    pub ema_alpha: f64,
    pub half_open_probe_timeout: Duration,
}

impl Default for AdaptiveScorerConfig {
    fn default() -> Self {
        Self {
            max_nodes: MAX_ADAPTIVE_TRACKED_NODES,
            failure_threshold: 1,
            base_cooldown: Duration::from_secs(15),
            max_cooldown: Duration::from_secs(120),
            ema_alpha: 0.30,
            half_open_probe_timeout: Duration::from_secs(30),
        }
    }
}

/// Read-only per-node health telemetry view (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NodeHealthSnapshot {
    pub name: String,
    pub circuit_state: CircuitStateKind,
    pub health_score: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ema_rtt_ms: Option<u64>,
    #[serde(default)]
    pub ema_jitter_ms: u64,
    pub success_count: u64,
    pub failure_count: u64,
    pub consecutive_failures: u32,
    pub failure_rate_bps: u32,
    pub cooldown_remaining_ms: u64,
}

/// Build full in-region proxy member lists (`auto:fastest`, `auto:US`, ...) without permanently
/// dropping temporarily circuit-broken nodes so `MixedInbound` can dynamically rank and `HalfOpen`-probe them.
pub fn build_region_member_groups(nodes: &[OutboundNode]) -> HashMap<String, Vec<String>> {
    let routable = filter_routable_proxy_nodes(nodes);
    let mut all_proxies: Vec<String> = Vec::with_capacity(routable.len());
    let mut by_region: VecMap<String, Vec<String>> = VecMap::new();
    for node in routable {
        all_proxies.push(node.name.clone());
        if let Some(region) = detect_node_region(node) {
            by_region.entry(region).or_default().push(node.name.clone());
        }
    }
    let mut map = HashMap::with_capacity(1 + by_region.len());
    map.insert("auto:fastest".to_string(), all_proxies);
    for (region, members) in by_region {
        map.insert(format!("auto:{region}"), members);
    }
    map
}

/// List all auto policy groups ranked by live `AdaptiveNodeScorer` health scores (skipping `Open` circuits).
pub fn list_region_groups_adaptive(
    nodes: &[OutboundNode],
    latency_cache: &HashMap<String, u64>,
    failed_nodes: &HashSet<String>,
    scorer: &AdaptiveNodeScorer,
) -> Vec<RegionGroupSummary> {
    let mut groups = list_region_groups(nodes, latency_cache, failed_nodes);
    for g in &mut groups {
        let ranked = scorer.rank_runnable_candidates(&g.candidates, latency_cache);
        g.reachable_count = ranked.len();
        g.fastest_node = ranked.first().cloned();
        g.fastest_rtt_ms = g.fastest_node.as_ref().and_then(|n| {
            latency_cache.get(n).copied().or_else(|| {
                nodes
                    .iter()
                    .find(|x| &x.name == n)
                    .and_then(|x| x.last_rtt_ms)
            })
        });
        g.candidates = ranked;
    }
    groups
}

/// Resolve a policy target using live `AdaptiveNodeScorer` health scores & circuit states (strict anti-drift).
pub fn resolve_policy_target_adaptive(
    target: &str,
    nodes: &[OutboundNode],
    latency_cache: &HashMap<String, u64>,
    failed_nodes: &HashSet<String>,
    scorer: &AdaptiveNodeScorer,
) -> RegionSelectOutcome {
    resolve_policy_target_adaptive_with_incumbent(
        target,
        nodes,
        None,
        latency_cache,
        failed_nodes,
        scorer,
    )
}

/// Resolve a policy target with anti-oscillation hysteresis around `current_incumbent`.
pub fn resolve_policy_target_adaptive_with_incumbent(
    target: &str,
    nodes: &[OutboundNode],
    current_incumbent: Option<&str>,
    latency_cache: &HashMap<String, u64>,
    failed_nodes: &HashSet<String>,
    scorer: &AdaptiveNodeScorer,
) -> RegionSelectOutcome {
    let mut outcome = resolve_policy_target(target, nodes, latency_cache, failed_nodes);
    if outcome.fail_closed {
        return outcome;
    }
    match PolicyTarget::parse(target) {
        Ok(PolicyTarget::AutoFastest | PolicyTarget::AutoRegion(_)) => {
            let ranked = scorer.select_with_hysteresis(
                &outcome.fallback_candidates,
                current_incumbent,
                latency_cache,
            );
            if let Some(first) = ranked.first().cloned() {
                outcome.resolved_outbound = Some(first);
                outcome.fallback_candidates = ranked;
            } else {
                outcome.resolved_outbound = None;
                outcome.fail_closed = true;
                outcome.fail_closed_reason = Some(format!(
                    "all candidates for {} are circuit-open or unavailable (anti-drift fail-closed)",
                    outcome.target_policy
                ));
                outcome.fallback_candidates.clear();
            }
        }
        Ok(PolicyTarget::ExactNode(name))
            if scorer.circuit_state(&name) == CircuitStateKind::Open =>
        {
            outcome.resolved_outbound = None;
            outcome.fail_closed = true;
            outcome.fail_closed_reason = Some(format!(
                "explicit outbound '{name}' circuit is open (fail-closed, no direct fallback)"
            ));
            outcome.fallback_candidates.clear();
        }
        _ => {}
    }
    outcome
}

/// Select the best default outbound node using `AdaptiveNodeScorer` (EWMA RTT + jitter + failure
/// penalty + cooldown + hysteresis), automatically exempting `is_info_placeholder_node` banners.
pub fn select_best_outbound_adaptive(
    nodes: &[OutboundNode],
    current_incumbent: Option<&str>,
    latency_cache: &HashMap<String, u64>,
    scorer: &AdaptiveNodeScorer,
) -> Option<String> {
    let routable = filter_routable_proxy_nodes(nodes);
    let names: Vec<String> = routable.iter().map(|n| n.name.clone()).collect();
    scorer
        .select_with_hysteresis(&names, current_incumbent, latency_cache)
        .into_iter()
        .next()
}
