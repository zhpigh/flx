//! Custom outbound exit groups & constrained multi-select node pools (`OutboundGroup`).
//!
//! Enforces strict pool-boundary selection with `AdaptiveNodeScorer` + `AutoQuarantine`:
//! never drifts outside `node_ids`; returns structured `GroupAllUnavailable` on `StrictHold`.

use crate::VecMap;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::config::{
    OutboundNode, OutboundProtocol, is_info_placeholder_name, is_info_placeholder_node,
    is_reserved_outbound_name,
};
use crate::routing::adaptive::{AdaptiveNodeScorer, CircuitStateKind};
pub use crate::routing::outbound_group_types::{
    EPHEMERAL_POOL_DISPLAY_NAME, EPHEMERAL_POOL_GROUP_ID, GroupSelectionOutcome,
    MAX_GROUP_BINDING_LEN, MAX_GROUP_BINDINGS, MAX_GROUP_NAME_LEN, MAX_GROUP_NODES,
    MAX_NODE_ID_LEN, MAX_OUTBOUND_GROUPS, OutagePolicy, OutboundGroup, OutboundGroupError,
    OutboundGroupKind, OutboundGroupSpec, OutboundGroupStrategy,
};
use crate::strict_json::is_valid_identifier_slug;

#[derive(Debug, Default)]
pub struct OutboundGroupStore {
    groups: VecMap<String, OutboundGroup>,
    rr_cursor: AtomicU64,
}

impl OutboundGroupStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn upsert_group(
        &mut self,
        spec: OutboundGroupSpec,
    ) -> Result<OutboundGroup, OutboundGroupError> {
        if !is_valid_identifier_slug(&spec.group_id) {
            return Err(OutboundGroupError::InvalidGroupId(sanitize_err_snippet(
                &spec.group_id,
            )));
        }
        let kind = if spec.group_id == EPHEMERAL_POOL_GROUP_ID {
            OutboundGroupKind::EphemeralPool
        } else {
            OutboundGroupKind::Named
        };
        let name = sanitize_group_name(&spec.name)?;
        let node_ids = sanitize_node_pool(&spec.group_id, &spec.node_ids)?;
        if !self.groups.contains_key(&spec.group_id) && self.groups.len() >= MAX_OUTBOUND_GROUPS {
            return Err(OutboundGroupError::TooManyGroups);
        }
        let bindings = if spec.bindings.is_empty() {
            self.groups
                .get(&spec.group_id)
                .map(|g| g.bindings.clone())
                .unwrap_or_default()
        } else {
            sanitize_group_bindings(&spec.group_id, &spec.bindings)?
        };
        let group = OutboundGroup {
            group_id: spec.group_id.clone(),
            name,
            kind,
            enabled: spec.enabled,
            node_ids,
            strategy: spec.strategy,
            outage_policy: spec.outage_policy,
            bindings,
            updated_at_ms: now_unix_ms(),
        };
        self.groups.insert(spec.group_id, group.clone());
        Ok(group)
    }

    pub fn select_ephemeral_pool(
        &mut self,
        node_ids: Vec<String>,
        strategy: OutboundGroupStrategy,
        outage_policy: OutagePolicy,
        enabled: bool,
    ) -> Result<OutboundGroup, OutboundGroupError> {
        self.upsert_group(OutboundGroupSpec {
            group_id: EPHEMERAL_POOL_GROUP_ID.to_string(),
            name: EPHEMERAL_POOL_DISPLAY_NAME.to_string(),
            enabled,
            node_ids,
            strategy,
            outage_policy,
            bindings: Vec::new(),
        })
    }

    pub fn toggle_group(
        &mut self,
        group_id: &str,
        enabled: bool,
    ) -> Result<OutboundGroup, OutboundGroupError> {
        if !is_valid_identifier_slug(group_id) {
            return Err(OutboundGroupError::InvalidGroupId(sanitize_err_snippet(
                group_id,
            )));
        }
        let group = self
            .groups
            .get_mut(group_id)
            .ok_or_else(|| OutboundGroupError::GroupNotFound(group_id.to_string()))?;
        group.enabled = enabled;
        group.updated_at_ms = now_unix_ms();
        Ok(group.clone())
    }

    pub fn delete_group(&mut self, group_id: &str) -> Result<OutboundGroup, OutboundGroupError> {
        if !is_valid_identifier_slug(group_id) {
            return Err(OutboundGroupError::InvalidGroupId(sanitize_err_snippet(
                group_id,
            )));
        }
        self.groups
            .remove(group_id)
            .ok_or_else(|| OutboundGroupError::GroupNotFound(group_id.to_string()))
    }

    pub fn get_group(&self, group_id: &str) -> Option<&OutboundGroup> {
        self.groups.get(group_id)
    }

    pub fn list_groups(&self) -> Vec<OutboundGroup> {
        self.groups.values().cloned().collect()
    }

    pub fn active_groups(&self) -> Vec<&OutboundGroup> {
        self.groups.values().filter(|g| g.enabled).collect()
    }

    pub fn count_healthy_in_group_at(
        &self,
        group_id: &str,
        scorer: &AdaptiveNodeScorer,
        available_nodes: &[OutboundNode],
        now: Instant,
    ) -> usize {
        self.groups
            .get(group_id)
            .map(|g| collect_runnable_pool_nodes(&g.node_ids, scorer, available_nodes, now).len())
            .unwrap_or(0)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn select_node_at(
        &self,
        group_id: &str,
        scorer: &AdaptiveNodeScorer,
        available_nodes: &[OutboundNode],
        latency_cache: &HashMap<String, u64>,
        default_outbound: Option<&str>,
        flow_key: Option<&str>,
        now: Instant,
    ) -> Result<GroupSelectionOutcome, OutboundGroupError> {
        let group = self
            .groups
            .get(group_id)
            .ok_or_else(|| OutboundGroupError::GroupNotFound(group_id.to_string()))?;
        if !group.enabled {
            return Err(OutboundGroupError::GroupDisabled(group_id.to_string()));
        }
        let runnable = collect_runnable_pool_nodes(&group.node_ids, scorer, available_nodes, now);
        if runnable.is_empty() {
            let clean_default = default_outbound
                .map(str::trim)
                .filter(|s| is_healthy_routable_node(s, scorer, available_nodes, now));
            return Ok(match (group.outage_policy, clean_default) {
                (OutagePolicy::FallbackDefault, Some(fallback)) => {
                    GroupSelectionOutcome::FallbackToDefault {
                        group_id: group.group_id.clone(),
                        group_name: group.name.clone(),
                        selected_node: fallback.to_string(),
                        reason: "pool_all_unavailable_fallback_default",
                    }
                }
                _ => GroupSelectionOutcome::GroupAllUnavailable {
                    group_id: group.group_id.clone(),
                    group_name: group.name.clone(),
                    attempted_nodes: group.node_ids.clone(),
                    strict_hold: group.outage_policy == OutagePolicy::StrictHold,
                    can_switch_to_default: clean_default.is_some(),
                },
            });
        }
        let selected = match group.strategy {
            OutboundGroupStrategy::Fastest => {
                let picked = scorer
                    .select_with_hysteresis_at(&runnable, None, latency_cache, now)
                    .into_iter()
                    .find(|n| runnable.contains(n));
                if scorer.is_poisoned() {
                    return Ok(GroupSelectionOutcome::GroupAllUnavailable {
                        group_id: group.group_id.clone(),
                        group_name: group.name.clone(),
                        attempted_nodes: group.node_ids.clone(),
                        strict_hold: group.outage_policy == OutagePolicy::StrictHold,
                        can_switch_to_default: false,
                    });
                }
                picked.unwrap_or_else(|| runnable[0].clone())
            }
            OutboundGroupStrategy::Failover => runnable[0].clone(),
            OutboundGroupStrategy::LoadBalance => {
                let idx = match flow_key.filter(|k| !k.is_empty()) {
                    Some(key) => (fnv1a_64(key.as_bytes()) as usize) % runnable.len(),
                    None => {
                        (self.rr_cursor.fetch_add(1, Ordering::Relaxed) as usize) % runnable.len()
                    }
                };
                runnable[idx].clone()
            }
        };
        Ok(GroupSelectionOutcome::Selected {
            group_id: group.group_id.clone(),
            group_name: group.name.clone(),
            selected_node: selected,
            strategy: group.strategy,
            pool_size: group.node_ids.len(),
            healthy_in_pool: runnable.len(),
            constrained_to_pool: true,
        })
    }
}

pub(crate) fn is_healthy_routable_node(
    name: &str,
    scorer: &AdaptiveNodeScorer,
    available_nodes: &[OutboundNode],
    now: Instant,
) -> bool {
    if name.is_empty() || is_info_placeholder_name(name) || scorer.is_poisoned() {
        return false;
    }
    let Some(node) = available_nodes.iter().find(|n| n.name == name) else {
        return false;
    };
    if matches!(
        node.protocol,
        OutboundProtocol::Direct | OutboundProtocol::Reject
    ) || is_reserved_outbound_name(&node.name)
        || is_info_placeholder_node(node)
    {
        return false;
    }
    !scorer.is_quarantined_at(name, now)
        && scorer.circuit_state_at(name, now) != CircuitStateKind::Open
}

fn collect_runnable_pool_nodes(
    pool_node_ids: &[String],
    scorer: &AdaptiveNodeScorer,
    available_nodes: &[OutboundNode],
    now: Instant,
) -> Vec<String> {
    if scorer.is_poisoned() {
        return Vec::new();
    }
    pool_node_ids
        .iter()
        .filter(|name| is_healthy_routable_node(name, scorer, available_nodes, now))
        .cloned()
        .collect()
}

fn sanitize_group_name(raw: &str) -> Result<String, OutboundGroupError> {
    if raw.chars().any(char::is_control) {
        return Err(OutboundGroupError::InvalidGroupName(
            "name must not contain control characters".to_string(),
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_GROUP_NAME_LEN {
        return Err(OutboundGroupError::InvalidGroupName(format!(
            "name must be 1..={MAX_GROUP_NAME_LEN} bytes"
        )));
    }
    Ok(trimmed.to_string())
}

fn sanitize_node_pool(
    group_id: &str,
    raw_nodes: &[String],
) -> Result<Vec<String>, OutboundGroupError> {
    if raw_nodes.len() > MAX_GROUP_NODES {
        return Err(OutboundGroupError::TooManyNodes(group_id.to_string()));
    }
    let mut seen = HashSet::with_capacity(raw_nodes.len());
    let mut out = Vec::with_capacity(raw_nodes.len());
    for raw in raw_nodes {
        if raw.chars().any(char::is_control) {
            return Err(OutboundGroupError::InvalidNodeId(sanitize_err_snippet(raw)));
        }
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.len() > MAX_NODE_ID_LEN {
            return Err(OutboundGroupError::InvalidNodeId(sanitize_err_snippet(raw)));
        }
        if seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    if out.is_empty() {
        return Err(OutboundGroupError::EmptyNodePool(group_id.to_string()));
    }
    Ok(out)
}

fn sanitize_group_bindings(
    group_id: &str,
    raw_bindings: &[String],
) -> Result<Vec<String>, OutboundGroupError> {
    if raw_bindings.len() > MAX_GROUP_BINDINGS {
        return Err(OutboundGroupError::TooManyBindings(group_id.to_string()));
    }
    let mut seen = HashSet::with_capacity(raw_bindings.len());
    let mut out = Vec::with_capacity(raw_bindings.len());
    for raw in raw_bindings {
        if raw.chars().any(char::is_control) {
            return Err(OutboundGroupError::InvalidBinding(sanitize_err_snippet(
                raw,
            )));
        }
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.len() > MAX_GROUP_BINDING_LEN {
            return Err(OutboundGroupError::InvalidBinding(sanitize_err_snippet(
                raw,
            )));
        }
        if seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    Ok(out)
}

fn sanitize_err_snippet(raw: &str) -> String {
    raw.chars().filter(|c| !c.is_control()).take(32).collect()
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
