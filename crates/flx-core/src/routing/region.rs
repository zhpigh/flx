//! Strict anti-drift Auto-Region policy groups (`auto:US`, `auto:JP`, `auto:HK`, `auto:SG`, `auto:fastest`).
//!
//! Guarantees that region-pinned groups NEVER drift across regions: when all nodes in `auto:US`
//! are unreachable, resolution fails closed rather than silently leaking traffic to HK/SG or `direct`.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::Serialize;

use crate::config::{OutboundNode, OutboundProtocol};
pub use crate::routing::region_detect::{
    detect_node_region, detect_region_from_name, normalize_region_code,
};

/// Parsed routing target policy (`direct`, `reject`, `auto:fastest`, `auto:<REGION>`, or exact node).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicyTarget {
    Direct,
    Reject,
    AutoFastest,
    AutoRegion(String),
    ExactNode(String),
}

impl PolicyTarget {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("outbound target cannot be empty".to_string());
        }
        if trimmed.eq_ignore_ascii_case("direct") {
            return Ok(Self::Direct);
        }
        if trimmed.eq_ignore_ascii_case("reject") {
            return Ok(Self::Reject);
        }
        if let Some(rest) = trimmed
            .strip_prefix("auto:")
            .or_else(|| trimmed.strip_prefix("AUTO:"))
            .or_else(|| trimmed.strip_prefix("Auto:"))
        {
            let tag = rest.trim();
            if tag.is_empty() {
                return Err("auto policy group requires a region or 'fastest'".to_string());
            }
            if tag.eq_ignore_ascii_case("fastest") || tag.eq_ignore_ascii_case("any") {
                return Ok(Self::AutoFastest);
            }
            let norm = normalize_region_code(tag).ok_or_else(|| {
                format!("invalid auto region code '{tag}' (expected 2-4 ASCII letters such as US/JP/HK/SG)")
            })?;
            return Ok(Self::AutoRegion(norm));
        }
        Ok(Self::ExactNode(trimmed.to_string()))
    }

    pub fn canonical_string(&self) -> String {
        match self {
            Self::Direct => "direct".to_string(),
            Self::Reject => "reject".to_string(),
            Self::AutoFastest => "auto:fastest".to_string(),
            Self::AutoRegion(r) => format!("auto:{r}"),
            Self::ExactNode(n) => n.clone(),
        }
    }
}

/// Returns `true` if `raw` denotes an `auto:*` policy group target.
pub fn is_auto_policy_target(raw: &str) -> bool {
    matches!(
        PolicyTarget::parse(raw),
        Ok(PolicyTarget::AutoFastest | PolicyTarget::AutoRegion(_))
    )
}

/// Summary of an auto-region or `auto:fastest` policy group (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RegionGroupSummary {
    pub target: String,
    pub region: String,
    pub node_count: usize,
    pub reachable_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fastest_node: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fastest_rtt_ms: Option<u64>,
    pub candidates: Vec<String>,
}

/// Concrete resolution result for a policy target (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RegionSelectOutcome {
    pub target_policy: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_outbound: Option<String>,
    pub fail_closed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fail_closed_reason: Option<String>,
    pub fallback_candidates: Vec<String>,
}

/// Build ordered failover candidate maps (`"auto:fastest"`, `"auto:US"`, `"auto:JP"`, ...)
/// sorted by ascending measured RTT, excluding nodes explicitly marked unreachable.
pub fn build_outbound_group_candidates(
    nodes: &[OutboundNode],
    latency_cache: &HashMap<String, u64>,
    failed_nodes: &HashSet<String>,
) -> HashMap<String, Vec<String>> {
    let summaries = list_region_groups(nodes, latency_cache, failed_nodes);
    let mut map = HashMap::with_capacity(summaries.len());
    for group in summaries {
        map.insert(group.target, group.candidates);
    }
    map
}

/// List all available auto policy groups (`auto:fastest` plus every discovered region group).
pub fn list_region_groups(
    nodes: &[OutboundNode],
    latency_cache: &HashMap<String, u64>,
    failed_nodes: &HashSet<String>,
) -> Vec<RegionGroupSummary> {
    let mut all_proxies: Vec<&OutboundNode> = Vec::new();
    let mut by_region: BTreeMap<String, Vec<&OutboundNode>> = BTreeMap::new();

    for node in nodes {
        if matches!(
            node.protocol,
            OutboundProtocol::Direct | OutboundProtocol::Reject
        ) {
            continue;
        }
        all_proxies.push(node);
        if let Some(region) = detect_node_region(node) {
            by_region.entry(region).or_default().push(node);
        }
    }

    let mut out = Vec::with_capacity(1 + by_region.len());
    out.push(summarize_group(
        "auto:fastest".to_string(),
        "fastest".to_string(),
        &all_proxies,
        latency_cache,
        failed_nodes,
    ));
    for (region, members) in by_region {
        out.push(summarize_group(
            format!("auto:{region}"),
            region,
            &members,
            latency_cache,
            failed_nodes,
        ));
    }
    out
}

fn summarize_group(
    target: String,
    region: String,
    members: &[&OutboundNode],
    latency_cache: &HashMap<String, u64>,
    failed_nodes: &HashSet<String>,
) -> RegionGroupSummary {
    let mut scored: Vec<(u8, u64, String)> = Vec::with_capacity(members.len());
    for node in members {
        if failed_nodes.contains(&node.name) {
            continue;
        }
        let rtt = latency_cache.get(&node.name).copied().or(node.last_rtt_ms);
        match rtt {
            Some(ms) => scored.push((0, ms, node.name.clone())),
            None => scored.push((1, u64::MAX, node.name.clone())),
        }
    }
    scored.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));

    let fastest_node = scored.first().map(|s| s.2.clone());
    let fastest_rtt_ms = scored
        .first()
        .and_then(|s| if s.0 == 0 { Some(s.1) } else { None });
    let reachable_count = scored.len();
    let candidates: Vec<String> = scored.into_iter().map(|s| s.2).collect();

    RegionGroupSummary {
        target,
        region,
        node_count: members.len(),
        reachable_count,
        fastest_node,
        fastest_rtt_ms,
        candidates,
    }
}

/// Resolve a policy target (`auto:US`, `auto:fastest`, `direct`, `reject`, or concrete node name)
/// into its concrete outbound and ordered in-region failover list. Strictly fail-closed on empty region.
pub fn resolve_policy_target(
    target: &str,
    nodes: &[OutboundNode],
    latency_cache: &HashMap<String, u64>,
    failed_nodes: &HashSet<String>,
) -> RegionSelectOutcome {
    let parsed = match PolicyTarget::parse(target) {
        Ok(p) => p,
        Err(err) => {
            return RegionSelectOutcome {
                target_policy: target.to_string(),
                resolved_outbound: None,
                fail_closed: true,
                fail_closed_reason: Some(err),
                fallback_candidates: Vec::new(),
            };
        }
    };
    let canonical = parsed.canonical_string();
    match parsed {
        PolicyTarget::Direct => RegionSelectOutcome {
            target_policy: canonical,
            resolved_outbound: Some("direct".to_string()),
            fail_closed: false,
            fail_closed_reason: None,
            fallback_candidates: vec!["direct".to_string()],
        },
        PolicyTarget::Reject => RegionSelectOutcome {
            target_policy: canonical,
            resolved_outbound: Some("reject".to_string()),
            fail_closed: false,
            fail_closed_reason: None,
            fallback_candidates: vec!["reject".to_string()],
        },
        PolicyTarget::ExactNode(name) => {
            let exists = nodes.iter().any(|n| n.name == name);
            if exists && !failed_nodes.contains(&name) {
                RegionSelectOutcome {
                    target_policy: canonical,
                    resolved_outbound: Some(name.clone()),
                    fail_closed: false,
                    fail_closed_reason: None,
                    fallback_candidates: vec![name],
                }
            } else {
                RegionSelectOutcome {
                    target_policy: canonical,
                    resolved_outbound: None,
                    fail_closed: true,
                    fail_closed_reason: Some(format!(
                        "explicit outbound '{name}' is unavailable (fail-closed, no direct fallback)"
                    )),
                    fallback_candidates: Vec::new(),
                }
            }
        }
        PolicyTarget::AutoFastest => {
            let groups = list_region_groups(nodes, latency_cache, failed_nodes);
            let candidates = groups
                .into_iter()
                .find(|g| g.target == "auto:fastest")
                .map(|g| g.candidates)
                .unwrap_or_default();
            if let Some(first) = candidates.first().cloned() {
                RegionSelectOutcome {
                    target_policy: canonical,
                    resolved_outbound: Some(first),
                    fail_closed: false,
                    fail_closed_reason: None,
                    fallback_candidates: candidates,
                }
            } else {
                RegionSelectOutcome {
                    target_policy: canonical,
                    resolved_outbound: None,
                    fail_closed: true,
                    fail_closed_reason: Some(
                        "no reachable proxy nodes available for auto:fastest (fail-closed)"
                            .to_string(),
                    ),
                    fallback_candidates: Vec::new(),
                }
            }
        }
        PolicyTarget::AutoRegion(region) => {
            let groups = list_region_groups(nodes, latency_cache, failed_nodes);
            let expected = format!("auto:{region}");
            let candidates = groups
                .into_iter()
                .find(|g| g.target == expected)
                .map(|g| g.candidates)
                .unwrap_or_default();
            if let Some(first) = candidates.first().cloned() {
                RegionSelectOutcome {
                    target_policy: canonical,
                    resolved_outbound: Some(first),
                    fail_closed: false,
                    fail_closed_reason: None,
                    fallback_candidates: candidates,
                }
            } else {
                RegionSelectOutcome {
                    target_policy: canonical,
                    resolved_outbound: None,
                    fail_closed: true,
                    fail_closed_reason: Some(format!(
                        "no available nodes in region {region} (anti-drift fail-closed)"
                    )),
                    fallback_candidates: Vec::new(),
                }
            }
        }
    }
}
