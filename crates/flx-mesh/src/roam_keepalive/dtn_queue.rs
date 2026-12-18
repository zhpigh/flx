//! Bounded delay-tolerant outage queue (`DtnOutageQueue`) for `mgo`/`ori` zero-drop continuity.
//!
//! Guarantees:
//! - Strictly bounded by both `max_frames` (default 256) and `max_bytes` (default 256 KiB) to
//!   make OOM impossible during arbitrary-length total network blackouts (elevators/tunnels).
//! - Priority-aware admission: `CriticalControl` frames evict older lower-priority frames
//!   (`BulkBestEffort` first, then `StreamControl`) and are NEVER silently evicted themselves;
//!   when full of `CriticalControl`, admission returns `Backpressure`.
//! - Preserves strict ascending sequence order for zero-loss, zero-reorder replay on recovery.

use std::collections::VecDeque;
use std::time::Instant;

use serde::Serialize;

/// Default maximum buffered frames in [`DtnOutageQueue`].
pub const DEFAULT_DTN_MAX_FRAMES: usize = 256;
/// Default maximum buffered payload bytes in [`DtnOutageQueue`] (256 KiB).
pub const DEFAULT_DTN_MAX_BYTES: usize = 256 * 1024;

/// Priority tier for delay-tolerant outage buffering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum DtnPriority {
    BulkBestEffort = 1,
    StreamControl = 2,
    CriticalControl = 3,
}

impl DtnPriority {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            1 => Some(Self::BulkBestEffort),
            2 => Some(Self::StreamControl),
            3 => Some(Self::CriticalControl),
            _ => None,
        }
    }
}

/// Hard anti-OOM bounds for [`DtnOutageQueue`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DtnQueueConfig {
    pub max_frames: usize,
    pub max_bytes: usize,
}

impl Default for DtnQueueConfig {
    fn default() -> Self {
        Self {
            max_frames: DEFAULT_DTN_MAX_FRAMES,
            max_bytes: DEFAULT_DTN_MAX_BYTES,
        }
    }
}

/// One queued frame buffered across an outage or awaiting ACK on an active path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DtnQueuedFrame {
    pub seq: u64,
    pub priority: DtnPriority,
    pub payload: Vec<u8>,
    pub enqueued_at: Instant,
    pub last_sent: Option<Instant>,
    pub buffered_during_outage: bool,
}

/// Admission outcome returned by [`DtnOutageQueue::enqueue`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DtnEnqueueOutcome {
    Enqueued {
        seq: u64,
        evicted_low_priority: usize,
    },
    Backpressure {
        cap_frames: usize,
        cap_bytes: usize,
    },
    FrameTooLarge {
        len: usize,
        max_bytes: usize,
    },
}

/// Read-only structured telemetry for [`DtnOutageQueue`] (Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct DtnQueueStats {
    pub queued_frames: usize,
    pub queued_bytes: usize,
    pub max_frames: usize,
    pub max_bytes: usize,
    pub total_enqueued: u64,
    pub total_acked: u64,
    pub total_replayed: u64,
    pub evicted_low_priority: u64,
    pub backpressure_rejects: u64,
    pub peak_frames: usize,
    pub peak_bytes: usize,
}

/// Strictly bounded priority-aware delay-tolerant outage queue.
#[derive(Debug)]
pub struct DtnOutageQueue {
    cfg: DtnQueueConfig,
    frames: VecDeque<DtnQueuedFrame>,
    queued_bytes: usize,
    total_enqueued: u64,
    total_acked: u64,
    total_replayed: u64,
    evicted_low_priority: u64,
    backpressure_rejects: u64,
    peak_frames: usize,
    peak_bytes: usize,
}

impl DtnOutageQueue {
    pub fn new(cfg: DtnQueueConfig) -> Self {
        let max_frames = cfg.max_frames.max(1);
        let max_bytes = cfg.max_bytes.max(64);
        Self {
            cfg: DtnQueueConfig {
                max_frames,
                max_bytes,
            },
            frames: VecDeque::with_capacity(max_frames.min(256)),
            queued_bytes: 0,
            total_enqueued: 0,
            total_acked: 0,
            total_replayed: 0,
            evicted_low_priority: 0,
            backpressure_rejects: 0,
            peak_frames: 0,
            peak_bytes: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    pub fn queued_bytes(&self) -> usize {
        self.queued_bytes
    }

    /// Admit a frame while strictly upholding `max_frames` and `max_bytes`.
    pub fn enqueue(
        &mut self,
        seq: u64,
        priority: DtnPriority,
        payload: Vec<u8>,
        now: Instant,
        buffered_during_outage: bool,
    ) -> DtnEnqueueOutcome {
        let len = payload.len();
        if len > self.cfg.max_bytes {
            self.backpressure_rejects = self.backpressure_rejects.saturating_add(1);
            return DtnEnqueueOutcome::FrameTooLarge {
                len,
                max_bytes: self.cfg.max_bytes,
            };
        }

        let mut evicted = 0usize;
        while self.frames.len() >= self.cfg.max_frames
            || self.queued_bytes.saturating_add(len) > self.cfg.max_bytes
        {
            if let Some(victim_idx) = self.pick_eviction_victim(priority) {
                if let Some(removed) = self.frames.remove(victim_idx) {
                    self.queued_bytes = self.queued_bytes.saturating_sub(removed.payload.len());
                    evicted += 1;
                    self.evicted_low_priority = self.evicted_low_priority.saturating_add(1);
                }
            } else {
                self.backpressure_rejects = self.backpressure_rejects.saturating_add(1);
                return DtnEnqueueOutcome::Backpressure {
                    cap_frames: self.cfg.max_frames,
                    cap_bytes: self.cfg.max_bytes,
                };
            }
        }

        self.queued_bytes = self.queued_bytes.saturating_add(len);
        self.frames.push_back(DtnQueuedFrame {
            seq,
            priority,
            payload,
            enqueued_at: now,
            last_sent: None,
            buffered_during_outage,
        });
        self.total_enqueued = self.total_enqueued.saturating_add(1);
        self.peak_frames = self.peak_frames.max(self.frames.len());
        self.peak_bytes = self.peak_bytes.max(self.queued_bytes);
        DtnEnqueueOutcome::Enqueued {
            seq,
            evicted_low_priority: evicted,
        }
    }

    fn pick_eviction_victim(&self, incoming: DtnPriority) -> Option<usize> {
        // Evict oldest BulkBestEffort first; then oldest StreamControl (only for CriticalControl).
        // CriticalControl is NEVER evicted.
        if let Some(idx) = self
            .frames
            .iter()
            .position(|f| f.priority == DtnPriority::BulkBestEffort)
        {
            return Some(idx);
        }
        if incoming == DtnPriority::CriticalControl {
            return self
                .frames
                .iter()
                .position(|f| f.priority == DtnPriority::StreamControl);
        }
        None
    }

    /// Remove and return the frame matching `(priority, seq)` upon authenticated peer ACK.
    pub fn ack(&mut self, priority: DtnPriority, seq: u64) -> Option<DtnQueuedFrame> {
        let idx = self
            .frames
            .iter()
            .position(|f| f.priority == priority && f.seq == seq)?;
        let removed = self.frames.remove(idx)?;
        self.queued_bytes = self.queued_bytes.saturating_sub(removed.payload.len());
        self.total_acked = self.total_acked.saturating_add(1);
        Some(removed)
    }

    /// Iterate over all pending frames in strict enqueue / sequence order for ordered replay.
    pub fn iter_mut(&mut self) -> impl Iterator<Item = &mut DtnQueuedFrame> {
        self.frames.iter_mut()
    }

    pub fn record_replayed(&mut self, count: u64) {
        self.total_replayed = self.total_replayed.saturating_add(count);
    }

    pub fn stats(&self) -> DtnQueueStats {
        DtnQueueStats {
            queued_frames: self.frames.len(),
            queued_bytes: self.queued_bytes,
            max_frames: self.cfg.max_frames,
            max_bytes: self.cfg.max_bytes,
            total_enqueued: self.total_enqueued,
            total_acked: self.total_acked,
            total_replayed: self.total_replayed,
            evicted_low_priority: self.evicted_low_priority,
            backpressure_rejects: self.backpressure_rejects,
            peak_frames: self.peak_frames,
            peak_bytes: self.peak_bytes,
        }
    }
}
