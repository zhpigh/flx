//! Unified M:N concurrent multi-exit route planner (`MultiExitPlanner` primitive).

use crate::VecMap;
use std::collections::HashMap;
use std::time::Instant;

use crate::config::OutboundNode;
use crate::routing::adaptive::AdaptiveNodeScorer;
pub use crate::routing::multi_exit_types::{
    ActiveExitGroupSummary, ActiveExitSummary, BorrowedCircleSummary, CircleIsolationContext,
    CrossCircleDecision, MAX_MULTI_EXIT_BINDINGS, MultiExitBinding, MultiExitDecision,
    MultiExitQuery, SourceSelector, TargetRef,
};
use crate::routing::multi_exit_types::{evaluate_isolation, selector_matches};
use crate::routing::outbound_group::{
    EPHEMERAL_POOL_GROUP_ID, GroupSelectionOutcome, OutboundGroupKind, OutboundGroupStore,
    is_healthy_routable_node,
};
use crate::strict_json::is_valid_identifier_slug;

#[derive(Debug, Default, Clone)]
pub struct MultiExitPlanner {
    bindings: VecMap<String, MultiExitBinding>,
}

impl MultiExitPlanner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn upsert_binding(&mut self, binding: MultiExitBinding) -> Result<(), &'static str> {
        if !is_valid_identifier_slug(&binding.binding_id) {
            return Err("invalid binding_id slug");
        }
        match &binding.target {
            TargetRef::OutboundGroup { group_id } if !is_valid_identifier_slug(group_id) => {
                return Err("invalid target group_id slug");
            }
            TargetRef::Circle { circle_id } if !is_valid_identifier_slug(circle_id) => {
                return Err("invalid target circle_id slug");
            }
            _ => {}
        }
        if !self.bindings.contains_key(&binding.binding_id)
            && self.bindings.len() >= MAX_MULTI_EXIT_BINDINGS
        {
            return Err("multi-exit binding capacity limit reached");
        }
        self.bindings.insert(binding.binding_id.clone(), binding);
        Ok(())
    }

    pub fn remove_binding(&mut self, binding_id: &str) -> Option<MultiExitBinding> {
        self.bindings.remove(binding_id)
    }

    pub fn remove_bindings_for_group(&mut self, group_id: &str) -> usize {
        let before = self.bindings.len();
        self.bindings.retain(|_, b| {
            !matches!(&b.target, TargetRef::OutboundGroup { group_id: gid } if gid == group_id)
        });
        before - self.bindings.len()
    }

    pub fn list_bindings(&self) -> Vec<MultiExitBinding> {
        let mut out: Vec<MultiExitBinding> = self.bindings.values().cloned().collect();
        crate::compact_sort_by(&mut out, |a, b| {
            a.priority
                .cmp(&b.priority)
                .then_with(|| a.binding_id.cmp(&b.binding_id))
        });
        out
    }

    #[allow(clippy::too_many_arguments)]
    pub fn evaluate_at(
        &self,
        query: &MultiExitQuery,
        groups: &OutboundGroupStore,
        scorer: &AdaptiveNodeScorer,
        available_nodes: &[OutboundNode],
        latency_cache: &HashMap<String, u64>,
        default_outbound: Option<&str>,
        now: Instant,
    ) -> MultiExitDecision {
        // 1. Fail-closed cross-circle isolation enforcement FIRST.
        let isolation_decision = evaluate_isolation(query);
        if let CrossCircleDecision::Denied { ref reason, .. } = isolation_decision {
            return blocked_decision(isolation_decision.clone(), reason.clone());
        }

        // 2. Fail-closed Circle external VPN Share policy enforcement when traffic originates from a circle.
        if query.src_circle.is_some() && query.dst_circle.is_none() {
            let Some(ref iso) = query.isolation else {
                return blocked_decision(
                    isolation_decision,
                    "circle_egress_missing_isolation_context".to_string(),
                );
            };
            if let Some(ref denied) = iso.vpn_share_denied_reason {
                return blocked_decision(isolation_decision, denied.clone());
            }
            let Some(ref group_id) = iso.vpn_share_target_group else {
                return blocked_decision(isolation_decision, "vpn_share_disabled".to_string());
            };
            return resolve_target(
                Some("circle_vpn_share".to_string()),
                TargetRef::OutboundGroup {
                    group_id: group_id.clone(),
                },
                query,
                isolation_decision,
                groups,
                scorer,
                available_nodes,
                latency_cache,
                None,
                now,
            );
        }

        // 3. Evaluate explicit M:N bindings sorted by `(priority, binding_id)`.
        for binding in self.list_bindings() {
            if !binding.enabled {
                continue;
            }
            if let TargetRef::OutboundGroup { ref group_id } = binding.target
                && !groups.get_group(group_id).is_some_and(|g| g.enabled)
            {
                continue;
            }
            if selector_matches(&binding.source, query) {
                return resolve_target(
                    Some(binding.binding_id),
                    binding.target,
                    query,
                    isolation_decision,
                    groups,
                    scorer,
                    available_nodes,
                    latency_cache,
                    default_outbound,
                    now,
                );
            }
        }

        // 4. If `ephemeral_pool` is active, constrain default egress strictly inside that pool.
        if groups
            .get_group(EPHEMERAL_POOL_GROUP_ID)
            .is_some_and(|g| g.enabled)
        {
            return resolve_target(
                Some(EPHEMERAL_POOL_GROUP_ID.to_string()),
                TargetRef::OutboundGroup {
                    group_id: EPHEMERAL_POOL_GROUP_ID.to_string(),
                },
                query,
                isolation_decision,
                groups,
                scorer,
                available_nodes,
                latency_cache,
                default_outbound,
                now,
            );
        }

        // 5. Fallback to global default outbound (excluding placeholder/unhealthy nodes, fail-closed).
        let Some(node) = default_outbound.map(str::trim).filter(|s| !s.is_empty()) else {
            return allow_decision(
                None,
                TargetRef::Direct,
                "DIRECT".to_string(),
                isolation_decision,
            );
        };
        if node.eq_ignore_ascii_case("DIRECT") {
            return allow_decision(
                None,
                TargetRef::Direct,
                "DIRECT".to_string(),
                isolation_decision,
            );
        }
        let target = TargetRef::SingleNode {
            node_id: node.to_string(),
        };
        if !is_healthy_routable_node(node, scorer, available_nodes, now) {
            return reject_decision(
                None,
                target,
                isolation_decision,
                "default_outbound_unhealthy_or_placeholder",
            );
        }
        allow_decision(None, target, node.to_string(), isolation_decision)
    }

    pub fn build_active_exit_summary_at(
        &self,
        groups: &OutboundGroupStore,
        scorer: &AdaptiveNodeScorer,
        available_nodes: &[OutboundNode],
        borrowed_circles: Vec<BorrowedCircleSummary>,
        now: Instant,
    ) -> ActiveExitSummary {
        let mut binding_counts: crate::vec_map::VecMap<&str, usize> = crate::vec_map::VecMap::new();
        for b in self.bindings.values().filter(|b| b.enabled) {
            if let TargetRef::OutboundGroup { ref group_id } = b.target {
                *binding_counts.entry(group_id.as_str()).or_insert(0) += 1;
            }
        }
        let mut active_groups = Vec::new();
        let mut ephemeral_pool_active = false;
        for g in groups.active_groups() {
            if g.kind == OutboundGroupKind::EphemeralPool {
                ephemeral_pool_active = true;
            }
            let healthy_count =
                groups.count_healthy_in_group_at(&g.group_id, scorer, available_nodes, now);
            active_groups.push(ActiveExitGroupSummary {
                group_id: g.group_id.clone(),
                name: g.name.clone(),
                kind: g.kind,
                strategy: g.strategy,
                outage_policy: g.outage_policy,
                pool_size: g.node_ids.len(),
                healthy_count,
                binding_count: binding_counts
                    .get(g.group_id.as_str())
                    .copied()
                    .unwrap_or(0)
                    + g.bindings.len(),
            });
        }
        let active_group_count = active_groups.len();
        let borrowed_circle_count = borrowed_circles.len();
        ActiveExitSummary {
            active_group_count,
            borrowed_circle_count,
            ephemeral_pool_active,
            capsule_visible: active_group_count > 0 || borrowed_circle_count > 0,
            active_groups,
            borrowed_circles,
        }
    }
}

fn allow_decision(
    matched_binding_id: Option<String>,
    target: TargetRef,
    resolved_outbound: String,
    isolation_decision: CrossCircleDecision,
) -> MultiExitDecision {
    MultiExitDecision {
        matched_binding_id,
        target,
        resolved_outbound: Some(resolved_outbound),
        group_selection: None,
        isolation_decision,
        blocked: false,
        block_reason: None,
    }
}

fn reject_decision(
    matched_binding_id: Option<String>,
    target: TargetRef,
    isolation_decision: CrossCircleDecision,
    reason: &str,
) -> MultiExitDecision {
    MultiExitDecision {
        matched_binding_id,
        target,
        resolved_outbound: None,
        group_selection: None,
        isolation_decision,
        blocked: true,
        block_reason: Some(reason.to_string()),
    }
}

fn blocked_decision(isolation_decision: CrossCircleDecision, reason: String) -> MultiExitDecision {
    reject_decision(None, TargetRef::Reject, isolation_decision, &reason)
}

#[allow(clippy::too_many_arguments)]
fn resolve_target(
    matched_binding_id: Option<String>,
    target: TargetRef,
    query: &MultiExitQuery,
    isolation_decision: CrossCircleDecision,
    groups: &OutboundGroupStore,
    scorer: &AdaptiveNodeScorer,
    available_nodes: &[OutboundNode],
    latency_cache: &HashMap<String, u64>,
    default_outbound: Option<&str>,
    now: Instant,
) -> MultiExitDecision {
    match target {
        TargetRef::OutboundGroup { ref group_id } => match groups.select_node_at(
            group_id,
            scorer,
            available_nodes,
            latency_cache,
            default_outbound,
            query.flow_key.as_deref(),
            now,
        ) {
            Ok(outcome) => {
                let resolved = outcome.selected_node().map(str::to_string);
                let blocked = outcome.is_all_unavailable();
                let block_reason = match &outcome {
                    GroupSelectionOutcome::GroupAllUnavailable {
                        strict_hold: true, ..
                    } => Some("group_all_unavailable_strict_hold".to_string()),
                    GroupSelectionOutcome::GroupAllUnavailable {
                        strict_hold: false, ..
                    } => Some("group_all_unavailable_no_default".to_string()),
                    _ => None,
                };
                MultiExitDecision {
                    matched_binding_id,
                    target,
                    resolved_outbound: resolved,
                    group_selection: Some(outcome),
                    isolation_decision,
                    blocked,
                    block_reason,
                }
            }
            Err(err) => reject_decision(
                matched_binding_id,
                target,
                isolation_decision,
                &err.to_string(),
            ),
        },
        TargetRef::SingleNode { ref node_id } => {
            if !is_healthy_routable_node(node_id, scorer, available_nodes, now) {
                return reject_decision(
                    matched_binding_id,
                    target,
                    isolation_decision,
                    "single_node_unhealthy_or_placeholder",
                );
            }
            let out = node_id.clone();
            allow_decision(matched_binding_id, target, out, isolation_decision)
        }
        TargetRef::Circle { ref circle_id } => {
            if let Some(src) = query.src_circle.as_deref()
                && src != circle_id
            {
                let bridge_ok = matches!(
                    &isolation_decision,
                    CrossCircleDecision::AllowedByBridge { dst_circle, .. } if dst_circle == circle_id
                );
                if !bridge_ok {
                    let denied = CrossCircleDecision::Denied {
                        src_circle: src.to_string(),
                        dst_circle: circle_id.clone(),
                        reason: "cross_circle_target_ref_denied".to_string(),
                    };
                    return reject_decision(
                        matched_binding_id,
                        TargetRef::Reject,
                        denied,
                        "cross_circle_target_ref_denied",
                    );
                }
            }
            let out = format!("circle:{circle_id}");
            allow_decision(matched_binding_id, target, out, isolation_decision)
        }
        TargetRef::Direct => allow_decision(
            matched_binding_id,
            target,
            "DIRECT".to_string(),
            isolation_decision,
        ),
        TargetRef::Reject => reject_decision(
            matched_binding_id,
            target,
            isolation_decision,
            "rule_rejected",
        ),
    }
}
