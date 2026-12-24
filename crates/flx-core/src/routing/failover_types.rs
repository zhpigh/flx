//! Wire views, configuration, candidate selection, and I/O types for `EwmaAutoFailoverEngine`.

use std::collections::HashMap;
use std::time::Instant;

use serde::Serialize;

use crate::config::{
    OutboundNode, OutboundProtocol, is_hard_info_placeholder_node, is_info_placeholder_node,
    is_reserved_outbound_name,
};
use crate::routing::adaptive::{AdaptiveNodeScorer, CircuitStateKind};
use crate::safety::GuardrailError;

pub const DEFAULT_FAILOVER_GROUP: &str = "default";
pub const MAX_FAILOVER_GROUPS: usize = 64;
pub const DEFAULT_FAILOVER_FAILURE_THRESHOLD: u32 = 3;
pub const MIN_FAILOVER_FAILURE_THRESHOLD: u32 = 1;
pub const MAX_FAILOVER_FAILURE_THRESHOLD: u32 = 10;
pub const DEFAULT_FAILOVER_COOLDOWN_MS: u64 = 30_000;
pub const MIN_FAILOVER_COOLDOWN_MS: u64 = 1_000;
pub const MAX_FAILOVER_COOLDOWN_MS: u64 = 300_000;

/// Tunable failover trigger threshold and anti-flap cooldown configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct FailoverConfig {
    pub failure_threshold: u32,
    pub cooldown_ms: u64,
}

impl Default for FailoverConfig {
    fn default() -> Self {
        Self {
            failure_threshold: DEFAULT_FAILOVER_FAILURE_THRESHOLD,
            cooldown_ms: DEFAULT_FAILOVER_COOLDOWN_MS,
        }
    }
}

impl FailoverConfig {
    pub fn validate(failure_threshold: u32, cooldown_ms: u64) -> Result<Self, GuardrailError> {
        if !(MIN_FAILOVER_FAILURE_THRESHOLD..=MAX_FAILOVER_FAILURE_THRESHOLD)
            .contains(&failure_threshold)
        {
            return Err(GuardrailError::invalid_argument(
                "failure_threshold",
                "failure_threshold must be within 1..=10",
            ));
        }
        if !(MIN_FAILOVER_COOLDOWN_MS..=MAX_FAILOVER_COOLDOWN_MS).contains(&cooldown_ms) {
            return Err(GuardrailError::invalid_argument(
                "cooldown_ms",
                "cooldown_ms must be within 1000..=300000",
            ));
        }
        Ok(Self {
            failure_threshold,
            cooldown_ms,
        })
    }

    pub fn sanitized(self) -> Self {
        Self {
            failure_threshold: self.failure_threshold.clamp(
                MIN_FAILOVER_FAILURE_THRESHOLD,
                MAX_FAILOVER_FAILURE_THRESHOLD,
            ),
            cooldown_ms: self
                .cooldown_ms
                .clamp(MIN_FAILOVER_COOLDOWN_MS, MAX_FAILOVER_COOLDOWN_MS),
        }
    }
}

/// Aggregated EWMA health sample for one candidate node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FailoverNodeMetric {
    pub ewma_rtt_ms: Option<u64>,
    pub consecutive_failures: u32,
    pub healthy: bool,
}

impl Default for FailoverNodeMetric {
    fn default() -> Self {
        Self {
            ewma_rtt_ms: None,
            consecutive_failures: 0,
            healthy: true,
        }
    }
}

/// Immutable record of the most recent failover switch for a group (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FailoverSwitchRecord {
    pub from_node: String,
    pub to_node: String,
    pub reason: String,
    pub switched_at_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candidate_ewma_ms: Option<u64>,
}

/// Read-only per-group failover telemetry view (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GroupFailoverStatusView {
    pub group: String,
    pub active_outbound: Option<String>,
    pub total_switches: u64,
    pub suppressed_flaps: u64,
    pub pool_exhausted_count: u64,
    pub last_switch_at_ms: Option<u64>,
    pub last_switch: Option<FailoverSwitchRecord>,
    pub last_reason: Option<String>,
    pub strict_hold: bool,
}

/// Read-only global failover telemetry view (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FailoverStatusView {
    pub config: FailoverConfig,
    pub total_switches: u64,
    pub suppressed_flaps: u64,
    pub pool_exhausted_count: u64,
    pub groups: Vec<GroupFailoverStatusView>,
}

/// Evaluation input for deterministic or live EWMA failover.
#[derive(Debug)]
pub struct FailoverEvalInput<'a> {
    pub group: &'a str,
    pub current_outbound: &'a str,
    pub pool_node_ids: &'a [String],
    pub available_nodes: &'a [OutboundNode],
    pub metrics: &'a HashMap<String, FailoverNodeMetric>,
    pub scorer: &'a AdaptiveNodeScorer,
    pub consecutive_failures: Option<u32>,
    pub strict_hold: bool,
    pub now_ms: u64,
    pub now_instant: Instant,
    pub config_override: Option<FailoverConfig>,
}

/// Result of one EWMA failover evaluation (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FailoverEvalOutcome {
    pub group: String,
    pub switched: bool,
    pub previous_outbound: String,
    pub selected_outbound: String,
    pub suppressed_by_cooldown: bool,
    pub strict_hold_preserved: bool,
    pub pool_exhausted: bool,
    pub reason: String,
    pub selected_ewma_ms: Option<u64>,
    pub total_switches: u64,
    pub suppressed_flaps: u64,
    pub failure_threshold: u32,
    pub cooldown_ms: u64,
    pub last_switch: Option<FailoverSwitchRecord>,
}

pub(crate) fn no_switch_outcome(
    target: (&str, &str),
    cfg: FailoverConfig,
    flags: (bool, bool, bool),
    counts: (u64, u64),
    last_switch: Option<FailoverSwitchRecord>,
    reason: &str,
) -> FailoverEvalOutcome {
    FailoverEvalOutcome {
        group: target.0.to_string(),
        switched: false,
        previous_outbound: target.1.to_string(),
        selected_outbound: target.1.to_string(),
        suppressed_by_cooldown: flags.0,
        strict_hold_preserved: flags.1,
        pool_exhausted: flags.2,
        reason: reason.to_string(),
        selected_ewma_ms: None,
        total_switches: counts.0,
        suppressed_flaps: counts.1,
        failure_threshold: cfg.failure_threshold,
        cooldown_ms: cfg.cooldown_ms,
        last_switch,
    }
}

pub(crate) fn pool_has_real_proxy_node(
    pool_node_ids: &[String],
    available_nodes: &[OutboundNode],
) -> bool {
    pool_node_ids.iter().any(|id| {
        available_nodes
            .iter()
            .find(|n| n.name == *id)
            .is_some_and(is_strict_dialable_proxy_node)
    })
}

pub(crate) fn is_dialable_node_name(
    name: &str,
    available_nodes: &[OutboundNode],
    pool_has_real: bool,
) -> bool {
    available_nodes
        .iter()
        .find(|n| n.name == name)
        .is_some_and(|n| is_eligible_pool_node(n, pool_has_real))
}

pub(crate) fn is_strict_dialable_proxy_node(node: &OutboundNode) -> bool {
    !matches!(
        node.protocol,
        OutboundProtocol::Direct | OutboundProtocol::Reject
    ) && node.protocol.is_dialable()
        && !is_reserved_outbound_name(&node.name)
        && !is_info_placeholder_node(node)
}

fn is_eligible_pool_node(node: &OutboundNode, pool_has_real: bool) -> bool {
    if pool_has_real {
        is_strict_dialable_proxy_node(node)
    } else {
        !matches!(
            node.protocol,
            OutboundProtocol::Direct | OutboundProtocol::Reject
        ) && node.protocol.is_dialable()
            && !is_reserved_outbound_name(&node.name)
            && !is_hard_info_placeholder_node(node)
    }
}

pub(crate) fn pick_lowest_ewma_candidate(
    current: &str,
    pool_node_ids: &[String],
    available_nodes: &[OutboundNode],
    metrics: &HashMap<String, FailoverNodeMetric>,
    scorer: &AdaptiveNodeScorer,
    failure_threshold: u32,
    now_instant: Instant,
) -> Option<(String, Option<u64>)> {
    let pool_has_real = pool_has_real_proxy_node(pool_node_ids, available_nodes);
    let mut best: Option<(u64, String, Option<u64>)> = None;
    for candidate_id in pool_node_ids {
        if candidate_id == current {
            continue;
        }
        let Some(node) = available_nodes.iter().find(|n| n.name == *candidate_id) else {
            continue;
        };
        if !is_eligible_pool_node(node, pool_has_real) {
            continue;
        }
        if scorer.is_quarantined_at(&node.name, now_instant)
            || scorer.circuit_state_at(&node.name, now_instant) == CircuitStateKind::Open
        {
            continue;
        }
        if let Some(m) = metrics.get(&node.name)
            && (!m.healthy || m.consecutive_failures >= failure_threshold)
        {
            continue;
        }
        let ewma_opt = metrics
            .get(&node.name)
            .and_then(|m| m.ewma_rtt_ms)
            .or(node.last_rtt_ms);
        let sort_rtt = ewma_opt.unwrap_or(u64::MAX);
        let replace = match best {
            None => true,
            Some((best_rtt, ref best_name, _)) => {
                sort_rtt < best_rtt || (sort_rtt == best_rtt && node.name < *best_name)
            }
        };
        if replace {
            best = Some((sort_rtt, node.name.clone(), ewma_opt));
        }
    }
    best.map(|(_, name, ewma)| (name, ewma))
}
