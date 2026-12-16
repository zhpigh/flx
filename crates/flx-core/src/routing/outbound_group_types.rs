//! Value types, policies, and errors for `OutboundGroup` constrained exit pools.

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const EPHEMERAL_POOL_GROUP_ID: &str = "ephemeral_pool";
pub const EPHEMERAL_POOL_DISPLAY_NAME: &str = "Selected Pool";
pub const MAX_OUTBOUND_GROUPS: usize = 64;
pub const MAX_GROUP_NODES: usize = 128;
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
