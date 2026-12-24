//! Pure-integer EWMA network quality & ABR estimator, datagram/reliable transport mode
//! semantics, and seamless path-switching state machine (`lan_direct` <15ms / `p2p_punch` /
//! `relay_fallback`) for the `sovereign.stream.v1` L1 stream pipe.
//!
//! Zero floating-point arithmetic (zero NaN/Inf risk) and zero L7 media/codec parsing.

use serde::Serialize;

use super::types::{LaneDepths, StreamLane};

/// Strict RTT threshold (ms) below which `lan_direct` is preferred.
pub const LAN_DIRECT_MAX_RTT_MS: u32 = 15;
/// Hard ceiling for reported RTT probe samples (60 seconds).
pub const MAX_FEEDBACK_RTT_MS: u32 = 60_000;
/// Hard ceiling for reported jitter probe samples (30 seconds).
pub const MAX_FEEDBACK_JITTER_MS: u32 = 30_000;
/// Hard ceiling for packet loss in basis points (`10_000` == 100.00%).
pub const MAX_LOSS_RATE_BPS: u16 = 10_000;
/// Default throughput observation window (1 second).
pub const DEFAULT_FEEDBACK_WINDOW_MS: u32 = 1_000;
/// Hard ceiling for throughput observation window (60 seconds).
pub const MAX_FEEDBACK_WINDOW_MS: u32 = 60_000;
/// Hard ceiling for `acked_bytes` per feedback window (1 GB).
pub const MAX_FEEDBACK_ACKED_BYTES: u64 = 1_000_000_000;
/// Lower bound for recommended video/stream bitrate (300 kbps; never 0).
pub const MIN_BITRATE_KBPS: u32 = 300;
/// Initial default bitrate estimate prior to link probes (8 Mbps).
pub const DEFAULT_BITRATE_KBPS: u32 = 8_000;
/// Hard upper bound for estimated/recommended bitrate (100 Mbps; anti-overflow).
pub const MAX_BITRATE_KBPS: u32 = 100_000;
/// Maximum suggested FEC redundancy ratio in basis points (`5_000` == 50.00%).
pub const MAX_FEC_REDUNDANCY_BPS: u16 = 5_000;

/// Transport semantics mode for a `sovereign.stream.v1` session.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamTransportMode {
    /// `realtime_av`/`spatial_sensor` use unreliable datagram drop-oldest semantics (zero HoL
    /// blocking); `signaling`/`control_tunnel` remain reliable ordered with backpressure.
    #[default]
    DatagramHybrid,
    /// All four lanes use reliable ordered backpressure semantics.
    ReliableOnly,
}

impl StreamTransportMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DatagramHybrid => "datagram_hybrid",
            Self::ReliableOnly => "reliable_only",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "datagram_hybrid" => Some(Self::DatagramHybrid),
            "reliable_only" => Some(Self::ReliableOnly),
            _ => None,
        }
    }

    /// Returns `true` when `lane` runs in unreliable datagram (drop-oldest, zero HoL) mode.
    pub const fn is_unreliable_lane(self, lane: StreamLane) -> bool {
        matches!(self, Self::DatagramHybrid) && lane.is_drop_oldest()
    }

    /// Canonical delivery-semantics label for a given lane under this transport mode.
    pub const fn lane_delivery_label(self, lane: StreamLane) -> &'static str {
        if self.is_unreliable_lane(lane) {
            "unreliable_datagram"
        } else {
            "reliable_ordered"
        }
    }

    /// Snapshot of delivery semantics across all 4 lanes.
    pub const fn lane_delivery(self) -> LaneDeliveryModes {
        LaneDeliveryModes {
            signaling: self.lane_delivery_label(StreamLane::Signaling),
            control_tunnel: self.lane_delivery_label(StreamLane::ControlTunnel),
            spatial_sensor: self.lane_delivery_label(StreamLane::SpatialSensor),
            realtime_av: self.lane_delivery_label(StreamLane::RealtimeAv),
        }
    }
}

/// Per-lane delivery mode annotations (`unreliable_datagram` vs `reliable_ordered`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct LaneDeliveryModes {
    pub signaling: &'static str,
    pub control_tunnel: &'static str,
    pub spatial_sensor: &'static str,
    pub realtime_av: &'static str,
}

/// Active transport path selected by the seamless path-switching state machine.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamActivePath {
    LanDirect,
    #[default]
    P2pPunch,
    RelayFallback,
}

impl StreamActivePath {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LanDirect => "lan_direct",
            Self::P2pPunch => "p2p_punch",
            Self::RelayFallback => "relay_fallback",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "lan_direct" => Some(Self::LanDirect),
            "p2p_punch" => Some(Self::P2pPunch),
            "relay_fallback" => Some(Self::RelayFallback),
            _ => None,
        }
    }
}

/// Coarse congestion classification produced by the integer ABR estimator.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CongestionState {
    #[default]
    Healthy,
    Degraded,
    Congested,
}

impl CongestionState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Degraded => "degraded",
            Self::Congested => "congested",
        }
    }
}

/// Validated probe sample submitted to `stream.feedback`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamFeedbackInput {
    pub stream_id: String,
    pub rtt_ms: u32,
    pub jitter_ms: u32,
    pub loss_rate_bps: u16,
    pub acked_bytes: u64,
    pub window_ms: u32,
    pub probed_path: Option<StreamActivePath>,
    pub lan_available: Option<bool>,
    pub p2p_available: Option<bool>,
}

/// Pure-integer EWMA network quality & ABR state snapshot attached to every stream session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct StreamAbrSnapshot {
    pub samples: u64,
    pub ewma_rtt_ms: u32,
    pub ewma_jitter_ms: u32,
    pub ewma_loss_bps: u16,
    pub estimated_bandwidth_kbps: u32,
    pub recommended_bitrate_kbps: u32,
    pub congestion_state: CongestionState,
    pub fec_redundancy_bps: u16,
    pub last_feedback_at_ms: u64,
}

impl Default for StreamAbrSnapshot {
    fn default() -> Self {
        Self {
            samples: 0,
            ewma_rtt_ms: 0,
            ewma_jitter_ms: 0,
            ewma_loss_bps: 0,
            estimated_bandwidth_kbps: DEFAULT_BITRATE_KBPS,
            recommended_bitrate_kbps: DEFAULT_BITRATE_KBPS,
            congestion_state: CongestionState::Healthy,
            fec_redundancy_bps: 0,
            last_feedback_at_ms: 0,
        }
    }
}

impl StreamAbrSnapshot {
    /// Update EWMA quality, congestion state, AIMD bitrate, and FEC redundancy using
    /// strictly bounded integer arithmetic (zero floats, zero NaN, zero div-by-zero).
    pub fn apply_feedback(&mut self, input: &StreamFeedbackInput, now_ms: u64) {
        let loss = input.loss_rate_bps.min(MAX_LOSS_RATE_BPS);
        let window_ms = input.window_ms.max(1) as u128;
        let inst_bw: Option<u32> = if input.acked_bytes > 0 {
            let raw = (input.acked_bytes as u128).saturating_mul(8) / window_ms;
            Some(raw.clamp(MIN_BITRATE_KBPS as u128, MAX_BITRATE_KBPS as u128) as u32)
        } else {
            None
        };

        let first = self.samples == 0;
        if first {
            self.ewma_rtt_ms = input.rtt_ms;
            self.ewma_jitter_ms = input.jitter_ms;
            self.ewma_loss_bps = loss;
            self.estimated_bandwidth_kbps = inst_bw.unwrap_or(DEFAULT_BITRATE_KBPS);
        } else {
            self.ewma_rtt_ms = asym_ewma_u32(self.ewma_rtt_ms, input.rtt_ms);
            self.ewma_jitter_ms = asym_ewma_u32(self.ewma_jitter_ms, input.jitter_ms);
            self.ewma_loss_bps = if loss > self.ewma_loss_bps {
                (((self.ewma_loss_bps as u32) + (loss as u32) * 3) / 4) as u16
            } else {
                (((self.ewma_loss_bps as u32) + (loss as u32)) / 2) as u16
            };
            if let Some(bw) = inst_bw {
                self.estimated_bandwidth_kbps = if bw < self.estimated_bandwidth_kbps {
                    (((self.estimated_bandwidth_kbps as u64) + (bw as u64) * 3) / 4) as u32
                } else {
                    (((self.estimated_bandwidth_kbps as u64) * 3 + (bw as u64)) / 4) as u32
                };
            }
        }
        self.estimated_bandwidth_kbps = self
            .estimated_bandwidth_kbps
            .clamp(MIN_BITRATE_KBPS, MAX_BITRATE_KBPS);

        let instant_severe = loss >= 500 || input.rtt_ms >= 150 || input.jitter_ms >= 40;
        let instant_degraded = loss >= 150 || input.rtt_ms >= 80 || input.jitter_ms >= 20;
        let smoothed_severe =
            self.ewma_loss_bps >= 500 || self.ewma_rtt_ms >= 150 || self.ewma_jitter_ms >= 40;
        let smoothed_degraded =
            self.ewma_loss_bps >= 150 || self.ewma_rtt_ms >= 80 || self.ewma_jitter_ms >= 20;

        self.congestion_state = if instant_severe || (smoothed_severe && instant_degraded) {
            CongestionState::Congested
        } else if instant_degraded || (smoothed_degraded && loss >= 50) {
            CongestionState::Degraded
        } else if loss == 0 && input.rtt_ms < 80 && input.jitter_ms < 20 && self.ewma_loss_bps < 350
        {
            CongestionState::Healthy
        } else if smoothed_degraded {
            CongestionState::Degraded
        } else {
            CongestionState::Healthy
        };

        let eff_bw = inst_bw.map_or(self.estimated_bandwidth_kbps, |b| {
            b.min(self.estimated_bandwidth_kbps)
        });
        let prev = self.recommended_bitrate_kbps;
        self.recommended_bitrate_kbps = match self.congestion_state {
            CongestionState::Congested => {
                let cut_bps = (3_500u64 + ((loss as u64) * 2).min(2_000)).min(6_000);
                let aimd_cut = ((prev as u64) * (10_000 - cut_bps)) / 10_000;
                let bw_cap = ((eff_bw as u64) * 70) / 100;
                aimd_cut
                    .min(bw_cap)
                    .clamp(MIN_BITRATE_KBPS as u64, MAX_BITRATE_KBPS as u64) as u32
            }
            CongestionState::Degraded => {
                let aimd_cut = ((prev as u64) * 80) / 100;
                let bw_cap = ((eff_bw as u64) * 80) / 100;
                aimd_cut
                    .min(bw_cap)
                    .clamp(MIN_BITRATE_KBPS as u64, MAX_BITRATE_KBPS as u64) as u32
            }
            CongestionState::Healthy => {
                let target = (((self.estimated_bandwidth_kbps as u64) * 85) / 100)
                    .clamp(MIN_BITRATE_KBPS as u64, MAX_BITRATE_KBPS as u64)
                    as u32;
                if first {
                    target
                } else if prev < target {
                    let delta = target - prev;
                    let step = (delta / 4).max(250).min(delta);
                    prev.saturating_add(step)
                        .clamp(MIN_BITRATE_KBPS, MAX_BITRATE_KBPS)
                } else {
                    (((prev as u64) * 3 + (target as u64)) / 4)
                        .clamp(MIN_BITRATE_KBPS as u64, MAX_BITRATE_KBPS as u64)
                        as u32
                }
            }
        };

        let eff_loss = loss.max(self.ewma_loss_bps);
        self.fec_redundancy_bps =
            if loss < 50 && matches!(self.congestion_state, CongestionState::Healthy) {
                if self.ewma_loss_bps >= 200 { 200 } else { 0 }
            } else if eff_loss >= 100 {
                (((eff_loss as u32) * 25) / 10).clamp(500, MAX_FEC_REDUNDANCY_BPS as u32) as u16
            } else if !matches!(self.congestion_state, CongestionState::Healthy) {
                500
            } else {
                0
            };

        self.samples = self.samples.saturating_add(1);
        self.last_feedback_at_ms = now_ms;
    }
}

/// Seamless path-switching state tracked per stream session (preserves session ID & control frames).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StreamPathState {
    pub active_path: StreamActivePath,
    pub path_switches: u64,
    pub last_path_switch_ms: Option<u64>,
}

impl StreamPathState {
    /// Evaluate probe metrics and smoothly switch `active_path` when warranted.
    /// Returns `(previous_path, switched)`.
    pub fn evaluate_and_switch(
        &mut self,
        input: &StreamFeedbackInput,
        now_ms: u64,
    ) -> (StreamActivePath, bool) {
        let prev = self.active_path;
        let lan_ok = input.lan_available.unwrap_or(true)
            && input
                .probed_path
                .is_none_or(|p| p == StreamActivePath::LanDirect);
        let p2p_ok = input.p2p_available.unwrap_or(true);

        let next = if lan_ok
            && input.rtt_ms < LAN_DIRECT_MAX_RTT_MS
            && input.loss_rate_bps <= 100
            && input.jitter_ms <= 10
        {
            StreamActivePath::LanDirect
        } else if input.probed_path == Some(StreamActivePath::RelayFallback)
            || !p2p_ok
            || input.loss_rate_bps >= 500
            || input.rtt_ms >= 150
        {
            StreamActivePath::RelayFallback
        } else {
            StreamActivePath::P2pPunch
        };

        let switched = next != prev;
        if switched {
            self.active_path = next;
            self.path_switches = self.path_switches.saturating_add(1);
            self.last_path_switch_ms = Some(now_ms);
        }
        (prev, switched)
    }
}

/// Receipt returned by `stream.feedback`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StreamFeedbackReceipt {
    pub stream_id: String,
    pub circle_id: String,
    pub transport_mode: StreamTransportMode,
    pub previous_path: StreamActivePath,
    pub active_path: StreamActivePath,
    pub path_switched: bool,
    pub path_switches: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_path_switch_ms: Option<u64>,
    pub abr: StreamAbrSnapshot,
    pub lane_depths: LaneDepths,
}

fn asym_ewma_u32(prev: u32, curr: u32) -> u32 {
    let (p, c) = (prev as u64, curr as u64);
    let next = if c > p {
        (p + c * 3) / 4
    } else {
        (p * 3 + c) / 4
    };
    next.min(u32::MAX as u64) as u32
}
