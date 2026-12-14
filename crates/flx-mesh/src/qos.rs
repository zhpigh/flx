//! Anti-Head-of-Line-Blocking Multi-QoS Isolated Scheduler (shared by `mgo`, `sen`, `ori`, `emo`).
//!
//! Guarantees:
//! 1. `ControlTunnel` has strict preemptive priority with zero head-of-line blocking from bulk streams.
//! 2. `RealtimeAv` & `SpatialSensor` use bounded drop-oldest ring buffers so 60fps real-time streams
//!    never build multi-second bufferbloat latency under congestion.
//! 3. `ObjectStream` & `Bulk` are isolated in separate low-priority queues and can never starve
//!    `ControlTunnel`, `Signaling`, `RealtimeAv`, or `DatabaseLongLived`.

use std::collections::VecDeque;

use flx_core::QosClass;
use serde::{Deserialize, Serialize};

/// Packet scheduled through the anti-HoL multi-QoS engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QosPacket {
    pub seq: u64,
    pub class: QosClass,
    pub payload: Vec<u8>,
}

/// Snapshot of scheduler telemetry proving HoL isolation & bounded real-time dropping.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct QosSchedulerStats {
    pub control_sent: u64,
    pub signaling_sent: u64,
    pub realtime_sent: u64,
    pub realtime_dropped_stale: u64,
    pub database_sent: u64,
    pub bulk_sent: u64,
    pub realtime_queue_depth: usize,
    pub bulk_queue_depth: usize,
}

/// Multi-queue strict-priority + drop-oldest anti-HoL packet scheduler.
#[derive(Debug)]
pub struct QosPacketScheduler {
    control_q: VecDeque<QosPacket>,
    signaling_q: VecDeque<QosPacket>,
    realtime_q: VecDeque<QosPacket>,
    database_q: VecDeque<QosPacket>,
    bulk_q: VecDeque<QosPacket>,
    realtime_cap: usize,
    bulk_cap: usize,
    stats: QosSchedulerStats,
}

impl Default for QosPacketScheduler {
    fn default() -> Self {
        Self::new(8, 1024)
    }
}

impl QosPacketScheduler {
    /// Create a scheduler with explicit bounded `realtime_cap` (e.g., 4–8 frames for 60fps)
    /// and `bulk_cap` backpressure bound.
    pub fn new(realtime_cap: usize, bulk_cap: usize) -> Self {
        Self {
            control_q: VecDeque::new(),
            signaling_q: VecDeque::new(),
            realtime_q: VecDeque::with_capacity(realtime_cap.max(1)),
            database_q: VecDeque::new(),
            bulk_q: VecDeque::new(),
            realtime_cap: realtime_cap.max(1),
            bulk_cap: bulk_cap.max(1),
            stats: QosSchedulerStats::default(),
        }
    }

    /// Enqueue a packet into its isolated QoS lane.
    /// Returns `true` if accepted, `false` if bulk queue rejected due to backpressure.
    /// For `RealtimeAv` / `SpatialSensor`, when full, drops the **oldest stale frame** to bound latency.
    pub fn enqueue(&mut self, pkt: QosPacket) -> bool {
        match pkt.class {
            QosClass::ControlTunnel => {
                self.control_q.push_back(pkt);
                true
            }
            QosClass::Signaling => {
                self.signaling_q.push_back(pkt);
                true
            }
            QosClass::RealtimeAv | QosClass::SpatialSensor => {
                while self.realtime_q.len() >= self.realtime_cap {
                    self.realtime_q.pop_front();
                    self.stats.realtime_dropped_stale += 1;
                }
                self.realtime_q.push_back(pkt);
                self.stats.realtime_queue_depth = self.realtime_q.len();
                true
            }
            QosClass::DatabaseLongLived => {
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

    /// Dequeue the next packet strictly obeying anti-HoL precedence:
    /// `ControlTunnel` > `Signaling` > `RealtimeAv/SpatialSensor` > `DatabaseLongLived` > `ObjectStream/Bulk`.
    pub fn dequeue_next(&mut self) -> Option<QosPacket> {
        if let Some(pkt) = self.control_q.pop_front() {
            self.stats.control_sent += 1;
            return Some(pkt);
        }
        if let Some(pkt) = self.signaling_q.pop_front() {
            self.stats.signaling_sent += 1;
            return Some(pkt);
        }
        if let Some(pkt) = self.realtime_q.pop_front() {
            self.stats.realtime_sent += 1;
            self.stats.realtime_queue_depth = self.realtime_q.len();
            return Some(pkt);
        }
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
        s.bulk_queue_depth = self.bulk_q.len();
        s
    }

    pub fn pending_len(&self) -> usize {
        self.control_q.len()
            + self.signaling_q.len()
            + self.realtime_q.len()
            + self.database_q.len()
            + self.bulk_q.len()
    }
}
