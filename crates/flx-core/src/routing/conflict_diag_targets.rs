//! Rule duplicate/shadowing and target validity/health analyzer for `RuleAndSubDiagnostics`.

use std::collections::HashSet;
use std::time::Instant;

use crate::config::{OutboundNode, OutboundProtocol, is_info_placeholder_node};
use crate::routing::adaptive::AdaptiveNodeScorer;
use crate::routing::adaptive_region::CircuitStateKind;
use crate::routing::conflict_diag::{ConflictSeverity, RuleConflictItem, RuleConflictKind};
use crate::routing::conflict_diag_rules::{condition_subsumes, conditions_equal};
use crate::routing::region::{PolicyTarget, detect_node_region};
use crate::routing::rules_store::UserRouteRule;

pub(crate) fn is_node_degraded(
    name: &str,
    failed_nodes: &HashSet<String>,
    scorer: Option<&AdaptiveNodeScorer>,
    now: Instant,
) -> bool {
    failed_nodes.contains(name)
        || scorer.is_some_and(|s| {
            s.is_quarantined_at(name, now)
                || s.circuit_state_at(name, now) == CircuitStateKind::Open
        })
}

fn push_rule(
    out: &mut Vec<RuleConflictItem>,
    kind: RuleConflictKind,
    severity: ConflictSeverity,
    rule: &UserRouteRule,
    related: Option<&str>,
    msg: (&str, &str, &str),
) {
    let mut detail = String::with_capacity(msg.0.len() + msg.1.len());
    detail.push_str(msg.0);
    detail.push_str(msg.1);
    out.push(RuleConflictItem {
        kind,
        severity,
        rule_id: rule.id.clone(),
        related_rule_id: related.map(str::to_string),
        target_outbound: rule.outbound.clone(),
        detail,
        suggestion: msg.2.to_string(),
    });
}

pub(crate) fn analyze_rules_at(
    rules: &[UserRouteRule],
    nodes: &[OutboundNode],
    failed_nodes: &HashSet<String>,
    scorer: Option<&AdaptiveNodeScorer>,
    now: Instant,
) -> Vec<RuleConflictItem> {
    let mut out = Vec::new();
    let enabled: Vec<&UserRouteRule> = rules.iter().filter(|r| r.enabled).collect();

    for (idx, later) in enabled.iter().enumerate() {
        for earlier in &enabled[..idx] {
            if conditions_equal(&earlier.condition, &later.condition) {
                push_rule(
                    &mut out,
                    RuleConflictKind::DuplicateRule,
                    ConflictSeverity::Warning,
                    later,
                    Some(&earlier.id),
                    ("duplicates ", &earlier.id, "Remove duplicate rule."),
                );
                break;
            }
            if condition_subsumes(&earlier.condition, &later.condition) {
                push_rule(
                    &mut out,
                    RuleConflictKind::ShadowedRule,
                    ConflictSeverity::Warning,
                    later,
                    Some(&earlier.id),
                    (
                        "shadowed by ",
                        &earlier.id,
                        "Reorder specific rule above broader rule.",
                    ),
                );
                break;
            }
        }
    }

    let routable: Vec<&OutboundNode> = nodes
        .iter()
        .filter(|n| {
            !matches!(
                n.protocol,
                OutboundProtocol::Direct | OutboundProtocol::Reject
            ) && !is_info_placeholder_node(n)
        })
        .collect();

    for rule in &enabled {
        inspect_rule_target(rule, nodes, &routable, failed_nodes, scorer, now, &mut out);
    }
    out
}

fn inspect_rule_target(
    rule: &UserRouteRule,
    all_nodes: &[OutboundNode],
    routable: &[&OutboundNode],
    failed_nodes: &HashSet<String>,
    scorer: Option<&AdaptiveNodeScorer>,
    now: Instant,
    out: &mut Vec<RuleConflictItem>,
) {
    const FIX_TARGET: &str = "Retarget rule to a live node or auto policy.";
    const FIX_SUB: &str = "Refresh subscriptions or probe nodes.";
    match PolicyTarget::parse(&rule.outbound) {
        Ok(PolicyTarget::Direct | PolicyTarget::Reject) => {}
        Ok(PolicyTarget::AutoFastest) => {
            if routable.is_empty() {
                push_rule(
                    out,
                    RuleConflictKind::DanglingTarget,
                    ConflictSeverity::Error,
                    rule,
                    None,
                    ("no routable nodes", "", FIX_SUB),
                );
            } else if routable
                .iter()
                .all(|n| is_node_degraded(&n.name, failed_nodes, scorer, now))
            {
                push_rule(
                    out,
                    RuleConflictKind::DegradedTarget,
                    ConflictSeverity::Warning,
                    rule,
                    None,
                    ("all nodes degraded", "", FIX_SUB),
                );
            }
        }
        Ok(PolicyTarget::AutoRegion(region)) => {
            let mut total = 0usize;
            let mut healthy = 0usize;
            for n in routable {
                if detect_node_region(n).as_deref() == Some(region.as_str()) {
                    total += 1;
                    if !is_node_degraded(&n.name, failed_nodes, scorer, now) {
                        healthy += 1;
                    }
                }
            }
            if total == 0 {
                push_rule(
                    out,
                    RuleConflictKind::DanglingTarget,
                    ConflictSeverity::Error,
                    rule,
                    None,
                    ("empty region: ", &region, FIX_TARGET),
                );
            } else if healthy == 0 {
                push_rule(
                    out,
                    RuleConflictKind::DegradedTarget,
                    ConflictSeverity::Warning,
                    rule,
                    None,
                    ("region degraded: ", &region, FIX_SUB),
                );
            }
        }
        Ok(PolicyTarget::ExactNode(name)) => match all_nodes.iter().find(|n| n.name == name) {
            None => push_rule(
                out,
                RuleConflictKind::DanglingTarget,
                ConflictSeverity::Error,
                rule,
                None,
                ("missing node: ", &name, FIX_TARGET),
            ),
            Some(node) if is_info_placeholder_node(node) => push_rule(
                out,
                RuleConflictKind::DegradedTarget,
                ConflictSeverity::Error,
                rule,
                None,
                ("placeholder node: ", &name, FIX_TARGET),
            ),
            Some(_) if is_node_degraded(&name, failed_nodes, scorer, now) => push_rule(
                out,
                RuleConflictKind::DegradedTarget,
                ConflictSeverity::Warning,
                rule,
                None,
                ("degraded node: ", &name, FIX_TARGET),
            ),
            Some(_) => {}
        },
        Err(_) => push_rule(
            out,
            RuleConflictKind::DanglingTarget,
            ConflictSeverity::Error,
            rule,
            None,
            ("invalid target: ", &rule.outbound, FIX_TARGET),
        ),
    }
}
