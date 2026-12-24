//! Types and RSI #06 `Serialize`-only wire views for sovereign mesh subscription sharing.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::config::{OutboundNode, OutboundProtocol, is_sensitive_transport_option_key};

pub const MAX_SUB_SHARE_REQUESTS: usize = 128;
pub const MAX_SUB_SHARE_GRANTS: usize = 128;

/// Owner approval decision mode for `mesh.sub_sync_respond`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubShareMode {
    NodesOnly,
    Full,
    Reject,
}

impl SubShareMode {
    pub const ALL: [Self; 3] = [Self::NodesOnly, Self::Full, Self::Reject];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NodesOnly => "nodes_only",
            Self::Full => "full",
            Self::Reject => "reject",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "nodes_only" => Some(Self::NodesOnly),
            "full" => Some(Self::Full),
            "reject" => Some(Self::Reject),
            _ => None,
        }
    }
}

/// Lifecycle state of a subscription sync request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubShareRequestState {
    Pending,
    ApprovedNodesOnly,
    ApprovedFull,
    Rejected,
    Revoked,
}

impl SubShareRequestState {
    pub const ALL: [Self; 5] = [
        Self::Pending,
        Self::ApprovedNodesOnly,
        Self::ApprovedFull,
        Self::Rejected,
        Self::Revoked,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::ApprovedNodesOnly => "approved_nodes_only",
            Self::ApprovedFull => "approved_full",
            Self::Rejected => "rejected",
            Self::Revoked => "revoked",
        }
    }
}

/// Redacted subscription summary for `mesh.sub_summaries` (RSI #06 `Serialize`-only).
/// Strictly exposes ONLY `group`, `node_count`, `auto_sync_eligible`, `shared_mode` — ZERO URL/Token/password!
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubSummaryView {
    pub group: String,
    pub node_count: usize,
    pub auto_sync_eligible: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared_mode: Option<SubShareMode>,
}

/// Sanitized node deliverable for `nodes_only` / `full` sharing (RSI #06 `Serialize`-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SharedNodeDeliverable {
    pub name: String,
    pub protocol: OutboundProtocol,
    pub server: String,
    pub port: u16,
    pub group: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub transport_options: BTreeMap<String, String>,
    pub origin_url_stripped: bool,
}

impl SharedNodeDeliverable {
    /// Build a strictly URL/token-stripped node deliverable for `nodes_only` sharing.
    pub fn from_outbound_node_stripped(node: &OutboundNode, group: &str) -> Self {
        let mut transport_options = BTreeMap::new();
        for (k, v) in &node.transport_options {
            if !is_stripped_share_key(k) && !contains_url_or_secret_value(v) {
                transport_options.insert(k.clone(), v.clone());
            }
        }
        Self {
            name: node.name.clone(),
            protocol: node.protocol,
            server: node.server.clone(),
            port: node.port,
            group: group.to_string(),
            transport_options,
            origin_url_stripped: true,
        }
    }
}

fn is_stripped_share_key(key: &str) -> bool {
    if is_sensitive_transport_option_key(key) {
        return true;
    }
    let norm = key.trim().to_ascii_lowercase().replace('-', "_");
    matches!(
        norm.as_str(),
        "url"
            | "sub_url"
            | "subscription_url"
            | "fetch_url"
            | "origin_url"
            | "url_host"
            | "sub_token"
    )
}

fn contains_url_or_secret_value(val: &str) -> bool {
    let lower = val.to_ascii_lowercase();
    lower.contains("http://")
        || lower.contains("https://")
        || lower.contains("token=")
        || lower.contains("password=")
        || lower.contains("secret=")
}

/// Wire view of a subscription share request (RSI #06 `Serialize`-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubShareRequestView {
    pub request_id: String,
    pub requester_peer_id: String,
    pub group: String,
    pub is_own_device: bool,
    pub auto_sync_eligible: bool,
    pub state: SubShareRequestState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<SubShareMode>,
    pub created_at_unix: u64,
    pub updated_at_unix: u64,
}

/// Wire view of an active subscription share grant (RSI #06 `Serialize`-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubShareGrantView {
    pub grant_id: String,
    pub peer_id: String,
    pub group: String,
    pub mode: SubShareMode,
    pub is_own_device: bool,
    pub delivered_node_names: Vec<String>,
    pub delivered_node_count: usize,
    pub url_stripped: bool,
    pub subscription_url_included: bool,
    pub granted_at_unix: u64,
}

/// Wire outcome returned by `mesh.sub_sync_respond` (RSI #06 `Serialize`-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubShareDeliveryView {
    pub request: SubShareRequestView,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grant: Option<SubShareGrantView>,
    pub delivered_nodes: Vec<SharedNodeDeliverable>,
    pub url_stripped: bool,
    pub subscription_url_included: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encrypted_sync_bundle: Option<String>,
}

/// Wire outcome returned by `mesh.sub_sync_revoke` (RSI #06 `Serialize`-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubShareRevokeOutcome {
    pub revoked_grant_ids: Vec<String>,
    pub cleared_delivered_nodes_count: usize,
    pub remaining_grants_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct SubShareRequestRecord {
    pub request_id: String,
    pub requester_peer_id: String,
    pub group: String,
    pub is_own_device: bool,
    pub state: SubShareRequestState,
    pub mode: Option<SubShareMode>,
    pub created_at_unix: u64,
    pub updated_at_unix: u64,
}

impl SubShareRequestRecord {
    pub fn to_view(&self) -> SubShareRequestView {
        SubShareRequestView {
            request_id: self.request_id.clone(),
            requester_peer_id: self.requester_peer_id.clone(),
            group: self.group.clone(),
            is_own_device: self.is_own_device,
            auto_sync_eligible: self.is_own_device,
            state: self.state,
            mode: self.mode,
            created_at_unix: self.created_at_unix,
            updated_at_unix: self.updated_at_unix,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct SubShareGrantRecord {
    pub grant_id: String,
    pub peer_id: String,
    pub group: String,
    pub mode: SubShareMode,
    pub is_own_device: bool,
    pub delivered_node_names: Vec<String>,
    pub url_stripped: bool,
    pub subscription_url_included: bool,
    pub granted_at_unix: u64,
}

impl SubShareGrantRecord {
    pub fn to_view(&self) -> SubShareGrantView {
        SubShareGrantView {
            grant_id: self.grant_id.clone(),
            peer_id: self.peer_id.clone(),
            group: self.group.clone(),
            mode: self.mode,
            is_own_device: self.is_own_device,
            delivered_node_count: self.delivered_node_names.len(),
            delivered_node_names: self.delivered_node_names.clone(),
            url_stripped: self.url_stripped,
            subscription_url_included: self.subscription_url_included,
            granted_at_unix: self.granted_at_unix,
        }
    }
}
