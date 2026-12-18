//! Pool-constrained selection & read-only status snapshots for `ProtocolLadder`.

use std::time::{Duration, Instant};

use crate::config::{
    OutboundNode, OutboundProtocol, is_info_placeholder_node, is_reserved_outbound_name,
};
use crate::routing::adaptive::AdaptiveNodeScorer;
use crate::routing::outbound_group::is_healthy_routable_node;
use crate::routing::outbound_group_types::OutagePolicy;
use crate::routing::protocol_ladder_types::{
    LadderFailureSignal, LadderSelectionOutcome, LadderTierState, ProtocolLadderStatusView,
    ProtocolTier, ProtocolTierStatusView, classify_node_tier,
};

#[derive(Debug, Clone, Default)]
pub(crate) struct TierRuntimeState {
    pub(crate) failure_streak: u32,
    pub(crate) recovery_streak: u32,
    pub(crate) strike_count: u32,
    pub(crate) cooldown_until: Option<Instant>,
    pub(crate) probe_in_flight: bool,
    pub(crate) last_signal: Option<LadderFailureSignal>,
}

impl TierRuntimeState {
    pub(crate) fn is_in_cooldown(&self, now: Instant) -> bool {
        self.cooldown_until.is_some_and(|until| now < until)
    }

    pub(crate) fn cooldown_remaining_secs(&self, now: Instant) -> u64 {
        self.cooldown_until
            .and_then(|until| until.checked_duration_since(now))
            .map(|d| d.as_secs().max(u64::from(d.subsec_nanos() > 0)))
            .unwrap_or(0)
    }

    pub(crate) fn effective_state(
        &self,
        tier: ProtocolTier,
        active: ProtocolTier,
        now: Instant,
    ) -> LadderTierState {
        if self.is_in_cooldown(now) {
            LadderTierState::Cooldown
        } else if self.cooldown_until.is_some() {
            LadderTierState::ProbeReady
        } else if tier == active {
            LadderTierState::Active
        } else {
            LadderTierState::Available
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ScopeLadderState {
    pub(crate) active_tier: ProtocolTier,
    pub(crate) preferred_tier: ProtocolTier,
    pub(crate) all_tiers_degraded: bool,
    pub(crate) last_demotion_reason: Option<LadderFailureSignal>,
    pub(crate) last_transition_at: Option<Instant>,
    pub(crate) transitions_count: u64,
    pub(crate) demotions_count: u64,
    pub(crate) recoveries_count: u64,
    pub(crate) last_touched_tick: u64,
    pub(crate) tiers: [TierRuntimeState; 4],
}

impl ScopeLadderState {
    pub(crate) fn new(tick: u64) -> Self {
        Self {
            active_tier: ProtocolTier::QuicHighThroughput,
            preferred_tier: ProtocolTier::QuicHighThroughput,
            all_tiers_degraded: false,
            last_demotion_reason: None,
            last_transition_at: None,
            transitions_count: 0,
            demotions_count: 0,
            recoveries_count: 0,
            last_touched_tick: tick,
            tiers: std::array::from_fn(|_| TierRuntimeState::default()),
        }
    }

    pub(crate) fn first_available_tier_from(
        &self,
        start: ProtocolTier,
        now: Instant,
    ) -> Option<ProtocolTier> {
        ProtocolTier::ALL
            .into_iter()
            .filter(|&t| t >= start)
            .find(|&t| !self.tiers[t.index()].is_in_cooldown(now))
    }

    pub(crate) fn dwell_elapsed(&self, min_dwell: Duration, now: Instant) -> bool {
        self.last_transition_at
            .is_none_or(|t| now.saturating_duration_since(t) >= min_dwell)
    }

    pub(crate) fn soft_refresh_for_roam(&mut self) -> bool {
        let mut touched = self.all_tiers_degraded
            || self.active_tier != self.preferred_tier
            || self.last_demotion_reason.is_some()
            || self.last_transition_at.is_some();
        for ts in &mut self.tiers {
            if ts.cooldown_until.is_some()
                || ts.failure_streak > 0
                || ts.strike_count > 0
                || ts.probe_in_flight
            {
                touched = true;
            }
            ts.cooldown_until = None;
            ts.failure_streak = 0;
            ts.recovery_streak = 0;
            ts.strike_count = 0;
            ts.probe_in_flight = false;
        }
        self.active_tier = self.preferred_tier;
        self.all_tiers_degraded = false;
        self.last_demotion_reason = None;
        self.last_transition_at = None;
        touched
    }
}

pub(crate) fn fail_closed_outcome(
    scope: String,
    pool_node_ids: Option<&[String]>,
    outage_policy: OutagePolicy,
) -> LadderSelectionOutcome {
    if let Some(pool) = pool_node_ids
        && outage_policy == OutagePolicy::StrictHold
    {
        return LadderSelectionOutcome::StrictHoldPoolExhausted {
            scope,
            attempted_nodes: pool.to_vec(),
            strict_hold: true,
            escaped_pool: false,
            reason: "fail_closed_poisoned_strict_hold",
        };
    }
    LadderSelectionOutcome::AllUnavailable {
        scope,
        reason: "fail_closed_poisoned",
    }
}

pub(crate) fn collect_eligible_nodes<'a>(
    pool_node_ids: Option<&[String]>,
    available_nodes: &'a [OutboundNode],
    scorer: &AdaptiveNodeScorer,
    now: Instant,
) -> Vec<&'a OutboundNode> {
    if scorer.is_poisoned() {
        return Vec::new();
    }
    available_nodes
        .iter()
        .filter(|node| {
            if matches!(
                node.protocol,
                OutboundProtocol::Direct | OutboundProtocol::Reject
            ) || is_reserved_outbound_name(&node.name)
                || is_info_placeholder_node(node)
            {
                return false;
            }
            if let Some(pool) = pool_node_ids
                && !pool.iter().any(|id| id == &node.name)
            {
                return false;
            }
            is_healthy_routable_node(&node.name, scorer, available_nodes, now)
        })
        .collect()
}

fn effective_preferred_tier(eligible: &[&OutboundNode], fallback: ProtocolTier) -> ProtocolTier {
    eligible
        .iter()
        .map(|n| classify_node_tier(n))
        .min()
        .unwrap_or(fallback)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn select_with_state(
    scope: &str,
    state: &ScopeLadderState,
    pool_node_ids: Option<&[String]>,
    outage_policy: OutagePolicy,
    available_nodes: &[OutboundNode],
    scorer: &AdaptiveNodeScorer,
    default_outbound: Option<&str>,
    now: Instant,
) -> LadderSelectionOutcome {
    let eligible = collect_eligible_nodes(pool_node_ids, available_nodes, scorer, now);
    let constrained = pool_node_ids.is_some();
    let eff_preferred = effective_preferred_tier(&eligible, state.preferred_tier);

    // 1. Prefer highest non-cooled tier >= active_tier, then any non-cooled tier.
    for pass in 0..2 {
        for tier in ProtocolTier::ALL {
            if pass == 0 && tier < state.active_tier {
                continue;
            }
            if state.tiers[tier.index()].is_in_cooldown(now) {
                continue;
            }
            if let Some(best) = pick_best_in_tier(&eligible, tier, scorer, now) {
                let degraded = tier > eff_preferred
                    || state.all_tiers_degraded
                    || state.last_demotion_reason.is_some();
                return LadderSelectionOutcome::Selected {
                    scope: scope.to_string(),
                    selected_node: best.name.clone(),
                    selected_tier: tier,
                    preferred_tier: eff_preferred,
                    degraded,
                    all_tiers_degraded: false,
                    constrained_to_pool: constrained,
                    last_demotion_reason: state.last_demotion_reason,
                };
            }
        }
    }

    // 2. All tiers with nodes are currently in cooldown: safe fallback within eligible pool
    //    preferring the most covert/resilient tier (Fallback -> CovertTunnel -> StealthTcpUtls -> Quic).
    for tier in ProtocolTier::ALL.into_iter().rev() {
        if let Some(best) = pick_best_in_tier(&eligible, tier, scorer, now) {
            return LadderSelectionOutcome::Selected {
                scope: scope.to_string(),
                selected_node: best.name.clone(),
                selected_tier: tier,
                preferred_tier: eff_preferred,
                degraded: true,
                all_tiers_degraded: true,
                constrained_to_pool: constrained,
                last_demotion_reason: state.last_demotion_reason,
            };
        }
    }

    // 3. No eligible healthy nodes remain at all: strictly honor StrictHold boundary.
    if let Some(pool) = pool_node_ids
        && outage_policy == OutagePolicy::StrictHold
    {
        return LadderSelectionOutcome::StrictHoldPoolExhausted {
            scope: scope.to_string(),
            attempted_nodes: pool.to_vec(),
            strict_hold: true,
            escaped_pool: false,
            reason: "strict_hold_pool_exhausted",
        };
    }

    if outage_policy == OutagePolicy::FallbackDefault
        && let Some(fallback) = default_outbound
            .map(str::trim)
            .filter(|name| is_healthy_routable_node(name, scorer, available_nodes, now))
    {
        return LadderSelectionOutcome::FallbackDefault {
            scope: scope.to_string(),
            selected_node: fallback.to_string(),
            reason: "ladder_all_tiers_unavailable_fallback_default",
        };
    }

    LadderSelectionOutcome::AllUnavailable {
        scope: scope.to_string(),
        reason: "no_healthy_outbound_available",
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_status_view(
    norm_scope: String,
    state: &ScopeLadderState,
    ladder_poisoned: bool,
    pool_node_ids: Option<&[String]>,
    outage_policy: Option<OutagePolicy>,
    available_nodes: &[OutboundNode],
    scorer: &AdaptiveNodeScorer,
    default_outbound: Option<&str>,
    now: Instant,
) -> ProtocolLadderStatusView {
    let eff_policy = outage_policy.unwrap_or(OutagePolicy::FallbackDefault);
    let eligible = collect_eligible_nodes(pool_node_ids, available_nodes, scorer, now);
    let eff_preferred = effective_preferred_tier(&eligible, state.preferred_tier);
    let selection = if ladder_poisoned || scorer.is_poisoned() {
        fail_closed_outcome(norm_scope.clone(), pool_node_ids, eff_policy)
    } else {
        select_with_state(
            &norm_scope,
            state,
            pool_node_ids,
            eff_policy,
            available_nodes,
            scorer,
            default_outbound,
            now,
        )
    };
    let mut tiers = Vec::with_capacity(4);
    for tier in ProtocolTier::ALL {
        let ts = &state.tiers[tier.index()];
        let mut names: Vec<String> = eligible
            .iter()
            .filter(|n| classify_node_tier(n) == tier)
            .map(|n| n.name.clone())
            .collect();
        crate::compact_sort(&mut names);
        tiers.push(ProtocolTierStatusView {
            tier,
            state: ts.effective_state(tier, state.active_tier, now),
            failure_streak: ts.failure_streak,
            recovery_streak: ts.recovery_streak,
            strike_count: ts.strike_count,
            cooldown_remaining_secs: ts.cooldown_remaining_secs(now),
            last_signal: ts.last_signal,
            available_nodes: names,
        });
    }
    let selected_node = selection.selected_node().map(String::from);
    let effective_active = match &selection {
        LadderSelectionOutcome::Selected { selected_tier, .. } => *selected_tier,
        _ => state.active_tier,
    };
    let all_tiers_degraded = state.all_tiers_degraded
        || matches!(
            &selection,
            LadderSelectionOutcome::Selected {
                all_tiers_degraded: true,
                ..
            }
        );
    let degraded = effective_active > eff_preferred
        || all_tiers_degraded
        || state.last_demotion_reason.is_some();
    ProtocolLadderStatusView {
        scope: norm_scope,
        active_tier: effective_active,
        preferred_tier: eff_preferred,
        degraded,
        all_tiers_degraded,
        last_demotion_reason: state.last_demotion_reason,
        transitions_count: state.transitions_count,
        demotions_count: state.demotions_count,
        recoveries_count: state.recoveries_count,
        strict_hold_enforced: pool_node_ids.is_some()
            && outage_policy == Some(OutagePolicy::StrictHold),
        outage_policy,
        selected_node,
        selection,
        tiers,
    }
}

fn pick_best_in_tier<'a>(
    eligible: &[&'a OutboundNode],
    tier: ProtocolTier,
    scorer: &AdaptiveNodeScorer,
    now: Instant,
) -> Option<&'a OutboundNode> {
    let mut best: Option<(f64, &'a OutboundNode)> = None;
    for &node in eligible {
        if classify_node_tier(node) != tier {
            continue;
        }
        let score = scorer.composite_score_at(&node.name, node.last_rtt_ms, now);
        match best {
            None => best = Some((score, node)),
            Some((best_score, best_node)) => {
                if score > best_score
                    || (score.total_cmp(&best_score).is_eq() && node.name < best_node.name)
                {
                    best = Some((score, node));
                }
            }
        }
    }
    best.map(|(_, n)| n)
}
