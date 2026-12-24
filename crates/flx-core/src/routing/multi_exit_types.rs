//! Shared value types and pure matchers for the M:N concurrent multi-exit route planner.

use serde::{Deserialize, Serialize};

use crate::plane::ClientPlane;
use crate::routing::endpoint::{host_matches_exact, path_prefix_matches};
use crate::routing::outbound_group::{
    GroupSelectionOutcome, OutagePolicy, OutboundGroupKind, OutboundGroupStrategy,
};
use crate::routing::service_packs::lookup_service_pack;

pub const MAX_MULTI_EXIT_BINDINGS: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SourceSelector {
    App {
        name_or_bundle: String,
    },
    ServicePack {
        pack_id: String,
    },
    Domain {
        suffix: String,
    },
    ApiEndpoint {
        host: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        port: Option<u16>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path_prefix: Option<String>,
    },
    Circle {
        circle_id: String,
    },
    AiPlane,
    Any,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TargetRef {
    OutboundGroup { group_id: String },
    SingleNode { node_id: String },
    Circle { circle_id: String },
    Direct,
    Reject,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MultiExitBinding {
    pub binding_id: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_priority")]
    pub priority: u32,
    pub source: SourceSelector,
    pub target: TargetRef,
}

const fn default_true() -> bool {
    true
}

const fn default_priority() -> u32 {
    100
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CircleIsolationContext {
    pub cross_circle_allowed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cross_circle_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vpn_share_target_group: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vpn_share_denied_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MultiExitQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_process: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dst_port: Option<u16>,
    #[serde(default)]
    pub client_plane: ClientPlane,
    #[serde(default)]
    pub ai_actor: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub src_circle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dst_circle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow_key: Option<String>,
    /// Server-side authoritative isolation context derived from `CircleManager`.
    /// Never accepted from untrusted JSON (`skip_deserializing` + `deny_unknown_fields`).
    #[serde(skip_deserializing, default, skip_serializing_if = "Option::is_none")]
    pub isolation: Option<CircleIsolationContext>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum CrossCircleDecision {
    NotApplicable,
    SameCircle {
        circle_id: String,
    },
    AllowedByBridge {
        src_circle: String,
        dst_circle: String,
        reason: String,
    },
    Denied {
        src_circle: String,
        dst_circle: String,
        reason: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MultiExitDecision {
    pub matched_binding_id: Option<String>,
    pub target: TargetRef,
    pub resolved_outbound: Option<String>,
    pub group_selection: Option<GroupSelectionOutcome>,
    pub isolation_decision: CrossCircleDecision,
    pub blocked: bool,
    pub block_reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ActiveExitGroupSummary {
    pub group_id: String,
    pub name: String,
    pub kind: OutboundGroupKind,
    pub strategy: OutboundGroupStrategy,
    pub outage_policy: OutagePolicy,
    pub pool_size: usize,
    pub healthy_count: usize,
    pub binding_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BorrowedCircleSummary {
    pub circle_id: String,
    pub display_name: String,
    pub share_mode: String,
    pub target_group_id: String,
    pub exposes_subscription_secrets: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ActiveExitSummary {
    pub active_group_count: usize,
    pub borrowed_circle_count: usize,
    pub ephemeral_pool_active: bool,
    pub capsule_visible: bool,
    pub active_groups: Vec<ActiveExitGroupSummary>,
    pub borrowed_circles: Vec<BorrowedCircleSummary>,
}

pub(super) fn evaluate_isolation(query: &MultiExitQuery) -> CrossCircleDecision {
    match (&query.src_circle, &query.dst_circle) {
        (Some(src), Some(dst)) if src == dst => {
            if let Some(ref iso) = query.isolation
                && !iso.cross_circle_allowed
                && let Some(ref reason) = iso.cross_circle_reason
            {
                return CrossCircleDecision::Denied {
                    src_circle: src.clone(),
                    dst_circle: dst.clone(),
                    reason: reason.clone(),
                };
            }
            CrossCircleDecision::SameCircle {
                circle_id: src.clone(),
            }
        }
        (Some(src), Some(dst)) => {
            if let Some(ref iso) = query.isolation
                && iso.cross_circle_allowed
            {
                CrossCircleDecision::AllowedByBridge {
                    src_circle: src.clone(),
                    dst_circle: dst.clone(),
                    reason: iso
                        .cross_circle_reason
                        .clone()
                        .unwrap_or_else(|| "bridge_rule_matched".to_string()),
                }
            } else {
                let reason = query
                    .isolation
                    .as_ref()
                    .and_then(|i| i.cross_circle_reason.clone())
                    .unwrap_or_else(|| "cross_circle_hard_isolated".to_string());
                CrossCircleDecision::Denied {
                    src_circle: src.clone(),
                    dst_circle: dst.clone(),
                    reason,
                }
            }
        }
        _ => CrossCircleDecision::NotApplicable,
    }
}

pub(super) fn selector_matches(selector: &SourceSelector, query: &MultiExitQuery) -> bool {
    match selector {
        SourceSelector::App { name_or_bundle } => query
            .app_process
            .as_deref()
            .is_some_and(|p| p.eq_ignore_ascii_case(name_or_bundle)),
        SourceSelector::ServicePack { pack_id } => query
            .domain
            .as_deref()
            .zip(lookup_service_pack(pack_id))
            .is_some_and(|(dom, pack)| pack.domains.iter().any(|d| domain_matches_suffix(dom, d))),
        SourceSelector::Domain { suffix } => query
            .domain
            .as_deref()
            .is_some_and(|d| domain_matches_suffix(d, suffix)),
        SourceSelector::ApiEndpoint {
            host,
            port,
            path_prefix,
        } => {
            let host_ok = host_matches_exact(host, query.domain.as_deref(), None);
            let port_ok = port.is_none_or(|p| query.dst_port == Some(p));
            let path_ok = path_prefix.as_deref().is_none_or(|pref| {
                query
                    .api_path
                    .as_deref()
                    .is_some_and(|actual| path_prefix_matches(pref, actual))
            });
            host_ok && port_ok && path_ok
        }
        SourceSelector::Circle { circle_id } => {
            query.src_circle.as_deref() == Some(circle_id.as_str())
        }
        SourceSelector::AiPlane => query.ai_actor || query.client_plane == ClientPlane::Ori,
        SourceSelector::Any => true,
    }
}

fn domain_matches_suffix(domain: &str, suffix: &str) -> bool {
    let d = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    let s = suffix
        .trim()
        .trim_start_matches('.')
        .trim_end_matches('.')
        .to_ascii_lowercase();
    !d.is_empty() && !s.is_empty() && (d == s || d.ends_with(&format!(".{s}")))
}
