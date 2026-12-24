//! Value types, tier classification, configuration, and read-only wire views for `ProtocolLadder`.
//!
//! All wire-facing status structs & enums follow RSI #06 (Serialize-only).

use std::time::Duration;

use serde::Serialize;

use crate::config::{OutboundNode, OutboundProtocol};
use crate::routing::outbound_group_types::OutagePolicy;

pub const MAX_LADDER_SCOPES: usize = 64;
pub const DEFAULT_LADDER_SCOPE: &str = "global";
pub const DEFAULT_DEMOTE_THRESHOLD: u32 = 2;
pub const DEFAULT_QUIC_BLOCK_WEIGHT: u32 = 2;
pub const DEFAULT_RECOVERY_PROBES: u32 = 2;
pub const DEFAULT_LADDER_BASE_COOLDOWN: Duration = Duration::from_secs(30);
pub const DEFAULT_LADDER_MAX_COOLDOWN: Duration = Duration::from_secs(300);
pub const DEFAULT_LADDER_MIN_DWELL: Duration = Duration::from_secs(15);

/// Ordered anti-censorship protocol escalation tiers (highest throughput -> highest covertness).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProtocolTier {
    /// UDP/QUIC high-throughput protocols (Hysteria2, TUIC, MASQUE).
    QuicHighThroughput = 0,
    /// Stealth TCP with uTLS / Reality fingerprint mimicry (VLESS-Reality, AnyTLS).
    StealthTcpUtls = 1,
    /// Covert tunnel transports (Trojan, WS/gRPC/xhttp/httpupgrade, Shadowsocks/2022, VMess).
    CovertTunnel = 2,
    /// Last-resort fallback protocols (WireGuard, SOCKS5, HTTP CONNECT, SSH, enterprise VPNs).
    Fallback = 3,
}

impl ProtocolTier {
    pub const ALL: [Self; 4] = [
        Self::QuicHighThroughput,
        Self::StealthTcpUtls,
        Self::CovertTunnel,
        Self::Fallback,
    ];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::QuicHighThroughput => "quic_high_throughput",
            Self::StealthTcpUtls => "stealth_tcp_utls",
            Self::CovertTunnel => "covert_tunnel",
            Self::Fallback => "fallback",
        }
    }

    pub const fn next_lower(self) -> Option<Self> {
        match self {
            Self::QuicHighThroughput => Some(Self::StealthTcpUtls),
            Self::StealthTcpUtls => Some(Self::CovertTunnel),
            Self::CovertTunnel => Some(Self::Fallback),
            Self::Fallback => None,
        }
    }
}

/// Real data-plane / handshake failure signal driving smooth ladder demotion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LadderFailureSignal {
    QuicBlocked,
    DpiReset,
    TlsHandshakeTimeout,
    ConsecutiveTimeout,
    /// UDP rate-limiting or silent packet blackhole (fast-demotes UDP/QUIC tier).
    UdpThrottledOrBlackhole,
    /// DPI TCP RST or drop triggered specifically on TLS ClientHello SNI inspection.
    TlsSniReset,
    /// Confirmed active probing / endpoint fingerprinting block by censor.
    ActiveProbeBlocked,
}

impl LadderFailureSignal {
    /// Effective failure-streak weight contributed by this signal on `tier`.
    pub const fn weight_for_tier(self, tier: ProtocolTier, cfg: &LadderConfig) -> u32 {
        match self {
            Self::QuicBlocked | Self::UdpThrottledOrBlackhole
                if matches!(tier, ProtocolTier::QuicHighThroughput) =>
            {
                cfg.quic_block_weight
            }
            Self::ActiveProbeBlocked => cfg.demote_threshold,
            Self::QuicBlocked
            | Self::UdpThrottledOrBlackhole
            | Self::DpiReset
            | Self::TlsSniReset
            | Self::TlsHandshakeTimeout
            | Self::ConsecutiveTimeout => 1,
        }
    }
}

/// Lifecycle state of an individual protocol tier (RSI #06 Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LadderTierState {
    Active,
    Available,
    Cooldown,
    ProbeReady,
}

/// Tunable hysteresis, cooldown, and recovery parameters for `ProtocolLadder`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LadderConfig {
    pub demote_threshold: u32,
    pub quic_block_weight: u32,
    pub recovery_probes_required: u32,
    pub base_cooldown: Duration,
    pub max_cooldown: Duration,
    pub min_dwell_time: Duration,
    pub max_scopes: usize,
}

impl Default for LadderConfig {
    fn default() -> Self {
        Self {
            demote_threshold: DEFAULT_DEMOTE_THRESHOLD,
            quic_block_weight: DEFAULT_QUIC_BLOCK_WEIGHT,
            recovery_probes_required: DEFAULT_RECOVERY_PROBES,
            base_cooldown: DEFAULT_LADDER_BASE_COOLDOWN,
            max_cooldown: DEFAULT_LADDER_MAX_COOLDOWN,
            min_dwell_time: DEFAULT_LADDER_MIN_DWELL,
            max_scopes: MAX_LADDER_SCOPES,
        }
    }
}

impl LadderConfig {
    pub(crate) fn sanitized(self) -> Self {
        let max_cd = self
            .max_cooldown
            .clamp(Duration::from_secs(1), Duration::from_secs(86_400));
        let base_cd = self.base_cooldown.clamp(Duration::from_secs(1), max_cd);
        Self {
            demote_threshold: self.demote_threshold.max(1),
            quic_block_weight: self.quic_block_weight.max(1),
            recovery_probes_required: self.recovery_probes_required.max(1),
            base_cooldown: base_cd,
            max_cooldown: max_cd,
            min_dwell_time: self.min_dwell_time.min(Duration::from_secs(3600)),
            max_scopes: self.max_scopes.clamp(1, MAX_LADDER_SCOPES),
        }
    }

    pub(crate) fn compute_cooldown(&self, strike: u32) -> Duration {
        let exp = strike.saturating_sub(1).min(6);
        self.base_cooldown
            .saturating_mul(1u32 << exp)
            .min(self.max_cooldown)
    }
}

/// Result of recording a failure signal or recovery probe on `ProtocolLadder`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "transition", rename_all = "snake_case")]
pub enum LadderTransition {
    HeldByHysteresis {
        tier: ProtocolTier,
        failure_streak: u32,
        threshold: u32,
    },
    Demoted {
        from: ProtocolTier,
        to: ProtocolTier,
        signal: LadderFailureSignal,
        cooldown_secs: u64,
        all_tiers_degraded: bool,
    },
    HeldByCooldown {
        tier: ProtocolTier,
        cooldown_remaining_secs: u64,
    },
    ProbeProgress {
        tier: ProtocolTier,
        recovery_streak: u32,
        required: u32,
    },
    ProbeFailed {
        tier: ProtocolTier,
        cooldown_secs: u64,
    },
    Recovered {
        from: ProtocolTier,
        to: ProtocolTier,
    },
    Poisoned,
}

/// Result of selecting an outbound through `ProtocolLadder` with optional `StrictHold` pool boundary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum LadderSelectionOutcome {
    Selected {
        scope: String,
        selected_node: String,
        selected_tier: ProtocolTier,
        preferred_tier: ProtocolTier,
        degraded: bool,
        all_tiers_degraded: bool,
        constrained_to_pool: bool,
        last_demotion_reason: Option<LadderFailureSignal>,
    },
    StrictHoldPoolExhausted {
        scope: String,
        attempted_nodes: Vec<String>,
        strict_hold: bool,
        escaped_pool: bool,
        reason: &'static str,
    },
    FallbackDefault {
        scope: String,
        selected_node: String,
        reason: &'static str,
    },
    AllUnavailable {
        scope: String,
        reason: &'static str,
    },
}

impl LadderSelectionOutcome {
    pub fn selected_node(&self) -> Option<&str> {
        match self {
            Self::Selected { selected_node, .. } | Self::FallbackDefault { selected_node, .. } => {
                Some(selected_node.as_str())
            }
            Self::StrictHoldPoolExhausted { .. } | Self::AllUnavailable { .. } => None,
        }
    }
}

/// Per-tier read-only observability snapshot (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProtocolTierStatusView {
    pub tier: ProtocolTier,
    pub state: LadderTierState,
    pub failure_streak: u32,
    pub recovery_streak: u32,
    pub strike_count: u32,
    pub cooldown_remaining_secs: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_signal: Option<LadderFailureSignal>,
    pub available_nodes: Vec<String>,
}

/// Full read-only snapshot returned by `route.ladder_status` (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProtocolLadderStatusView {
    pub scope: String,
    pub active_tier: ProtocolTier,
    pub preferred_tier: ProtocolTier,
    pub degraded: bool,
    pub all_tiers_degraded: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_demotion_reason: Option<LadderFailureSignal>,
    pub transitions_count: u64,
    pub demotions_count: u64,
    pub recoveries_count: u64,
    pub strict_hold_enforced: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outage_policy: Option<OutagePolicy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected_node: Option<String>,
    pub selection: LadderSelectionOutcome,
    pub tiers: Vec<ProtocolTierStatusView>,
}

/// Classify an `OutboundNode` into its deterministic anti-censorship `ProtocolTier`.
pub fn classify_node_tier(node: &OutboundNode) -> ProtocolTier {
    match node.protocol {
        OutboundProtocol::Hysteria2 | OutboundProtocol::Tuic | OutboundProtocol::Masque => {
            ProtocolTier::QuicHighThroughput
        }
        OutboundProtocol::WireGuard if has_amnezia_wg_opts(node) => {
            ProtocolTier::QuicHighThroughput
        }
        OutboundProtocol::AnyTls => ProtocolTier::StealthTcpUtls,
        OutboundProtocol::Vless => {
            let is_reality = node
                .transport_options
                .get("reality")
                .is_some_and(|v| v.eq_ignore_ascii_case("true"))
                || node
                    .transport_options
                    .get("security")
                    .is_some_and(|v| v.eq_ignore_ascii_case("reality"));
            if is_reality {
                return ProtocolTier::StealthTcpUtls;
            }
            let net = node
                .transport_options
                .get("network")
                .or_else(|| node.transport_options.get("type"))
                .map(|s| s.trim().to_ascii_lowercase());
            let has_xhttp_opts = node.transport_options.contains_key("xhttp_path")
                || node.transport_options.contains_key("xhttp_mode");
            if has_xhttp_opts
                || matches!(
                    net.as_deref(),
                    Some("ws" | "websocket" | "grpc" | "xhttp" | "splithttp" | "httpupgrade")
                )
            {
                ProtocolTier::CovertTunnel
            } else {
                ProtocolTier::StealthTcpUtls
            }
        }
        OutboundProtocol::Trojan
        | OutboundProtocol::Shadowsocks
        | OutboundProtocol::Shadowsocks2022
        | OutboundProtocol::Vmess
        | OutboundProtocol::Snell
        | OutboundProtocol::NaiveProxy
        | OutboundProtocol::Mieru
        | OutboundProtocol::TrustTunnel => ProtocolTier::CovertTunnel,
        _ => ProtocolTier::Fallback,
    }
}

fn has_amnezia_wg_opts(node: &OutboundNode) -> bool {
    const AMNEZIA_KEYS: [&str; 9] = ["jc", "jmin", "jmax", "s1", "s2", "h1", "h2", "h3", "h4"];
    AMNEZIA_KEYS
        .iter()
        .any(|k| node.transport_options.contains_key(*k))
}
