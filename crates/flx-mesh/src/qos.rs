//! Anti-Head-of-Line-Blocking Multi-QoS Isolated Scheduler (shared by `mgo`, `sen`, `ori`, `emo`).
//!
//! Guarantees:
//! 1. Strict priority precedence:
//!    `Signaling` > `ControlTunnel` > `RealtimeAv` > `SpatialSensor` > `DatabaseLongLived` > `BulkTransfer`.
//! 2. `RealtimeAv` (`mgo` 60fps AV) and `SpatialSensor` (`sen` 1D-4D spatial projection) use separate
//!    bounded drop-oldest ring buffers so real-time streams never accumulate multi-second bufferbloat.
//! 3. Anti-starvation weighted fair credit grants ensure `BulkTransfer` / `DatabaseLongLived`
//!    never starve permanently under sustained high-priority saturation.

use std::collections::VecDeque;

use flx_core::QosClass;
use serde::{Deserialize, Serialize};

/// Default high-priority burst threshold before granting an anti-starvation WFQ slot.
pub const DEFAULT_ANTI_STARVATION_BURST: usize = 16;
/// Hard queue cap on `Signaling` and `ControlTunnel` lanes to defeat OOM flooding.
pub const DEFAULT_CONTROL_LANE_CAP: usize = 1024;

/// Packet scheduled through the anti-HoL multi-QoS engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QosPacket {
    pub seq: u64,
    pub class: QosClass,
    pub payload: Vec<u8>,
}

/// Snapshot of scheduler telemetry proving HoL isolation, bounded dropping & anti-starvation.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct QosSchedulerStats {
    pub signaling_sent: u64,
    pub control_sent: u64,
    pub realtime_sent: u64,
    pub realtime_dropped_stale: u64,
    pub spatial_sent: u64,
    pub spatial_dropped_stale: u64,
    pub database_sent: u64,
    pub bulk_sent: u64,
    pub anti_starvation_grants: u64,
    pub realtime_queue_depth: usize,
    pub spatial_queue_depth: usize,
    pub bulk_queue_depth: usize,
}

/// Multi-queue strict-priority + drop-oldest + anti-starvation WFQ packet scheduler.
#[derive(Debug)]
pub struct QosPacketScheduler {
    signaling_q: VecDeque<QosPacket>,
    control_q: VecDeque<QosPacket>,
    realtime_q: VecDeque<QosPacket>,
    spatial_q: VecDeque<QosPacket>,
    database_q: VecDeque<QosPacket>,
    bulk_q: VecDeque<QosPacket>,
    realtime_cap: usize,
    bulk_cap: usize,
    anti_starvation_burst: usize,
    consecutive_high_priority: usize,
    stats: QosSchedulerStats,
}

impl Default for QosPacketScheduler {
    fn default() -> Self {
        Self::new(8, 1024)
    }
}

impl QosPacketScheduler {
    /// Create a scheduler with explicit bounded `realtime_cap` (applied to `RealtimeAv` and
    /// `SpatialSensor` independently) and `bulk_cap` backpressure bound.
    pub fn new(realtime_cap: usize, bulk_cap: usize) -> Self {
        Self::with_anti_starvation_burst(realtime_cap, bulk_cap, DEFAULT_ANTI_STARVATION_BURST)
    }

    /// Create a scheduler with custom anti-starvation burst threshold.
    pub fn with_anti_starvation_burst(
        realtime_cap: usize,
        bulk_cap: usize,
        anti_starvation_burst: usize,
    ) -> Self {
        let rt_cap = realtime_cap.max(1);
        Self {
            signaling_q: VecDeque::new(),
            control_q: VecDeque::new(),
            realtime_q: VecDeque::with_capacity(rt_cap),
            spatial_q: VecDeque::with_capacity(rt_cap),
            database_q: VecDeque::new(),
            bulk_q: VecDeque::new(),
            realtime_cap: rt_cap,
            bulk_cap: bulk_cap.max(1),
            anti_starvation_burst: anti_starvation_burst.max(1),
            consecutive_high_priority: 0,
            stats: QosSchedulerStats::default(),
        }
    }

    /// Enqueue a packet into its isolated QoS lane.
    /// Returns `true` if accepted, `false` if bulk queue rejected due to backpressure.
    /// For `RealtimeAv` and `SpatialSensor`, when full, drops the oldest stale frame to bound latency.
    pub fn enqueue(&mut self, pkt: QosPacket) -> bool {
        match pkt.class {
            QosClass::Signaling => {
                if self.signaling_q.len() >= DEFAULT_CONTROL_LANE_CAP {
                    return false;
                }
                self.signaling_q.push_back(pkt);
                true
            }
            QosClass::ControlTunnel => {
                if self.control_q.len() >= DEFAULT_CONTROL_LANE_CAP {
                    return false;
                }
                self.control_q.push_back(pkt);
                true
            }
            QosClass::RealtimeAv => {
                while self.realtime_q.len() >= self.realtime_cap {
                    self.realtime_q.pop_front();
                    self.stats.realtime_dropped_stale += 1;
                }
                self.realtime_q.push_back(pkt);
                self.stats.realtime_queue_depth = self.realtime_q.len();
                true
            }
            QosClass::SpatialSensor => {
                while self.spatial_q.len() >= self.realtime_cap {
                    self.spatial_q.pop_front();
                    self.stats.spatial_dropped_stale += 1;
                }
                self.spatial_q.push_back(pkt);
                self.stats.spatial_queue_depth = self.spatial_q.len();
                true
            }
            QosClass::DatabaseLongLived => {
                if self.database_q.len() >= self.bulk_cap {
                    return false;
                }
                self.database_q.push_back(pkt);
                true
            }
            QosClass::ObjectStream | QosClass::Bulk => {
                if self.bulk_q.len() >= self.bulk_cap {
                    return false;
                }
                self.bulk_q.push_back(pkt);
                self.stats.bulk_queue_depth = self.bulk_q.len();
                true
            }
        }
    }

    /// Dequeue the next packet obeying strict priority + anti-starvation fairness:
    /// `Signaling` > `ControlTunnel` > `RealtimeAv` > `SpatialSensor` > `DatabaseLongLived` > `Bulk`.
    pub fn dequeue_next(&mut self) -> Option<QosPacket> {
        let has_low = !self.database_q.is_empty() || !self.bulk_q.is_empty();
        if has_low && self.consecutive_high_priority >= self.anti_starvation_burst {
            self.consecutive_high_priority = 0;
            self.stats.anti_starvation_grants += 1;
            return self.pop_low_priority();
        }
        if let Some(pkt) = self.signaling_q.pop_front() {
            self.stats.signaling_sent += 1;
            self.consecutive_high_priority += 1;
            return Some(pkt);
        }
        if let Some(pkt) = self.control_q.pop_front() {
            self.stats.control_sent += 1;
            self.consecutive_high_priority += 1;
            return Some(pkt);
        }
        if let Some(pkt) = self.realtime_q.pop_front() {
            self.stats.realtime_sent += 1;
            self.stats.realtime_queue_depth = self.realtime_q.len();
            self.consecutive_high_priority += 1;
            return Some(pkt);
        }
        if let Some(pkt) = self.spatial_q.pop_front() {
            self.stats.spatial_sent += 1;
            self.stats.spatial_queue_depth = self.spatial_q.len();
            self.consecutive_high_priority += 1;
            return Some(pkt);
        }
        self.consecutive_high_priority = 0;
        self.pop_low_priority()
    }

    fn pop_low_priority(&mut self) -> Option<QosPacket> {
        if let Some(pkt) = self.database_q.pop_front() {
            self.stats.database_sent += 1;
            return Some(pkt);
        }
        if let Some(pkt) = self.bulk_q.pop_front() {
            self.stats.bulk_sent += 1;
            self.stats.bulk_queue_depth = self.bulk_q.len();
            return Some(pkt);
        }
        None
    }

    pub fn stats(&self) -> QosSchedulerStats {
        let mut s = self.stats.clone();
        s.realtime_queue_depth = self.realtime_q.len();
        s.spatial_queue_depth = self.spatial_q.len();
        s.bulk_queue_depth = self.bulk_q.len();
        s
    }

    pub fn pending_len(&self) -> usize {
        self.signaling_q.len()
            + self.control_q.len()
            + self.realtime_q.len()
            + self.spatial_q.len()
            + self.database_q.len()
            + self.bulk_q.len()
    }
}
