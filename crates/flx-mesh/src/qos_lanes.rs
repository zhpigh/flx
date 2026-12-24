//! Four-lane strict-priority + anti-starvation weighted fair queuing (WFQ) real-time dispatcher
//! for `mgo` (wireless HID/AV control) and `sen` (1D-4D spatial projection) coexisting with
//! full-speed `sovereign.transfer.v1` bulk file transfers.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use flx_core::QosClass;
use serde::{Deserialize, Serialize};

/// Canonical 4 high-priority real-time lanes plus background `BulkTransfer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QosLane {
    Signaling = 0,
    ControlTunnel = 1,
    RealtimeAv = 2,
    SpatialSensor = 3,
    BulkTransfer = 4,
}

impl QosLane {
    pub const ALL: [Self; 5] = [
        Self::Signaling,
        Self::ControlTunnel,
        Self::RealtimeAv,
        Self::SpatialSensor,
        Self::BulkTransfer,
    ];

    pub const fn from_qos_class(class: QosClass) -> Self {
        match class {
            QosClass::Signaling => Self::Signaling,
            QosClass::ControlTunnel => Self::ControlTunnel,
            QosClass::RealtimeAv => Self::RealtimeAv,
            QosClass::SpatialSensor => Self::SpatialSensor,
            QosClass::DatabaseLongLived | QosClass::ObjectStream | QosClass::Bulk => {
                Self::BulkTransfer
            }
        }
    }

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn is_realtime_bounded(self) -> bool {
        matches!(self, Self::RealtimeAv | Self::SpatialSensor)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Signaling => "signaling",
            Self::ControlTunnel => "control_tunnel",
            Self::RealtimeAv => "realtime_av",
            Self::SpatialSensor => "spatial_sensor",
            Self::BulkTransfer => "bulk_transfer",
        }
    }
}

/// Timestamped packet enqueued into the four-lane QoS engine.
#[derive(Debug, Clone)]
pub struct TimedQosPacket {
    pub seq: u64,
    pub lane: QosLane,
    pub class: QosClass,
    pub payload: Vec<u8>,
    pub enqueued_at: Instant,
}

/// Weighted fair anti-starvation policy for the 4+1 lanes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FourLanePolicy {
    /// Bounded drop-oldest ring depth for `RealtimeAv` and `SpatialSensor`.
    pub realtime_ring_cap: usize,
    /// Backpressure queue cap for `BulkTransfer`.
    pub bulk_cap: usize,
    /// Strict-priority weights `[Signaling, ControlTunnel, RealtimeAv, SpatialSensor, BulkTransfer]`.
    pub lane_weights: [u32; 5],
    /// Maximum age a queued lower-lane packet waits before triggering an anti-starvation grant.
    pub starvation_max_wait_ms: u64,
    /// Maximum consecutive high-priority dispatches before checking anti-starvation WFQ budget.
    pub max_high_priority_burst: u32,
}

impl Default for FourLanePolicy {
    fn default() -> Self {
        Self {
            realtime_ring_cap: 16,
            bulk_cap: 4096,
            lane_weights: [16, 12, 8, 6, 2],
            starvation_max_wait_ms: 25,
            max_high_priority_burst: 16,
        }
    }
}

/// Percentile latency summary in microseconds for a single lane.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaneLatencySummary {
    pub samples: usize,
    pub p50_us: u64,
    pub p95_us: u64,
    pub p99_us: u64,
    pub max_us: u64,
}

impl LaneLatencySummary {
    pub fn from_samples_us(samples: &[u64]) -> Self {
        if samples.is_empty() {
            return Self::default();
        }
        let mut sorted = samples.to_vec();
        flx_core::compact_sort(&mut sorted);
        let n = sorted.len();
        let at = |num: usize, den: usize| -> u64 {
            let idx = (n.saturating_sub(1) * num) / den;
            sorted[idx]
        };
        Self {
            samples: n,
            p50_us: at(50, 100),
            p95_us: at(95, 100),
            p99_us: at(99, 100),
            max_us: sorted[n - 1],
        }
    }
}

/// Aggregate telemetry snapshot across all 4 real-time lanes + `BulkTransfer`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FourLaneTelemetry {
    pub sent_per_lane: [u64; 5],
    pub dropped_stale_per_lane: [u64; 5],
    pub rejected_backpressure_bulk: u64,
    pub anti_starvation_grants: u64,
    pub queue_depth_per_lane: [usize; 5],
    pub latency_us: [LaneLatencySummary; 5],
}

/// Hard cap on `Signaling` and `ControlTunnel` queues to prevent unbounded OOM.
pub const DEFAULT_CONTROL_QUEUE_CAP: usize = 1024;

/// Real-time 4-lane strict-priority + anti-starvation WFQ scheduler with P99 latency telemetry.
#[derive(Debug)]
pub struct FourLaneQosScheduler {
    policy: FourLanePolicy,
    queues: [VecDeque<TimedQosPacket>; 5],
    sent_per_lane: [u64; 5],
    dropped_stale_per_lane: [u64; 5],
    rejected_backpressure_bulk: u64,
    anti_starvation_grants: u64,
    deficit_credits: [i32; 5],
    consecutive_high: u32,
    latency_samples_us: [Vec<u64>; 5],
}

impl Default for FourLaneQosScheduler {
    fn default() -> Self {
        Self::new(FourLanePolicy::default())
    }
}

impl FourLaneQosScheduler {
    pub fn new(policy: FourLanePolicy) -> Self {
        let rt_cap = policy.realtime_ring_cap.max(1);
        Self {
            policy,
            queues: [
                VecDeque::new(),
                VecDeque::new(),
                VecDeque::with_capacity(rt_cap),
                VecDeque::with_capacity(rt_cap),
                VecDeque::new(),
            ],
            sent_per_lane: [0; 5],
            dropped_stale_per_lane: [0; 5],
            rejected_backpressure_bulk: 0,
            anti_starvation_grants: 0,
            deficit_credits: [0; 5],
            consecutive_high: 0,
            latency_samples_us: [Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new()],
        }
    }

    /// Enqueue a packet with wall-clock timestamp `now`.
    pub fn enqueue_at(
        &mut self,
        seq: u64,
        class: QosClass,
        payload: Vec<u8>,
        now: Instant,
    ) -> bool {
        let lane = QosLane::from_qos_class(class);
        let idx = lane.index();
        if lane.is_realtime_bounded() {
            let cap = self.policy.realtime_ring_cap.max(1);
            while self.queues[idx].len() >= cap {
                self.queues[idx].pop_front();
                self.dropped_stale_per_lane[idx] += 1;
            }
        } else if lane == QosLane::BulkTransfer {
            if self.queues[idx].len() >= self.policy.bulk_cap.max(1) {
                self.rejected_backpressure_bulk += 1;
                return false;
            }
        } else if self.queues[idx].len() >= DEFAULT_CONTROL_QUEUE_CAP {
            return false;
        }
        self.queues[idx].push_back(TimedQosPacket {
            seq,
            lane,
            class,
            payload,
            enqueued_at: now,
        });
        true
    }

    pub fn enqueue(&mut self, seq: u64, class: QosClass, payload: Vec<u8>) -> bool {
        self.enqueue_at(seq, class, payload, Instant::now())
    }

    /// Dequeue next packet using strict priority (`Signaling` > `ControlTunnel` > `RealtimeAv` >
    /// `SpatialSensor` > `BulkTransfer`) with WFQ anti-starvation floor.
    pub fn dequeue_at(&mut self, now: Instant) -> Option<TimedQosPacket> {
        let starvation_wait = Duration::from_millis(self.policy.starvation_max_wait_ms);
        // 1. Check anti-starvation trigger for lower-priority lanes (`SpatialSensor` / `BulkTransfer`)
        if self.consecutive_high >= self.policy.max_high_priority_burst.max(1) {
            if let Some(lane) = self.pick_starved_wfq_lane(now, starvation_wait) {
                self.consecutive_high = 0;
                self.anti_starvation_grants += 1;
                return self.pop_lane(lane, now);
            }
        }
        // 2. Strict priority across all 5 lanes (Signaling -> ControlTunnel -> RealtimeAv -> SpatialSensor -> Bulk)
        for lane in QosLane::ALL {
            if !self.queues[lane.index()].is_empty() {
                if lane == QosLane::BulkTransfer {
                    self.consecutive_high = 0;
                } else {
                    self.consecutive_high = self.consecutive_high.saturating_add(1);
                }
                return self.pop_lane(lane, now);
            }
        }
        None
    }

    pub fn dequeue(&mut self) -> Option<TimedQosPacket> {
        self.dequeue_at(Instant::now())
    }

    fn pick_starved_wfq_lane(&mut self, now: Instant, max_wait: Duration) -> Option<QosLane> {
        let sp_idx = QosLane::SpatialSensor.index();
        let bk_idx = QosLane::BulkTransfer.index();
        let sp_non_empty = !self.queues[sp_idx].is_empty();
        let bk_non_empty = !self.queues[bk_idx].is_empty();
        if !sp_non_empty && !bk_non_empty {
            return None;
        }
        if !sp_non_empty {
            return Some(QosLane::BulkTransfer);
        }
        if !bk_non_empty {
            return Some(QosLane::SpatialSensor);
        }
        // Smooth Weighted Round-Robin (SWRR) honoring `lane_weights`:
        // prevents BulkTransfer starvation under sustained SpatialSensor load while
        // respecting SpatialSensor's real-time wait bound (`starvation_max_wait_ms / 2`).
        let w_sp = self.policy.lane_weights[sp_idx].max(1) as i32;
        let w_bk = self.policy.lane_weights[bk_idx].max(1) as i32;
        let sp_waited = self.queues[sp_idx].front().map_or(Duration::ZERO, |f| {
            now.saturating_duration_since(f.enqueued_at)
        });
        let bk_waited = self.queues[bk_idx].front().map_or(Duration::ZERO, |f| {
            now.saturating_duration_since(f.enqueued_at)
        });
        if sp_waited >= (max_wait / 2) && bk_waited < max_wait.saturating_mul(16) {
            return Some(QosLane::SpatialSensor);
        }
        let total = w_sp.saturating_add(w_bk);
        self.deficit_credits[sp_idx] = self.deficit_credits[sp_idx].saturating_add(w_sp);
        self.deficit_credits[bk_idx] = self.deficit_credits[bk_idx].saturating_add(w_bk);
        let pick_bulk = if self.deficit_credits[bk_idx] > self.deficit_credits[sp_idx] {
            true
        } else if self.deficit_credits[bk_idx] == self.deficit_credits[sp_idx] {
            bk_waited >= max_wait
        } else {
            false
        };
        if pick_bulk {
            self.deficit_credits[bk_idx] = self.deficit_credits[bk_idx].saturating_sub(total);
            Some(QosLane::BulkTransfer)
        } else {
            self.deficit_credits[sp_idx] = self.deficit_credits[sp_idx].saturating_sub(total);
            Some(QosLane::SpatialSensor)
        }
    }

    fn pop_lane(&mut self, lane: QosLane, now: Instant) -> Option<TimedQosPacket> {
        let idx = lane.index();
        let pkt = self.queues[idx].pop_front()?;
        self.sent_per_lane[idx] += 1;
        let latency_us = now.saturating_duration_since(pkt.enqueued_at).as_micros() as u64;
        if self.latency_samples_us[idx].len() < 16_384 {
            self.latency_samples_us[idx].push(latency_us);
        }
        Some(pkt)
    }

    pub fn pending_len(&self) -> usize {
        self.queues.iter().map(VecDeque::len).sum()
    }

    pub fn telemetry(&self) -> FourLaneTelemetry {
        let mut queue_depth_per_lane = [0usize; 5];
        let mut latency_us = [
            LaneLatencySummary::default(),
            LaneLatencySummary::default(),
            LaneLatencySummary::default(),
            LaneLatencySummary::default(),
            LaneLatencySummary::default(),
        ];
        for (i, depth) in queue_depth_per_lane.iter_mut().enumerate() {
            *depth = self.queues[i].len();
            latency_us[i] = LaneLatencySummary::from_samples_us(&self.latency_samples_us[i]);
        }
        FourLaneTelemetry {
            sent_per_lane: self.sent_per_lane,
            dropped_stale_per_lane: self.dropped_stale_per_lane,
            rejected_backpressure_bulk: self.rejected_backpressure_bulk,
            anti_starvation_grants: self.anti_starvation_grants,
            queue_depth_per_lane,
            latency_us,
        }
    }
}
