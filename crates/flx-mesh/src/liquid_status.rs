//! Status snapshot & terminal decision constructors for `LiquidMeshEngine`.

use std::collections::BTreeMap;

use flx_core::QosClass;

use crate::liquid_types::{
    EgressTruth, LiquidAlternative, LiquidEdge, LiquidPeerNode, LiquidRouteDecision,
    LiquidRouteKind, LiquidStatusSnapshot, ShareEgressPolicy,
};

pub(crate) fn build_pinned_bypass(
    local_node_id: &str,
    host: String,
    qos: QosClass,
) -> LiquidRouteDecision {
    LiquidRouteDecision {
        target: host,
        qos_class: qos,
        selected_kind: LiquidRouteKind::PinnedBypass,
        hops: vec![local_node_id.to_string()],
        estimated_rtt_ms: 0,
        estimated_jitter_ms: 0,
        estimated_throughput_kbps: 0,
        end_state_truth: EgressTruth::Verified,
        reason_code: "anti_self_lockout_pinned_bypass".to_string(),
        alternatives_considered: Vec::new(),
    }
}

pub(crate) fn build_unreachable(
    host: String,
    qos: QosClass,
    alternatives: Vec<LiquidAlternative>,
) -> LiquidRouteDecision {
    LiquidRouteDecision {
        target: host,
        qos_class: qos,
        selected_kind: LiquidRouteKind::Unreachable,
        hops: Vec::new(),
        estimated_rtt_ms: 0,
        estimated_jitter_ms: 0,
        estimated_throughput_kbps: 0,
        end_state_truth: EgressTruth::Unreachable,
        reason_code: "no_verified_path".to_string(),
        alternatives_considered: alternatives,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_status_snapshot(
    local_node_id: &str,
    share_egress: ShareEgressPolicy,
    peers: &BTreeMap<String, LiquidPeerNode>,
    edges: &[LiquidEdge],
    active_route_cache_count: usize,
    active_pins_count: usize,
    hysteresis_holds: u64,
    route_switches: u64,
) -> LiquidStatusSnapshot {
    let paired_nodes_count = peers.values().filter(|p| p.pubkey_verified).count();
    let is_usable = |p: &LiquidPeerNode, wanted: EgressTruth| {
        p.pubkey_verified
            && p.egress.can_reach_internet
            && p.egress.egress_truth == wanted
            && (p.node_id == local_node_id || p.egress.share_egress != ShareEgressPolicy::Off)
    };
    let verified_egress_count = peers
        .values()
        .filter(|p| is_usable(p, EgressTruth::Verified))
        .count();
    let end_state_truth = if verified_egress_count > 0 {
        EgressTruth::Verified
    } else if peers.values().any(|p| is_usable(p, EgressTruth::Degraded)) {
        EgressTruth::Degraded
    } else {
        EgressTruth::Unreachable
    };
    LiquidStatusSnapshot {
        local_node_id: local_node_id.to_string(),
        share_egress,
        paired_nodes_count,
        verified_egress_count,
        active_edges_count: edges.iter().filter(|e| e.metrics.healthy).count(),
        active_route_cache_count,
        active_pins_count,
        hysteresis_holds,
        route_switches,
        end_state_truth,
    }
}
