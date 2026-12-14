//! Liquid Mesh — Per-Destination Cascading Egress & Bidirectional Shortest/Fastest Path Engine.

use std::collections::{BTreeMap, HashSet};

use flx_core::{AntiSelfLockoutPins, GuardrailError, QosClass, extract_canonical_host};

use crate::liquid_eval::{
    Candidate, build_decision, collect_all_candidates, match_pinned_candidate,
};
use crate::liquid_graph::find_best_overlay_path;
use crate::liquid_status::{build_pinned_bypass, build_status_snapshot, build_unreachable};
pub use crate::liquid_types::{
    DEFAULT_HYSTERESIS_MARGIN_BPS, DEFAULT_MIN_HOLD_MS, DestinationPin, EgressAdvertisement,
    EgressTruth, LinkMetrics, LiquidAlternative, LiquidEdge, LiquidMedium, LiquidPeerNode,
    LiquidRouteDecision, LiquidRouteKind, LiquidStatusSnapshot, MAX_LIQUID_HOPS, OverlayPath,
    ShareEgressPolicy, TargetProbeMetric, UntrustedPeerDto, UpstreamProxyCandidate,
};

#[derive(Debug, Clone)]
struct CachedRoute {
    kind: LiquidRouteKind,
    hops: Vec<String>,
    selected_at_ms: u64,
}

fn canonical_host_lower(raw: &str) -> Result<String, GuardrailError> {
    Ok(extract_canonical_host(raw)?.to_ascii_lowercase())
}

/// Stateful Liquid Mesh engine managing trust-circle topology, egress ads, pins, and hysteresis.
#[derive(Debug)]
pub struct LiquidMeshEngine {
    local_node_id: String,
    peers: BTreeMap<String, LiquidPeerNode>,
    edges: Vec<LiquidEdge>,
    upstreams: BTreeMap<String, UpstreamProxyCandidate>,
    pins: BTreeMap<String, DestinationPin>,
    route_cache: BTreeMap<(String, QosClass), CachedRoute>,
    hysteresis_margin_bps: u32,
    min_hold_ms: u64,
    hysteresis_holds: u64,
    route_switches: u64,
}

impl LiquidMeshEngine {
    pub fn new(local_node_id: impl Into<String>) -> Self {
        let local_id = local_node_id.into();
        let mut peers = BTreeMap::new();
        peers.insert(
            local_id.clone(),
            LiquidPeerNode {
                node_id: local_id.clone(),
                pubkey_verified: true,
                egress: EgressAdvertisement::default(),
            },
        );
        Self {
            local_node_id: local_id,
            peers,
            edges: Vec::new(),
            upstreams: BTreeMap::new(),
            pins: BTreeMap::new(),
            route_cache: BTreeMap::new(),
            hysteresis_margin_bps: DEFAULT_HYSTERESIS_MARGIN_BPS,
            min_hold_ms: DEFAULT_MIN_HOLD_MS,
            hysteresis_holds: 0,
            route_switches: 0,
        }
    }

    pub fn with_hysteresis(mut self, margin_bps: u32, min_hold_ms: u64) -> Self {
        self.hysteresis_margin_bps = margin_bps.min(9_500);
        self.min_hold_ms = min_hold_ms;
        self
    }

    pub fn local_node_id(&self) -> &str {
        &self.local_node_id
    }

    pub fn set_local_egress(&mut self, egress: EgressAdvertisement) {
        if let Some(local) = self.peers.get_mut(&self.local_node_id) {
            local.egress = egress;
        }
    }

    pub fn set_share_egress(&mut self, policy: ShareEgressPolicy) {
        if let Some(local) = self.peers.get_mut(&self.local_node_id) {
            local.egress.share_egress = policy;
        }
    }

    pub fn share_egress(&self) -> ShareEgressPolicy {
        self.peers
            .get(&self.local_node_id)
            .map(|p| p.egress.share_egress)
            .unwrap_or(ShareEgressPolicy::Auto)
    }

    pub fn upsert_peer(&mut self, peer: LiquidPeerNode) {
        self.peers.insert(peer.node_id.clone(), peer);
    }

    pub fn remove_peer(&mut self, node_id: &str) {
        if node_id == self.local_node_id {
            return;
        }
        self.peers.remove(node_id);
        self.edges.retain(|e| e.from != node_id && e.to != node_id);
    }

    pub fn upsert_edge(&mut self, edge: LiquidEdge) {
        if let Some(existing) = self
            .edges
            .iter_mut()
            .find(|e| e.from == edge.from && e.to == edge.to)
        {
            existing.metrics = edge.metrics;
        } else {
            self.edges.push(edge);
        }
    }

    pub fn upsert_bidirectional_edge(
        &mut self,
        a: impl Into<String>,
        b: impl Into<String>,
        metrics: LinkMetrics,
    ) {
        let (a_s, b_s) = (a.into(), b.into());
        self.upsert_edge(LiquidEdge {
            from: a_s.clone(),
            to: b_s.clone(),
            metrics: metrics.clone(),
        });
        self.upsert_edge(LiquidEdge {
            from: b_s,
            to: a_s,
            metrics,
        });
    }

    pub fn mark_edge_health(&mut self, from: &str, to: &str, healthy: bool) {
        for edge in &mut self.edges {
            if (edge.from == from && edge.to == to) || (edge.from == to && edge.to == from) {
                edge.metrics.healthy = healthy;
            }
        }
    }

    pub fn upsert_upstream(&mut self, upstream: UpstreamProxyCandidate) {
        self.upstreams.insert(upstream.name.clone(), upstream);
    }

    /// Purge stale upstream proxy candidates no longer present in `ControlPlane` (P2-4).
    pub fn retain_upstreams(&mut self, valid_names: &HashSet<String>) {
        self.upstreams.retain(|name, _| valid_names.contains(name));
    }

    /// Check whether `target_raw` currently holds an unexpired Human-owned destination pin.
    pub fn has_human_pin(&mut self, target_raw: &str, now_ms: u64) -> Result<bool, GuardrailError> {
        let host = canonical_host_lower(target_raw)?;
        self.prune_expired_pins(now_ms);
        Ok(self.pins.get(&host).is_some_and(|p| p.actor_is_human))
    }

    /// Pin a destination host using default `AntiSelfLockoutPins`.
    pub fn set_pin(
        &mut self,
        target_raw: &str,
        pinned_peer_id: Option<String>,
        actor_is_human: bool,
        ttl_ms: Option<u64>,
        now_ms: u64,
    ) -> Result<DestinationPin, GuardrailError> {
        let pins = AntiSelfLockoutPins::default();
        self.set_pin_with_pins(
            target_raw,
            pinned_peer_id,
            actor_is_human,
            ttl_ms,
            now_ms,
            &pins,
        )
    }

    /// Pin a destination host (`"local"`, `"upstream:<name>"`, or peer `node_id`).
    /// Normalizes host to ASCII lowercase and enforces Anti-Self-Lockout + 0ms Human preemption.
    pub fn set_pin_with_pins(
        &mut self,
        target_raw: &str,
        pinned_peer_id: Option<String>,
        actor_is_human: bool,
        ttl_ms: Option<u64>,
        now_ms: u64,
        anti_lockout_pins: &AntiSelfLockoutPins,
    ) -> Result<DestinationPin, GuardrailError> {
        let host = canonical_host_lower(target_raw)?;
        self.prune_expired_pins(now_ms);
        if !actor_is_human && anti_lockout_pins.is_pinned_host(&host) {
            return Err(GuardrailError::pinned(&host));
        }
        if !actor_is_human && self.pins.get(&host).is_some_and(|e| e.actor_is_human) {
            return Err(GuardrailError::tainted(
                "liquid.policy",
                "AI actor cannot override an active Human destination pin",
            ));
        }
        let pin = DestinationPin {
            target_host: host.clone(),
            pinned_peer_id,
            actor_is_human,
            expires_at_ms: ttl_ms.map(|t| now_ms.saturating_add(t)),
        };
        self.pins.insert(host, pin.clone());
        Ok(pin)
    }

    pub fn clear_pin(
        &mut self,
        target_raw: &str,
        actor_is_human: bool,
        now_ms: u64,
    ) -> Result<bool, GuardrailError> {
        let host = canonical_host_lower(target_raw)?;
        self.prune_expired_pins(now_ms);
        if !actor_is_human && self.pins.get(&host).is_some_and(|e| e.actor_is_human) {
            return Err(GuardrailError::tainted(
                "liquid.policy",
                "AI actor cannot clear an active Human destination pin",
            ));
        }
        Ok(self.pins.remove(&host).is_some())
    }

    /// 0ms Human preemption: immediately clears all AI-owned destination pins.
    pub fn preempt_ai_pins(&mut self) -> usize {
        let before = self.pins.len();
        self.pins.retain(|_, p| p.actor_is_human);
        before - self.pins.len()
    }

    /// Solve bidirectional shortest/fastest cycle-free peer-to-peer path inside the trust circle.
    pub fn find_best_peer_path(&self, from: &str, to: &str, qos: QosClass) -> Option<OverlayPath> {
        find_best_overlay_path(&self.peers, &self.edges, from, to, qos, MAX_LIQUID_HOPS)
    }

    /// Route an arbitrary destination using default `AntiSelfLockoutPins`.
    pub fn route_target(
        &mut self,
        target_raw: &str,
        qos: QosClass,
        now_ms: u64,
    ) -> Result<LiquidRouteDecision, GuardrailError> {
        let pins = AntiSelfLockoutPins::default();
        self.route_target_with_pins(target_raw, qos, now_ms, &pins)
    }

    /// Route `target_raw` for `qos`. Pinned Anti-Self-Lockout hosts (loopback / LLM endpoints)
    /// ALWAYS force `LiquidRouteKind::PinnedBypass` (local direct) and never detour remotely.
    pub fn route_target_with_pins(
        &mut self,
        target_raw: &str,
        qos: QosClass,
        now_ms: u64,
        anti_lockout_pins: &AntiSelfLockoutPins,
    ) -> Result<LiquidRouteDecision, GuardrailError> {
        let host = canonical_host_lower(target_raw)?;
        self.prune_expired_pins(now_ms);

        if anti_lockout_pins.is_pinned_host(&host) {
            return Ok(build_pinned_bypass(&self.local_node_id, host, qos));
        }

        let (eligible, alternatives) = collect_all_candidates(
            &self.local_node_id,
            &self.peers,
            &self.edges,
            &self.upstreams,
            &host,
            qos,
        );

        if let Some(pin) = self.pins.get(&host).cloned()
            && let Some(pinned) = match_pinned_candidate(&pin, &eligible, &self.local_node_id)
        {
            self.record_cache_entry(&host, qos, &pinned, now_ms);
            return Ok(build_decision(
                host,
                qos,
                &pinned,
                "destination_pinned",
                alternatives,
            ));
        }

        let Some(best) = eligible.first().cloned() else {
            self.route_cache.remove(&(host.clone(), qos));
            return Ok(build_unreachable(host, qos, alternatives));
        };

        let cache_key = (host.clone(), qos);
        if let Some(cached) = self.route_cache.get(&cache_key).cloned()
            && (cached.kind != best.kind || cached.hops != best.hops)
            && let Some(current) = eligible
                .iter()
                .find(|c| c.kind == cached.kind && c.hops == cached.hops)
            && current.truth <= best.truth
        {
            if now_ms.saturating_sub(cached.selected_at_ms) < self.min_hold_ms {
                self.hysteresis_holds += 1;
                return Ok(build_decision(
                    host,
                    qos,
                    current,
                    "hysteresis_hold_min_duration",
                    alternatives,
                ));
            }
            let keep_floor = current
                .score
                .saturating_mul(10_000u64.saturating_sub(self.hysteresis_margin_bps as u64));
            if best.score.saturating_mul(10_000) >= keep_floor {
                self.hysteresis_holds += 1;
                return Ok(build_decision(
                    host,
                    qos,
                    current,
                    "hysteresis_hold_margin",
                    alternatives,
                ));
            }
        }

        if self
            .route_cache
            .get(&cache_key)
            .is_some_and(|p| p.kind != best.kind || p.hops != best.hops)
        {
            self.route_switches += 1;
        }
        self.record_cache_entry(&host, qos, &best, now_ms);
        Ok(build_decision(
            host,
            qos,
            &best,
            best.reason_code,
            alternatives,
        ))
    }

    pub fn status_snapshot(&mut self, now_ms: u64) -> LiquidStatusSnapshot {
        self.prune_expired_pins(now_ms);
        build_status_snapshot(
            &self.local_node_id,
            self.share_egress(),
            &self.peers,
            &self.edges,
            self.route_cache.len(),
            self.pins.len(),
            self.hysteresis_holds,
            self.route_switches,
        )
    }

    fn prune_expired_pins(&mut self, now_ms: u64) {
        self.pins
            .retain(|_, pin| pin.expires_at_ms.is_none_or(|exp| exp > now_ms));
    }

    fn record_cache_entry(&mut self, host: &str, qos: QosClass, c: &Candidate, now_ms: u64) {
        self.route_cache.insert(
            (host.to_string(), qos),
            CachedRoute {
                kind: c.kind,
                hops: c.hops.clone(),
                selected_at_ms: now_ms,
            },
        );
    }
}
