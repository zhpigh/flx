//! Candidate evaluation helpers for `LiquidMeshEngine` (local direct, trust-circle peer
//! single/multi-hop cascades, and imported legacy VPN/proxy upstream nodes).

use flx_core::VecMap;

use flx_core::QosClass;

use crate::liquid_graph::{
    combine_loss_bps, find_best_overlay_path, find_best_target_metric, resolve_egress_for_target,
    score_path,
};
use crate::liquid_types::{
    DestinationPin, EgressTruth, LiquidAlternative, LiquidEdge, LiquidMedium, LiquidPeerNode,
    LiquidRouteDecision, LiquidRouteKind, MAX_LIQUID_HOPS, ShareEgressPolicy,
    UpstreamProxyCandidate,
};

#[derive(Debug, Clone)]
pub(crate) struct Candidate {
    pub kind: LiquidRouteKind,
    pub hops: Vec<String>,
    pub score: u64,
    pub rtt_ms: u32,
    pub jitter_ms: u32,
    pub throughput_kbps: u32,
    pub truth: EgressTruth,
    pub reason_code: &'static str,
}

pub(crate) fn collect_all_candidates(
    local_node_id: &str,
    peers: &VecMap<String, LiquidPeerNode>,
    edges: &[LiquidEdge],
    upstreams: &VecMap<String, UpstreamProxyCandidate>,
    host: &str,
    qos: QosClass,
) -> (Vec<Candidate>, Vec<LiquidAlternative>) {
    let mut eligible = Vec::new();
    let mut alts = Vec::new();
    collect_local(local_node_id, peers, host, qos, &mut eligible, &mut alts);
    collect_peers(
        local_node_id,
        peers,
        edges,
        host,
        qos,
        &mut eligible,
        &mut alts,
    );
    collect_upstreams(
        local_node_id,
        peers,
        upstreams,
        host,
        qos,
        &mut eligible,
        &mut alts,
    );
    flx_core::compact_sort_by(&mut eligible, |a, b| {
        (a.score, a.rtt_ms, &a.hops).cmp(&(b.score, b.rtt_ms, &b.hops))
    });
    (eligible, alts)
}

fn collect_local(
    local_node_id: &str,
    peers: &VecMap<String, LiquidPeerNode>,
    host: &str,
    qos: QosClass,
    eligible: &mut Vec<Candidate>,
    alts: &mut Vec<LiquidAlternative>,
) {
    let Some(local) = peers.get(local_node_id) else {
        return;
    };
    let (rtt, jit, loss, bw, truth) = resolve_egress_for_target(&local.egress, host);
    let hops = vec![local_node_id.to_string()];
    if !truth.is_usable() {
        alts.push(rejected_alt(
            LiquidRouteKind::LocalDirect,
            hops,
            "local_direct_unreachable",
        ));
        return;
    }
    let score = score_path(
        qos,
        rtt,
        jit,
        loss,
        bw,
        0,
        LiquidMedium::LanDirect,
        false,
        truth,
    );
    alts.push(ok_alt(
        LiquidRouteKind::LocalDirect,
        hops.clone(),
        score,
        rtt,
        jit,
        bw,
    ));
    eligible.push(Candidate {
        kind: LiquidRouteKind::LocalDirect,
        hops,
        score,
        rtt_ms: rtt,
        jitter_ms: jit,
        throughput_kbps: bw,
        truth,
        reason_code: "local_direct_fastest",
    });
}

fn collect_peers(
    local_node_id: &str,
    peers: &VecMap<String, LiquidPeerNode>,
    edges: &[LiquidEdge],
    host: &str,
    qos: QosClass,
    eligible: &mut Vec<Candidate>,
    alts: &mut Vec<LiquidAlternative>,
) {
    for peer in peers.values() {
        if peer.node_id == local_node_id {
            continue;
        }
        let pair_hops = vec![local_node_id.to_string(), peer.node_id.clone()];
        if !peer.pubkey_verified {
            alts.push(rejected_alt(
                LiquidRouteKind::PeerSingleHopEgress,
                pair_hops,
                "unverified_peer",
            ));
            continue;
        }
        if peer.egress.share_egress == ShareEgressPolicy::Off {
            alts.push(rejected_alt(
                LiquidRouteKind::PeerSingleHopEgress,
                pair_hops,
                "share_egress_off",
            ));
            continue;
        }
        let (eg_rtt, eg_jit, eg_loss, eg_bw, eg_truth) =
            resolve_egress_for_target(&peer.egress, host);
        if !eg_truth.is_usable() {
            alts.push(rejected_alt(
                LiquidRouteKind::PeerSingleHopEgress,
                pair_hops,
                "egress_unreachable",
            ));
            continue;
        }
        let Some(ov) = find_best_overlay_path(
            peers,
            edges,
            local_node_id,
            &peer.node_id,
            qos,
            MAX_LIQUID_HOPS,
        ) else {
            alts.push(rejected_alt(
                LiquidRouteKind::PeerMultiHopCascade,
                pair_hops,
                "no_overlay_path_within_max_hops",
            ));
            continue;
        };
        let hop_count = ov.hops.len().saturating_sub(1);
        let kind = if hop_count <= 1 {
            LiquidRouteKind::PeerSingleHopEgress
        } else {
            LiquidRouteKind::PeerMultiHopCascade
        };
        let rtt = ov.rtt_ms.saturating_add(eg_rtt);
        let jit = ov.jitter_ms.saturating_add(eg_jit);
        let loss = combine_loss_bps(ov.loss_bps, eg_loss);
        let bw = ov.throughput_kbps.min(eg_bw);
        let path_metered = ov.has_metered_or_low_battery || peer.egress.metered_or_low_battery;
        let score = score_path(
            qos,
            rtt,
            jit,
            loss,
            bw,
            hop_count,
            ov.worst_medium,
            path_metered,
            eg_truth,
        );
        alts.push(ok_alt(kind, ov.hops.clone(), score, rtt, jit, bw));
        eligible.push(Candidate {
            kind,
            hops: ov.hops,
            score,
            rtt_ms: rtt,
            jitter_ms: jit,
            throughput_kbps: bw,
            truth: eg_truth,
            reason_code: if hop_count <= 1 {
                "peer_single_hop_fastest"
            } else {
                "peer_cascade_fastest"
            },
        });
    }
}

fn collect_upstreams(
    local_node_id: &str,
    peers: &VecMap<String, LiquidPeerNode>,
    upstreams: &VecMap<String, UpstreamProxyCandidate>,
    host: &str,
    qos: QosClass,
    eligible: &mut Vec<Candidate>,
    alts: &mut Vec<LiquidAlternative>,
) {
    let local_online = peers
        .get(local_node_id)
        .is_some_and(|p| p.egress.can_reach_internet);
    for up in upstreams.values() {
        let hops = vec![local_node_id.to_string(), format!("upstream:{}", up.name)];
        if !up.metrics.healthy || !up.truth.is_usable() {
            alts.push(rejected_alt(
                LiquidRouteKind::UpstreamProxy,
                hops,
                "upstream_unreachable",
            ));
            continue;
        }
        if !local_online && up.metrics.medium != LiquidMedium::LanDirect {
            alts.push(rejected_alt(
                LiquidRouteKind::UpstreamProxy,
                hops,
                "local_offline_cannot_reach_upstream",
            ));
            continue;
        }
        let (rtt, jit, loss, bw, truth) =
            if let Some(m) = find_best_target_metric(&up.target_metrics, host) {
                (
                    up.metrics.connect_rtt_ms.saturating_add(m.rtt_ms),
                    up.metrics.jitter_ms.saturating_add(m.jitter_ms),
                    combine_loss_bps(up.metrics.loss_bps, m.loss_bps),
                    up.metrics.throughput_kbps.min(m.throughput_kbps),
                    m.truth.max(up.truth),
                )
            } else {
                // When an upstream advertises specific target probes that do not cover `host`,
                // mark the unprobed host as Degraded so verified probed peers/local win.
                let fallback_truth =
                    if !up.target_metrics.is_empty() && up.truth == EgressTruth::Verified {
                        EgressTruth::Degraded
                    } else {
                        up.truth
                    };
                (
                    up.metrics.connect_rtt_ms,
                    up.metrics.jitter_ms,
                    up.metrics.loss_bps,
                    up.metrics.throughput_kbps,
                    fallback_truth,
                )
            };
        if !truth.is_usable() {
            alts.push(rejected_alt(
                LiquidRouteKind::UpstreamProxy,
                hops,
                "upstream_target_unreachable",
            ));
            continue;
        }
        let score = score_path(qos, rtt, jit, loss, bw, 1, up.metrics.medium, false, truth);
        alts.push(ok_alt(
            LiquidRouteKind::UpstreamProxy,
            hops.clone(),
            score,
            rtt,
            jit,
            bw,
        ));
        eligible.push(Candidate {
            kind: LiquidRouteKind::UpstreamProxy,
            hops,
            score,
            rtt_ms: rtt,
            jitter_ms: jit,
            throughput_kbps: bw,
            truth,
            reason_code: "upstream_proxy_fastest",
        });
    }
}

pub(crate) fn match_pinned_candidate(
    pin: &DestinationPin,
    eligible: &[Candidate],
    local_id: &str,
) -> Option<Candidate> {
    let target_peer = pin.pinned_peer_id.as_deref().unwrap_or("local");
    if target_peer == "local" || target_peer == local_id {
        eligible
            .iter()
            .find(|c| c.kind == LiquidRouteKind::LocalDirect)
            .cloned()
    } else {
        eligible
            .iter()
            .find(|c| c.hops.last().map(String::as_str) == Some(target_peer))
            .cloned()
    }
}

pub(crate) fn build_decision(
    target: String,
    qos_class: QosClass,
    c: &Candidate,
    reason_code: &str,
    alternatives_considered: Vec<LiquidAlternative>,
) -> LiquidRouteDecision {
    LiquidRouteDecision {
        target,
        qos_class,
        selected_kind: c.kind,
        hops: c.hops.clone(),
        estimated_rtt_ms: c.rtt_ms,
        estimated_jitter_ms: c.jitter_ms,
        estimated_throughput_kbps: c.throughput_kbps,
        end_state_truth: c.truth,
        reason_code: reason_code.to_string(),
        alternatives_considered,
    }
}

fn ok_alt(
    kind: LiquidRouteKind,
    hops: Vec<String>,
    score: u64,
    rtt: u32,
    jit: u32,
    bw: u32,
) -> LiquidAlternative {
    LiquidAlternative {
        kind,
        hops,
        score,
        estimated_rtt_ms: rtt,
        estimated_jitter_ms: jit,
        estimated_throughput_kbps: bw,
        rejected_reason: None,
    }
}

fn rejected_alt(kind: LiquidRouteKind, hops: Vec<String>, reason: &str) -> LiquidAlternative {
    LiquidAlternative {
        kind,
        hops,
        score: u64::MAX,
        estimated_rtt_ms: 0,
        estimated_jitter_ms: 0,
        estimated_throughput_kbps: 0,
        rejected_reason: Some(reason.to_string()),
    }
}
