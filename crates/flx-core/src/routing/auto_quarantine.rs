//! Multi-subscription node auto-quarantine policy & read-only health summary (Wave 21).
//!
//! All wire-facing summary structs follow RSI #06 (Serialize-only, never bare Deserialize).

use crate::VecMap;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::config::{
    OutboundNode, filter_routable_proxy_nodes, filter_routable_proxy_nodes_with_registry,
};
use crate::outbound::DialerRegistry;
use crate::routing::adaptive::AdaptiveNodeScorer;
use crate::routing::adaptive_region::CircuitStateKind;

pub const DEFAULT_QUARANTINE_FAILURE_THRESHOLD: u32 = 3;
pub const DEFAULT_QUARANTINE_MAX_JITTER_MS: f64 = 200.0;
pub const DEFAULT_QUARANTINE_BASE_COOLDOWN: Duration = Duration::from_secs(60);
pub const DEFAULT_QUARANTINE_MAX_COOLDOWN: Duration = Duration::from_secs(600);
pub const MAX_QUARANTINE_COOLDOWN_SECS: u64 = 86_400;

/// Cause that triggered automatic node quarantine (RSI #06 Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum QuarantineReason {
    ConsecutiveFailures,
    HighJitter,
}

/// Tunable policy controlling automatic bad-node quarantine & backoff cooldown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutoQuarantineConfig {
    pub consecutive_failure_threshold: u32,
    pub max_jitter_ms: f64,
    pub base_cooldown: Duration,
    pub max_cooldown: Duration,
}

impl Default for AutoQuarantineConfig {
    fn default() -> Self {
        Self {
            consecutive_failure_threshold: DEFAULT_QUARANTINE_FAILURE_THRESHOLD,
            max_jitter_ms: DEFAULT_QUARANTINE_MAX_JITTER_MS,
            base_cooldown: DEFAULT_QUARANTINE_BASE_COOLDOWN,
            max_cooldown: DEFAULT_QUARANTINE_MAX_COOLDOWN,
        }
    }
}

impl AutoQuarantineConfig {
    pub(crate) fn sanitized(self) -> Self {
        let max_cd = self
            .max_cooldown
            .min(Duration::from_secs(MAX_QUARANTINE_COOLDOWN_SECS))
            .max(Duration::from_secs(1));
        let base_cd = self.base_cooldown.min(max_cd).max(Duration::from_secs(1));
        let max_jitter = if self.max_jitter_ms.is_finite() && self.max_jitter_ms > 0.0 {
            self.max_jitter_ms.clamp(5.0, 60_000.0)
        } else {
            DEFAULT_QUARANTINE_MAX_JITTER_MS
        };
        Self {
            consecutive_failure_threshold: self.consecutive_failure_threshold.max(1),
            max_jitter_ms: max_jitter,
            base_cooldown: base_cd,
            max_cooldown: max_cd,
        }
    }

    pub(crate) fn compute_cooldown(&self, strike: u32) -> Duration {
        let exp = strike.saturating_sub(1).min(6);
        let max_cap = Duration::from_secs(MAX_QUARANTINE_COOLDOWN_SECS);
        let max_cd = self.max_cooldown.min(max_cap);
        let base_cd = self.base_cooldown.min(max_cd);
        base_cd.saturating_mul(1u32 << exp).min(max_cd).min(max_cap)
    }
}

/// Per-subscription read-only health breakdown (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubscriptionGroupHealth {
    pub group: String,
    pub total_nodes: usize,
    pub healthy_count: usize,
    pub quarantined_count: usize,
    pub circuit_open_count: usize,
    pub half_open_count: usize,
    pub quarantined_nodes: Vec<String>,
}

/// Cross-subscription aggregate health summary (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MultiSubscriptionHealthSummary {
    pub total_nodes: usize,
    pub healthy_count: usize,
    pub quarantined_count: usize,
    pub circuit_open_count: usize,
    pub half_open_count: usize,
    pub groups: Vec<SubscriptionGroupHealth>,
}

/// Compute read-only cross-subscription health summary (exempting Direct/Reject, non-dialable
/// protocols, and airport banners).
pub fn summarize_subscription_health_at(
    scorer: &AdaptiveNodeScorer,
    nodes: &[OutboundNode],
    now: Instant,
) -> MultiSubscriptionHealthSummary {
    summarize_routable_health_at(scorer, filter_routable_proxy_nodes(nodes), now)
}

/// Compute read-only cross-subscription health summary validated against a live `DialerRegistry`
/// so nodes whose protocol lacks a registered dialer are strictly excluded from `healthy_count`.
pub fn summarize_subscription_health_with_registry_at(
    scorer: &AdaptiveNodeScorer,
    nodes: &[OutboundNode],
    registry: &DialerRegistry,
    now: Instant,
) -> MultiSubscriptionHealthSummary {
    summarize_routable_health_at(
        scorer,
        filter_routable_proxy_nodes_with_registry(nodes, registry),
        now,
    )
}

fn summarize_routable_health_at(
    scorer: &AdaptiveNodeScorer,
    routable: Vec<&OutboundNode>,
    now: Instant,
) -> MultiSubscriptionHealthSummary {
    let mut by_group: VecMap<String, SubscriptionGroupHealth> = VecMap::new();
    let mut total_nodes = 0usize;
    let mut healthy_count = 0usize;
    let mut quarantined_count = 0usize;
    let mut circuit_open_count = 0usize;
    let mut half_open_count = 0usize;

    for node in routable {
        total_nodes += 1;
        let group_name = node
            .group
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("default")
            .to_string();
        let entry = by_group
            .entry(group_name.clone())
            .or_insert_with(|| SubscriptionGroupHealth {
                group: group_name,
                total_nodes: 0,
                healthy_count: 0,
                quarantined_count: 0,
                circuit_open_count: 0,
                half_open_count: 0,
                quarantined_nodes: Vec::new(),
            });
        entry.total_nodes += 1;

        let is_q = scorer.is_quarantined_at(&node.name, now);
        let state = scorer.circuit_state_at(&node.name, now);
        if is_q {
            quarantined_count += 1;
            entry.quarantined_count += 1;
            entry.quarantined_nodes.push(node.name.clone());
        } else if state == CircuitStateKind::Open {
            circuit_open_count += 1;
            entry.circuit_open_count += 1;
        } else if state == CircuitStateKind::HalfOpen {
            half_open_count += 1;
            entry.half_open_count += 1;
        } else {
            healthy_count += 1;
            entry.healthy_count += 1;
        }
    }

    for g in by_group.values_mut() {
        crate::compact_sort(&mut g.quarantined_nodes);
    }

    MultiSubscriptionHealthSummary {
        total_nodes,
        healthy_count,
        quarantined_count,
        circuit_open_count,
        half_open_count,
        groups: by_group.into_values().collect(),
    }
}

impl AdaptiveNodeScorer {
    /// Summarize cross-subscription health using an explicit live `DialerRegistry`.
    pub fn summarize_subscription_health_with_registry(
        &self,
        nodes: &[OutboundNode],
        registry: &DialerRegistry,
    ) -> MultiSubscriptionHealthSummary {
        summarize_subscription_health_with_registry_at(self, nodes, registry, Instant::now())
    }
}
