//! Shared wire & domain types for Liquid Mesh (`crates/flx-mesh`).

use flx_core::QosClass;
use serde::{Deserialize, Serialize};

/// Hard hop cap for Liquid Mesh overlay cascades (prevents excessive latency & routing loops).
pub const MAX_LIQUID_HOPS: usize = 3;

/// Default hysteresis improvement margin (15% = 1500 bps) required to switch away from a healthy path.
pub const DEFAULT_HYSTERESIS_MARGIN_BPS: u32 = 1_500;

/// Default minimum hold window (3 seconds) before switching away from a still-healthy path.
pub const DEFAULT_MIN_HOLD_MS: u64 = 3_000;

/// Physical/overlay bearer medium observed on a Liquid Mesh hop.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum LiquidMedium {
    LanDirect,
    Ipv6Direct,
    #[default]
    P2pUdp,
    PeerRelay,
    #[serde(alias = "relay_443")]
    Relay443,
}

impl LiquidMedium {
    pub const ALL: [Self; 5] = [
        Self::LanDirect,
        Self::Ipv6Direct,
        Self::P2pUdp,
        Self::PeerRelay,
        Self::Relay443,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LanDirect => "lan_direct",
            Self::Ipv6Direct => "ipv6_direct",
            Self::P2pUdp => "p2p_udp",
            Self::PeerRelay => "peer_relay",
            Self::Relay443 => "relay443",
        }
    }

    pub const fn rank_penalty(self) -> u64 {
        match self {
            Self::LanDirect => 0,
            Self::Ipv6Direct => 5,
            Self::P2pUdp => 15,
            Self::PeerRelay => 40,
            Self::Relay443 => 120,
        }
    }
}

/// Real measured metrics on a directed overlay edge between two paired nodes.
/// RSI #06 / L-017: Serialize-only (never blindly deserialized from untrusted JSON).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LinkMetrics {
    pub connect_rtt_ms: u32,
    /// RFC 3550 EWMA interarrival jitter estimate in milliseconds.
    pub jitter_ms: u32,
    /// Packet loss in basis points (`0..=10_000`, where `100` = `1.00%`).
    pub loss_bps: u16,
    pub throughput_kbps: u32,
    pub medium: LiquidMedium,
    pub verified_at_ms: u64,
    pub healthy: bool,
}

impl LinkMetrics {
    pub fn new(
        connect_rtt_ms: u32,
        jitter_ms: u32,
        loss_bps: u16,
        throughput_kbps: u32,
        medium: LiquidMedium,
        verified_at_ms: u64,
    ) -> Self {
        Self {
            connect_rtt_ms,
            jitter_ms,
            loss_bps: loss_bps.min(10_000),
            throughput_kbps,
            medium,
            verified_at_ms,
            healthy: true,
        }
    }

    /// Update RTT and RFC 3550 EWMA jitter (`J = J + (|D| - J) / 16`) from a new real RTT sample.
    pub fn observe_rtt_sample(&mut self, sample_rtt_ms: u32, observed_at_ms: u64) {
        let diff = self.connect_rtt_ms.abs_diff(sample_rtt_ms) as u64;
        self.jitter_ms = ((self.jitter_ms as u64 * 15 + diff) / 16) as u32;
        self.connect_rtt_ms = ((self.connect_rtt_ms as u64 * 7 + sample_rtt_ms as u64) / 8) as u32;
        self.verified_at_ms = observed_at_ms;
        self.healthy = true;
    }
}

/// End-to-end verified truth of an egress path (never fabricated without real measurement).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum EgressTruth {
    Verified,
    Degraded,
    #[default]
    Unreachable,
}

impl EgressTruth {
    pub const ALL: [Self; 3] = [Self::Verified, Self::Degraded, Self::Unreachable];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Degraded => "degraded",
            Self::Unreachable => "unreachable",
        }
    }

    pub const fn is_usable(self) -> bool {
        !matches!(self, Self::Unreachable)
    }
}

/// Sovereignty policy governing whether a paired device shares its verified internet egress.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ShareEgressPolicy {
    #[default]
    Auto,
    Always,
    Off,
}

impl ShareEgressPolicy {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Always, Self::Off];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Always => "always",
            Self::Off => "off",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "always" => Some(Self::Always),
            "off" => Some(Self::Off),
            _ => None,
        }
    }
}

/// Selected route family emitted by `LiquidMeshEngine`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiquidRouteKind {
    LocalDirect,
    PeerSingleHopEgress,
    PeerMultiHopCascade,
    UpstreamProxy,
    PinnedBypass,
    Unreachable,
}

impl LiquidRouteKind {
    pub const ALL: [Self; 6] = [
        Self::LocalDirect,
        Self::PeerSingleHopEgress,
        Self::PeerMultiHopCascade,
        Self::UpstreamProxy,
        Self::PinnedBypass,
        Self::Unreachable,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LocalDirect => "local_direct",
            Self::PeerSingleHopEgress => "peer_single_hop_egress",
            Self::PeerMultiHopCascade => "peer_multi_hop_cascade",
            Self::UpstreamProxy => "upstream_proxy",
            Self::PinnedBypass => "pinned_bypass",
            Self::Unreachable => "unreachable",
        }
    }
}

/// Per-target / per-domain real probe entry advertised by an egress node or upstream.
/// RSI #06 / L-017: Serialize-only to prevent untrusted JSON from forging verified probe truth.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TargetProbeMetric {
    /// Exact canonical host (`api-us.example`), suffix (`*.cn`), or `*`.
    pub target_pattern: String,
    pub rtt_ms: u32,
    pub jitter_ms: u32,
    pub loss_bps: u16,
    pub throughput_kbps: u32,
    pub truth: EgressTruth,
    pub verified_at_ms: u64,
}

/// Measured internet/destination egress capability advertised by a paired trust-circle device.
/// RSI #06 / L-017: Serialize-only to prevent untrusted JSON from forging verified egress state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EgressAdvertisement {
    pub can_reach_internet: bool,
    pub egress_truth: EgressTruth,
    pub share_egress: ShareEgressPolicy,
    pub metered_or_low_battery: bool,
    pub region_tags: Vec<String>,
    pub capability_tags: Vec<String>,
    pub target_metrics: Vec<TargetProbeMetric>,
    pub default_rtt_ms: u32,
    pub default_jitter_ms: u32,
    pub default_loss_bps: u16,
    pub default_throughput_kbps: u32,
}

impl Default for EgressAdvertisement {
    fn default() -> Self {
        Self {
            can_reach_internet: true,
            egress_truth: EgressTruth::Verified,
            share_egress: ShareEgressPolicy::Auto,
            metered_or_low_battery: false,
            region_tags: Vec::new(),
            capability_tags: Vec::new(),
            target_metrics: Vec::new(),
            default_rtt_ms: 25,
            default_jitter_ms: 4,
            default_loss_bps: 0,
            default_throughput_kbps: 100_000,
        }
    }
}

impl EgressAdvertisement {
    /// Offline/bridged node that has no direct internet reachability (relies on peer cascade).
    pub fn offline() -> Self {
        Self {
            can_reach_internet: false,
            egress_truth: EgressTruth::Unreachable,
            share_egress: ShareEgressPolicy::Auto,
            metered_or_low_battery: false,
            region_tags: Vec::new(),
            capability_tags: Vec::new(),
            target_metrics: Vec::new(),
            default_rtt_ms: 0,
            default_jitter_ms: 0,
            default_loss_bps: 10_000,
            default_throughput_kbps: 0,
        }
    }
}

/// Node in the sovereign Ed25519 trust-circle graph.
/// RSI #06 / L-017: Serialize-only; untrusted wire announcements must pass through `UntrustedPeerDto`
/// which forces `pubkey_verified = false`, `egress_truth = Unreachable`, and `share_egress = Off`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LiquidPeerNode {
    pub node_id: String,
    /// MUST be `true` (Ed25519 self-certifying paired peer) to participate in routing.
    pub pubkey_verified: bool,
    pub egress: EgressAdvertisement,
}

/// Zero-trust ingress DTO for untrusted peer metadata (RSI #06 / L-017).
/// Ignores any caller-supplied trust/verification claims and constructs a strictly unverified node.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct UntrustedPeerDto {
    pub node_id: String,
    #[serde(default)]
    pub region_tags: Vec<String>,
    #[serde(default)]
    pub capability_tags: Vec<String>,
}

impl UntrustedPeerDto {
    pub fn into_unverified_node(self) -> LiquidPeerNode {
        let mut egress = EgressAdvertisement::offline();
        egress.share_egress = ShareEgressPolicy::Off;
        egress.region_tags = self.region_tags;
        egress.capability_tags = self.capability_tags;
        LiquidPeerNode {
            node_id: self.node_id,
            pubkey_verified: false,
            egress,
        }
    }
}

/// Directed overlay edge between two paired nodes (Serialize-only, RSI #06).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LiquidEdge {
    pub from: String,
    pub to: String,
    pub metrics: LinkMetrics,
}

/// Solved cycle-free path across paired trust-circle nodes (Serialize-only, RSI #06).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OverlayPath {
    pub hops: Vec<String>,
    pub rtt_ms: u32,
    pub jitter_ms: u32,
    pub loss_bps: u16,
    pub throughput_kbps: u32,
    pub worst_medium: LiquidMedium,
    pub has_metered_or_low_battery: bool,
    pub score: u64,
}

/// Imported traditional VPN/proxy upstream candidate (Serialize-only, RSI #06).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpstreamProxyCandidate {
    pub name: String,
    pub region_tags: Vec<String>,
    pub metrics: LinkMetrics,
    pub truth: EgressTruth,
    pub target_metrics: Vec<TargetProbeMetric>,
}

/// Optional human or TTL-bounded AI destination pin (Serialize-only, RSI #06).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DestinationPin {
    pub target_host: String,
    pub pinned_peer_id: Option<String>,
    pub actor_is_human: bool,
    pub expires_at_ms: Option<u64>,
}

/// Evaluated candidate recorded for full explainability in `LiquidRouteDecision` (Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LiquidAlternative {
    pub kind: LiquidRouteKind,
    pub hops: Vec<String>,
    pub score: u64,
    pub estimated_rtt_ms: u32,
    pub estimated_jitter_ms: u32,
    pub estimated_throughput_kbps: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rejected_reason: Option<String>,
}

/// Explainable route decision returned by `liquid.route` RPC, CLI, and MCP (Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LiquidRouteDecision {
    pub target: String,
    pub qos_class: QosClass,
    pub selected_kind: LiquidRouteKind,
    pub hops: Vec<String>,
    pub estimated_rtt_ms: u32,
    pub estimated_jitter_ms: u32,
    pub estimated_throughput_kbps: u32,
    pub end_state_truth: EgressTruth,
    pub reason_code: String,
    pub alternatives_considered: Vec<LiquidAlternative>,
}

/// Read-only status snapshot returned by `liquid.status` RPC, CLI, and MCP (Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LiquidStatusSnapshot {
    pub local_node_id: String,
    pub share_egress: ShareEgressPolicy,
    pub paired_nodes_count: usize,
    pub verified_egress_count: usize,
    pub active_edges_count: usize,
    pub active_route_cache_count: usize,
    pub active_pins_count: usize,
    pub hysteresis_holds: u64,
    pub route_switches: u64,
    pub end_state_truth: EgressTruth,
}
