//! Value types, policies, and errors for `OutboundGroup` constrained exit pools.

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const EPHEMERAL_POOL_GROUP_ID: &str = "ephemeral_pool";
pub const EPHEMERAL_POOL_DISPLAY_NAME: &str = "Selected Pool";
pub const MAX_OUTBOUND_GROUPS: usize = 64;
pub const MAX_GROUP_NODES: usize = 128;
pub const MAX_GROUP_BINDINGS: usize = 64;
pub const MAX_GROUP_BINDING_LEN: usize = 128;
pub const MAX_GROUP_NAME_LEN: usize = 64;
pub const MAX_NODE_ID_LEN: usize = 128;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum OutboundGroupError {
    #[error("invalid group_id '{0}'")]
    InvalidGroupId(String),
    #[error("invalid group name: {0}")]
    InvalidGroupName(String),
    #[error("group '{0}' must contain at least one valid node_id")]
    EmptyNodePool(String),
    #[error("invalid node_id '{0}'")]
    InvalidNodeId(String),
    #[error("outbound group limit ({MAX_OUTBOUND_GROUPS}) reached")]
    TooManyGroups,
    #[error("group '{0}' exceeds maximum node count ({MAX_GROUP_NODES})")]
    TooManyNodes(String),
    #[error("group '{0}' exceeds maximum binding count ({MAX_GROUP_BINDINGS})")]
    TooManyBindings(String),
    #[error("invalid group binding '{0}'")]
    InvalidBinding(String),
    #[error("outbound group '{0}' not found")]
    GroupNotFound(String),
    #[error("outbound group '{0}' is disabled")]
    GroupDisabled(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutboundGroupStrategy {
    #[default]
    Fastest,
    Failover,
    LoadBalance,
}

impl OutboundGroupStrategy {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "fastest" | "url_test" | "url-test" => Some(Self::Fastest),
            "failover" | "fallback" => Some(Self::Failover),
            "load_balance" | "load-balance" => Some(Self::LoadBalance),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutagePolicy {
    #[default]
    StrictHold,
    FallbackDefault,
}

impl OutagePolicy {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "strict_hold" | "strict-hold" => Some(Self::StrictHold),
            "fallback_default" | "fallback-default" => Some(Self::FallbackDefault),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutboundGroupKind {
    #[default]
    Named,
    EphemeralPool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutboundGroupSpec {
    pub group_id: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub node_ids: Vec<String>,
    #[serde(default)]
    pub strategy: OutboundGroupStrategy,
    #[serde(default)]
    pub outage_policy: OutagePolicy,
    #[serde(default)]
    pub bindings: Vec<String>,
}

const fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutboundGroup {
    pub group_id: String,
    pub name: String,
    pub kind: OutboundGroupKind,
    pub enabled: bool,
    pub node_ids: Vec<String>,
    pub strategy: OutboundGroupStrategy,
    pub outage_policy: OutagePolicy,
    pub bindings: Vec<String>,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum GroupSelectionOutcome {
    Selected {
        group_id: String,
        group_name: String,
        selected_node: String,
        strategy: OutboundGroupStrategy,
        pool_size: usize,
        healthy_in_pool: usize,
        constrained_to_pool: bool,
    },
    FallbackToDefault {
        group_id: String,
        group_name: String,
        selected_node: String,
        reason: &'static str,
    },
    GroupAllUnavailable {
        group_id: String,
        group_name: String,
        attempted_nodes: Vec<String>,
        strict_hold: bool,
        can_switch_to_default: bool,
    },
}

impl GroupSelectionOutcome {
    pub fn selected_node(&self) -> Option<&str> {
        match self {
            Self::Selected { selected_node, .. }
            | Self::FallbackToDefault { selected_node, .. } => Some(selected_node.as_str()),
            Self::GroupAllUnavailable { .. } => None,
        }
    }

    pub const fn is_all_unavailable(&self) -> bool {
        matches!(self, Self::GroupAllUnavailable { .. })
    }
}

#[cfg(test)]
mod poison_tests {
    use std::collections::{BTreeMap, HashMap};
    use std::time::Instant;

    use crate::config::{OutboundNode, OutboundProtocol};
    use crate::routing::adaptive::{AdaptiveNodeScorer, CircuitStateKind};
    use crate::routing::multi_exit_planner::{MultiExitPlanner, MultiExitQuery};
    use crate::routing::outbound_group::{EPHEMERAL_POOL_GROUP_ID, OutboundGroupStore};

    use super::{GroupSelectionOutcome, OutagePolicy, OutboundGroupStrategy};

    fn test_node(name: &str) -> OutboundNode {
        OutboundNode {
            name: name.to_string(),
            protocol: OutboundProtocol::Shadowsocks,
            server: "203.0.113.10".to_string(),
            port: 443,
            credential_ref: Some("secret".to_string()),
            group: Some("sub-a".to_string()),
            transport_options: BTreeMap::new(),
            last_rtt_ms: None,
        }
    }

    #[test]
    fn p0_3_poisoned_adaptive_scorer_fails_closed_under_strict_hold_and_fallback() {
        let nodes = vec![test_node("n1"), test_node("n2"), test_node("default-ok")];
        let scorer = AdaptiveNodeScorer::new();
        let now = Instant::now();
        scorer.record_success_at("n1", 20, now);
        scorer.record_success_at("n2", 40, now);
        scorer.record_success_at("default-ok", 10, now);
        assert!(!scorer.is_poisoned());

        // Real StdMutex poisoning via panicking thread holding lock (zero mocks).
        scorer.poison_for_test();
        assert!(scorer.is_poisoned());
        assert!(scorer.is_quarantined_at("n1", now));
        assert_eq!(scorer.circuit_state_at("n1", now), CircuitStateKind::Open);
        assert!(!scorer.try_begin_attempt_at("n1", now));
        assert!(
            scorer
                .select_with_hysteresis_at(&["n1".into(), "n2".into()], None, &HashMap::new(), now)
                .is_empty()
        );

        let mut store = OutboundGroupStore::new();
        store
            .select_ephemeral_pool(
                vec!["n1".into(), "n2".into()],
                OutboundGroupStrategy::Fastest,
                OutagePolicy::StrictHold,
                true,
            )
            .unwrap();
        let outcome = store
            .select_node_at(
                EPHEMERAL_POOL_GROUP_ID,
                &scorer,
                &nodes,
                &HashMap::new(),
                Some("default-ok"),
                None,
                now,
            )
            .unwrap();
        assert!(matches!(
            outcome,
            GroupSelectionOutcome::GroupAllUnavailable {
                strict_hold: true,
                can_switch_to_default: false,
                ..
            }
        ));

        // Even under FallbackDefault, poisoned scorer fails closed instead of bypassing health checks.
        store
            .select_ephemeral_pool(
                vec!["n1".into(), "n2".into()],
                OutboundGroupStrategy::Fastest,
                OutagePolicy::FallbackDefault,
                true,
            )
            .unwrap();
        let fb = store
            .select_node_at(
                EPHEMERAL_POOL_GROUP_ID,
                &scorer,
                &nodes,
                &HashMap::new(),
                Some("default-ok"),
                None,
                now,
            )
            .unwrap();
        assert!(fb.is_all_unavailable());
        assert_eq!(fb.selected_node(), None);

        // MultiExitPlanner also fails closed when scorer is poisoned.
        let planner = MultiExitPlanner::new();
        let dec = planner.evaluate_at(
            &MultiExitQuery {
                domain: Some("example.com".to_string()),
                ..MultiExitQuery::default()
            },
            &store,
            &scorer,
            &nodes,
            &HashMap::new(),
            Some("default-ok"),
            now,
        );
        assert!(dec.blocked);
        assert_eq!(dec.resolved_outbound, None);
    }
}
