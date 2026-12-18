//! Public types and telemetry contracts for [`super::PathSwitchEngine`].

use serde::Serialize;

use super::udp::UdpProbeSample;

/// Strict LAN direct latency ceiling (`< 15ms` == `< 15_000us`).
pub const LAN_DIRECT_MAX_RTT_US: u64 = 15_000;
/// Strict LAN direct packet-loss ceiling (`< 1%` == `< 100 bps`).
pub const LAN_DIRECT_MAX_LOSS_BPS: u16 = 100;

/// Transport path tier managed by [`super::PathSwitchEngine`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PathTier {
    LanDirect,
    #[default]
    P2pPunch,
    RelayFallback,
}

impl PathTier {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LanDirect => "lan_direct",
            Self::P2pPunch => "p2p_punch",
            Self::RelayFallback => "relay_fallback",
        }
    }

    pub(super) const fn index(self) -> usize {
        match self {
            Self::LanDirect => 0,
            Self::P2pPunch => 1,
            Self::RelayFallback => 2,
        }
    }
}

/// Hysteresis and telemetry window configuration for [`super::PathSwitchEngine`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathSwitchConfig {
    pub lan_direct_max_rtt_us: u64,
    pub lan_direct_max_loss_bps: u16,
    pub lan_promote_streak: u32,
    pub demote_failure_streak: u32,
    pub degraded_rtt_us: u64,
    pub degraded_loss_bps: u16,
    pub min_dwell_samples: u32,
    pub max_rtt_window: usize,
    pub max_control_queue: usize,
}

impl Default for PathSwitchConfig {
    fn default() -> Self {
        Self {
            lan_direct_max_rtt_us: LAN_DIRECT_MAX_RTT_US,
            lan_direct_max_loss_bps: LAN_DIRECT_MAX_LOSS_BPS,
            lan_promote_streak: 3,
            demote_failure_streak: 3,
            degraded_rtt_us: 150_000,
            degraded_loss_bps: 500,
            min_dwell_samples: 2,
            max_rtt_window: 128,
            max_control_queue: 256,
        }
    }
}

/// One path probe observation ingested by [`super::PathSwitchEngine`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathProbeObservation {
    pub path: PathTier,
    pub rtt_us: Option<u64>,
    pub timed_out: bool,
    pub loss_rate_bps: u16,
}

impl PathProbeObservation {
    pub const fn success(path: PathTier, rtt_us: u64, loss_rate_bps: u16) -> Self {
        Self {
            path,
            rtt_us: Some(rtt_us),
            timed_out: false,
            loss_rate_bps,
        }
    }

    pub const fn timeout(path: PathTier) -> Self {
        Self {
            path,
            rtt_us: None,
            timed_out: true,
            loss_rate_bps: 10_000,
        }
    }

    pub const fn from_sample(path: PathTier, sample: &UdpProbeSample, loss_rate_bps: u16) -> Self {
        Self::success(path, sample.rtt_us, loss_rate_bps)
    }
}

/// Reliable control frame preserved across path switches with strictly monotonic `seq`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlFrame {
    pub seq: u64,
    pub path_epoch: u32,
    pub payload: Vec<u8>,
}

/// Outcome of evaluating one probe sample in [`super::PathSwitchEngine`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PathSwitchDecision {
    Steady {
        active_path: PathTier,
    },
    SuppressedFlap {
        active_path: PathTier,
        candidate: PathTier,
        streak: u32,
        required: u32,
    },
    Switched {
        from: PathTier,
        to: PathTier,
        path_epoch: u32,
        pending_control_retransmits: usize,
    },
}

/// Structured read-only probe & path-switch telemetry (RSI #06 Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PathSwitchTelemetry {
    pub active_path: PathTier,
    pub path_epoch: u32,
    pub p50_rtt_ms: u32,
    pub p99_rtt_ms: u32,
    pub p50_rtt_us: u64,
    pub p99_rtt_us: u64,
    pub loss_rate_bps: u16,
    pub switches: u64,
    pub flaps_suppressed: u64,
    pub next_control_seq: u64,
    pub pending_control_frames: usize,
    pub delivered_control_frames: u64,
}
