//! Liquid Mesh overlay graph QoS cost model and cycle-free shortest/fastest path solver
//! bounded by `MAX_LIQUID_HOPS = 3` and Ed25519 trust-circle admission.

use std::collections::BTreeMap;

use flx_core::QosClass;

use crate::liquid_types::{
    EgressAdvertisement, EgressTruth, LiquidEdge, LiquidMedium, LiquidPeerNode, MAX_LIQUID_HOPS,
    OverlayPath, ShareEgressPolicy, TargetProbeMetric,
};

const METERED_OR_LOW_BATTERY_PENALTY: u64 = 50_000;
const DEGRADED_TRUTH_PENALTY: u64 = 20_000;

/// Resolve per-target metrics on an egress advertisement (exact > longest suffix > `*` > default).
pub fn resolve_egress_for_target(
    egress: &EgressAdvertisement,
    canonical_host: &str,
) -> (u32, u32, u16, u32, EgressTruth) {
    if let Some(m) = find_best_target_metric(&egress.target_metrics, canonical_host) {
        return (
            m.rtt_ms,
            m.jitter_ms,
            m.loss_bps,
            m.throughput_kbps,
            m.truth,
        );
    }
    if !egress.can_reach_internet {
        return (0, 0, 10_000, 0, EgressTruth::Unreachable);
    }
    (
        egress.default_rtt_ms,
        egress.default_jitter_ms,
        egress.default_loss_bps,
        egress.default_throughput_kbps,
        egress.egress_truth,
    )
}

/// Match `canonical_host` against per-target probe entries (exact > longest suffix > `*`).
pub fn find_best_target_metric<'a>(
    metrics: &'a [TargetProbeMetric],
    canonical_host: &str,
) -> Option<&'a TargetProbeMetric> {
    let host = canonical_host.to_ascii_lowercase();
    let mut best: Option<(usize, &'a TargetProbeMetric)> = None;
    for m in metrics {
        let pat = m.target_pattern.trim().to_ascii_lowercase();
        let rank = if pat == host {
            usize::MAX
        } else if let Some(suf) = pat.strip_prefix("*.") {
            if host == suf || host.ends_with(&format!(".{suf}")) {
                suf.len() + 1
            } else {
                continue;
            }
        } else if pat == "*" {
            1
        } else {
            continue;
        };
        if best.is_none_or(|(prev_rank, _)| rank > prev_rank) {
            best = Some((rank, m));
        }
    }
    best.map(|(_, m)| m)
}

/// Combine independent packet loss probabilities in basis points: `1 - (1 - a)(1 - b)`.
pub fn combine_loss_bps(a: u16, b: u16) -> u16 {
    let inv_a = 10_000u64.saturating_sub(a.min(10_000) as u64);
    let inv_b = 10_000u64.saturating_sub(b.min(10_000) as u64);
    (10_000 - (inv_a * inv_b) / 10_000) as u16
}

/// Compute QoS-aware path cost (strictly lower = better).
#[allow(clippy::too_many_arguments)]
pub fn score_path(
    qos: QosClass,
    rtt_ms: u32,
    jitter_ms: u32,
    loss_bps: u16,
    throughput_kbps: u32,
    hop_count: usize,
    medium: LiquidMedium,
    metered_or_low_battery: bool,
    truth: EgressTruth,
) -> u64 {
    let rtt = rtt_ms as u64;
    let jit = jitter_ms as u64;
    let loss = loss_bps.min(10_000) as u64;
    let bw = throughput_kbps.max(1) as u64;
    let hops = hop_count as u64;

    let base = match qos {
        QosClass::Signaling | QosClass::ControlTunnel => rtt
            .saturating_mul(10)
            .saturating_add(jit.saturating_mul(45))
            .saturating_add(loss.saturating_mul(3))
            .saturating_add(hops.saturating_mul(80))
            .saturating_add(medium.rank_penalty())
            .saturating_add(2_000u64.saturating_sub(bw) / 4),
        QosClass::RealtimeAv | QosClass::SpatialSensor => rtt
            .saturating_mul(12)
            .saturating_add(jit.saturating_mul(60))
            .saturating_add(loss.saturating_mul(5))
            .saturating_add(hops.saturating_mul(90))
            .saturating_add(medium.rank_penalty())
            .saturating_add(4_000u64.saturating_sub(bw) / 4),
        QosClass::DatabaseLongLived => rtt
            .saturating_mul(8)
            .saturating_add(jit.saturating_mul(25))
            .saturating_add(loss.saturating_mul(6))
            .saturating_add(hops.saturating_mul(100))
            .saturating_add(medium.rank_penalty()),
        QosClass::ObjectStream | QosClass::Bulk => {
            // Throughput dominates: 100 Mbps -> 10_000, 10 Mbps -> 100_000, 1 Mbps -> 1_000_000
            let bw_cost = 1_000_000_000u64 / bw;
            bw_cost
                .saturating_add(rtt.saturating_mul(2))
                .saturating_add(jit.saturating_mul(2))
                .saturating_add(loss.saturating_mul(20))
                .saturating_add(hops.saturating_mul(500))
                .saturating_add(medium.rank_penalty().saturating_mul(2))
        }
    };

    let battery_pen = if metered_or_low_battery {
        METERED_OR_LOW_BATTERY_PENALTY
    } else {
        0
    };
    let truth_pen = match truth {
        EgressTruth::Verified => 0,
        EgressTruth::Degraded => DEGRADED_TRUTH_PENALTY,
        EgressTruth::Unreachable => u64::MAX / 4,
    };
    base.saturating_add(battery_pen).saturating_add(truth_pen)
}

/// Find the optimal cycle-free overlay path between two verified trust-circle nodes
/// bounded strictly by `max_hops.min(MAX_LIQUID_HOPS)`.
pub fn find_best_overlay_path(
    peers: &BTreeMap<String, LiquidPeerNode>,
    edges: &[LiquidEdge],
    src: &str,
    dst: &str,
    qos: QosClass,
    max_hops: usize,
) -> Option<OverlayPath> {
    if !peers.get(src).is_some_and(|p| p.pubkey_verified)
        || !peers.get(dst).is_some_and(|p| p.pubkey_verified)
    {
        return None;
    }
    if src == dst {
        return Some(OverlayPath {
            hops: vec![src.to_string()],
            rtt_ms: 0,
            jitter_ms: 0,
            loss_bps: 0,
            throughput_kbps: u32::MAX,
            worst_medium: LiquidMedium::LanDirect,
            has_metered_or_low_battery: false,
            score: 0,
        });
    }

    let hop_limit = max_hops.min(MAX_LIQUID_HOPS);
    // P1-1: Never admit intermediate transit nodes (`n != src && n != dst`) whose
    // `share_egress == ShareEgressPolicy::Off` into the overlay forwarding graph.
    let can_participate = |node_id: &str| {
        peers.get(node_id).is_some_and(|p| {
            p.pubkey_verified
                && (node_id == src
                    || node_id == dst
                    || p.egress.share_egress != ShareEgressPolicy::Off)
        })
    };
    let mut adj: BTreeMap<&str, Vec<&LiquidEdge>> = BTreeMap::new();
    for edge in edges {
        if !edge.metrics.healthy {
            continue;
        }
        if can_participate(&edge.from) && can_participate(&edge.to) {
            adj.entry(edge.from.as_str()).or_default().push(edge);
        }
    }

    let mut visited = vec![src.to_string()];
    let mut best: Option<OverlayPath> = None;
    dfs_overlay(
        peers,
        &adj,
        dst,
        qos,
        hop_limit,
        &mut visited,
        0,
        0,
        0,
        u32::MAX,
        LiquidMedium::LanDirect,
        false,
        &mut best,
    );
    best
}

#[allow(clippy::too_many_arguments)]
fn dfs_overlay(
    peers: &BTreeMap<String, LiquidPeerNode>,
    adj: &BTreeMap<&str, Vec<&LiquidEdge>>,
    dst: &str,
    qos: QosClass,
    hop_limit: usize,
    path: &mut Vec<String>,
    rtt_ms: u32,
    jitter_ms: u32,
    loss_bps: u16,
    min_bw_kbps: u32,
    worst_medium: LiquidMedium,
    metered_so_far: bool,
    best: &mut Option<OverlayPath>,
) {
    let hops_so_far = path.len() - 1;
    if hops_so_far >= hop_limit {
        return;
    }
    let Some(neighbors) = adj.get(path[hops_so_far].as_str()) else {
        return;
    };

    for edge in neighbors {
        if path.iter().any(|n| n == &edge.to) {
            continue;
        }
        let next_rtt = rtt_ms.saturating_add(edge.metrics.connect_rtt_ms);
        let next_jit = jitter_ms.saturating_add(edge.metrics.jitter_ms);
        let next_loss = combine_loss_bps(loss_bps, edge.metrics.loss_bps);
        let next_bw = min_bw_kbps.min(edge.metrics.throughput_kbps);
        let next_medium = worst_medium.max(edge.metrics.medium);
        let next_metered = metered_so_far
            || peers
                .get(&edge.to)
                .is_some_and(|p| p.egress.metered_or_low_battery);
        let next_hops = hops_so_far + 1;

        path.push(edge.to.clone());
        if edge.to == dst {
            let score = score_path(
                qos,
                next_rtt,
                next_jit,
                next_loss,
                next_bw,
                next_hops,
                next_medium,
                next_metered,
                EgressTruth::Verified,
            );
            let candidate = OverlayPath {
                hops: path.clone(),
                rtt_ms: next_rtt,
                jitter_ms: next_jit,
                loss_bps: next_loss,
                throughput_kbps: next_bw,
                worst_medium: next_medium,
                has_metered_or_low_battery: next_metered,
                score,
            };
            let is_better = best.as_ref().is_none_or(|prev| {
                (candidate.score, candidate.rtt_ms, &candidate.hops)
                    < (prev.score, prev.rtt_ms, &prev.hops)
            });
            if is_better {
                *best = Some(candidate);
            }
        } else if next_hops < hop_limit {
            dfs_overlay(
                peers,
                adj,
                dst,
                qos,
                hop_limit,
                path,
                next_rtt,
                next_jit,
                next_loss,
                next_bw,
                next_medium,
                next_metered,
                best,
            );
        }
        path.pop();
    }
}
