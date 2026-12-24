//! Wave 22 Pure-Rust Zero-Dependency Proxy Rule & Subscription Conflict Self-Diagnostics.
//!
//! All wire-facing diagnostic types strictly follow RSI #06 (Serialize-only, never bare Deserialize)
//! and NEVER emit raw subscription URLs or query tokens.

use std::collections::HashSet;
use std::time::Instant;

use serde::Serialize;

use crate::config::subscription::SubscriptionMeta;
use crate::config::{OutboundNode, OutboundProtocol, is_info_placeholder_node};
use crate::routing::adaptive::AdaptiveNodeScorer;
use crate::routing::conflict_diag_rules::normalize_subscription_url_key;
use crate::routing::conflict_diag_targets::{analyze_rules_at, is_node_degraded};
use crate::routing::rules_store::UserRouteRule;

/// Diagnostic issue severity (RSI #06 Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictSeverity {
    Error,
    Warning,
    Info,
}

/// Classification of proxy routing rule conflicts and target defects (RSI #06 Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleConflictKind {
    ShadowedRule,
    DuplicateRule,
    DanglingTarget,
    DegradedTarget,
}

/// Classification of subscription feed conflicts and redundancies (RSI #06 Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SubscriptionConflictKind {
    DuplicateSubscriptionUrl,
    ZeroValidNodes,
    CrossSubscriptionDuplicateNodeName,
}

/// Structured proxy routing rule conflict entry with actionable remediation advice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RuleConflictItem {
    pub kind: RuleConflictKind,
    pub severity: ConflictSeverity,
    pub rule_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub related_rule_id: Option<String>,
    pub target_outbound: String,
    pub detail: String,
    pub suggestion: String,
}

/// Structured subscription conflict/redundancy entry (NEVER leaks raw URLs or tokens).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubscriptionConflictItem {
    pub kind: SubscriptionConflictKind,
    pub severity: ConflictSeverity,
    pub groups: Vec<String>,
    pub subject: String,
    pub detail: String,
    pub suggestion: String,
}

/// Compact read-only summary suitable for embedding into `heal.status` (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ConflictDiagnosticsSummary {
    pub total_conflicts: usize,
    pub rule_conflict_count: usize,
    pub subscription_conflict_count: usize,
    pub error_count: usize,
    pub warning_count: usize,
    pub clean: bool,
}

/// Full read-only report produced by `RuleAndSubDiagnostics` (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RuleAndSubDiagnosticsReport {
    pub summary: ConflictDiagnosticsSummary,
    pub rule_conflicts: Vec<RuleConflictItem>,
    pub subscription_conflicts: Vec<SubscriptionConflictItem>,
}

/// Pure-Rust zero-dependency analyzer detecting routing rule conflicts and subscription issues.
#[derive(Debug, Default, Clone, Copy)]
pub struct RuleAndSubDiagnostics;

impl RuleAndSubDiagnostics {
    /// Analyze enabled user rules, outbound nodes, subscription metadata, and runtime health.
    pub fn analyze(
        rules: &[UserRouteRule],
        nodes: &[OutboundNode],
        subscriptions: &[SubscriptionMeta],
        failed_nodes: &HashSet<String>,
        scorer: Option<&AdaptiveNodeScorer>,
    ) -> RuleAndSubDiagnosticsReport {
        Self::analyze_at(
            rules,
            nodes,
            subscriptions,
            failed_nodes,
            scorer,
            Instant::now(),
        )
    }

    /// Deterministic timestamp-parameterized analysis entry point for zero-mock testing.
    pub fn analyze_at(
        rules: &[UserRouteRule],
        nodes: &[OutboundNode],
        subscriptions: &[SubscriptionMeta],
        failed_nodes: &HashSet<String>,
        scorer: Option<&AdaptiveNodeScorer>,
        now: Instant,
    ) -> RuleAndSubDiagnosticsReport {
        let rule_conflicts = analyze_rules_at(rules, nodes, failed_nodes, scorer, now);
        let subscription_conflicts =
            analyze_subscriptions_at(subscriptions, nodes, failed_nodes, scorer, now);

        let mut error_count = 0usize;
        let mut warning_count = 0usize;
        for c in &rule_conflicts {
            match c.severity {
                ConflictSeverity::Error => error_count += 1,
                ConflictSeverity::Warning => warning_count += 1,
                ConflictSeverity::Info => {}
            }
        }
        for c in &subscription_conflicts {
            match c.severity {
                ConflictSeverity::Error => error_count += 1,
                ConflictSeverity::Warning => warning_count += 1,
                ConflictSeverity::Info => {}
            }
        }
        let rule_conflict_count = rule_conflicts.len();
        let subscription_conflict_count = subscription_conflicts.len();
        let total_conflicts = rule_conflict_count + subscription_conflict_count;

        RuleAndSubDiagnosticsReport {
            summary: ConflictDiagnosticsSummary {
                total_conflicts,
                rule_conflict_count,
                subscription_conflict_count,
                error_count,
                warning_count,
                clean: total_conflicts == 0,
            },
            rule_conflicts,
            subscription_conflicts,
        }
    }
}

fn push_sub_conflict(
    out: &mut Vec<SubscriptionConflictItem>,
    kind: SubscriptionConflictKind,
    severity: ConflictSeverity,
    groups: Vec<String>,
    subject: String,
    detail_prefix: &str,
    suggestion: &str,
) {
    let mut detail = String::with_capacity(detail_prefix.len() + subject.len());
    detail.push_str(detail_prefix);
    detail.push_str(&subject);
    out.push(SubscriptionConflictItem {
        kind,
        severity,
        groups,
        subject,
        detail,
        suggestion: suggestion.to_string(),
    });
}

fn is_proxy_node(node: &OutboundNode) -> bool {
    !matches!(
        node.protocol,
        OutboundProtocol::Direct | OutboundProtocol::Reject
    )
}

fn trimmed_group(node: &OutboundNode) -> Option<&str> {
    node.group
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn analyze_subscriptions_at(
    subscriptions: &[SubscriptionMeta],
    nodes: &[OutboundNode],
    failed_nodes: &HashSet<String>,
    scorer: Option<&AdaptiveNodeScorer>,
    now: Instant,
) -> Vec<SubscriptionConflictItem> {
    let mut out = Vec::new();

    // 1. Duplicate subscription URLs (small N <= 64; zero HashMap/BTreeMap codegen)
    let norm_urls: Vec<String> = subscriptions
        .iter()
        .map(|s| normalize_subscription_url_key(s.fetch_url()))
        .collect();
    let mut visited = vec![false; subscriptions.len()];
    for i in 0..subscriptions.len() {
        if visited[i] {
            continue;
        }
        let mut groups = vec![subscriptions[i].group.clone()];
        for j in (i + 1)..subscriptions.len() {
            if !visited[j] && norm_urls[j] == norm_urls[i] {
                visited[j] = true;
                if !groups.contains(&subscriptions[j].group) {
                    groups.push(subscriptions[j].group.clone());
                }
            }
        }
        if groups.len() >= 2 {
            crate::compact_sort(&mut groups);
            push_sub_conflict(
                &mut out,
                SubscriptionConflictKind::DuplicateSubscriptionUrl,
                ConflictSeverity::Warning,
                groups,
                subscriptions[i].url_host.clone(),
                "duplicate feed URL: ",
                "Remove duplicate subscription via sub.remove.",
            );
        }
    }

    // 2. Zero valid nodes per subscription group
    let mut groups: Vec<String> = subscriptions.iter().map(|s| s.group.clone()).collect();
    for node in nodes.iter().filter(|n| is_proxy_node(n)) {
        if let Some(g) = trimmed_group(node) {
            groups.push(g.to_string());
        }
    }
    crate::compact_sort(&mut groups);
    groups.dedup();

    for group in groups {
        let mut total_members = 0usize;
        let mut routable_count = 0usize;
        let mut healthy_count = 0usize;
        for node in nodes
            .iter()
            .filter(|n| is_proxy_node(n) && trimmed_group(n) == Some(group.as_str()))
        {
            total_members += 1;
            if !is_info_placeholder_node(node) && node.protocol.is_dialable() {
                routable_count += 1;
                if !is_node_degraded(&node.name, failed_nodes, scorer, now) {
                    healthy_count += 1;
                }
            }
        }
        if routable_count == 0 {
            let prefix = if total_members == 0 {
                "0 nodes in subscription: "
            } else {
                "placeholder banners only in subscription: "
            };
            push_sub_conflict(
                &mut out,
                SubscriptionConflictKind::ZeroValidNodes,
                ConflictSeverity::Error,
                vec![group.clone()],
                group,
                prefix,
                "Refresh or remove subscription.",
            );
        } else if healthy_count == 0 {
            push_sub_conflict(
                &mut out,
                SubscriptionConflictKind::ZeroValidNodes,
                ConflictSeverity::Warning,
                vec![group.clone()],
                group,
                "0 healthy nodes in subscription: ",
                "Re-probe, refresh, or remove subscription.",
            );
        }
    }

    // 3. Cross-subscription duplicate node names
    let proxy_nodes: Vec<&OutboundNode> = nodes
        .iter()
        .filter(|n| is_proxy_node(n) && !is_info_placeholder_node(n))
        .collect();
    let mut checked_names: Vec<&str> = Vec::new();
    for (idx, node) in proxy_nodes.iter().enumerate() {
        if checked_names.contains(&node.name.as_str()) {
            continue;
        }
        let mut dup_groups = vec![trimmed_group(node).unwrap_or("default").to_string()];
        for other in &proxy_nodes[(idx + 1)..] {
            if other.name == node.name {
                let g = trimmed_group(other).unwrap_or("default").to_string();
                if !dup_groups.contains(&g) {
                    dup_groups.push(g);
                }
            }
        }
        if dup_groups.len() >= 2 {
            checked_names.push(&node.name);
            crate::compact_sort(&mut dup_groups);
            push_sub_conflict(
                &mut out,
                SubscriptionConflictKind::CrossSubscriptionDuplicateNodeName,
                ConflictSeverity::Warning,
                dup_groups,
                node.name.clone(),
                "duplicate node name: ",
                "Deduplicate overlapping subscriptions.",
            );
        }
    }

    out
}
