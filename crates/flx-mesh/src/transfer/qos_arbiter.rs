//! Lock-free atomic 4-lane QoS preemption arbiter for `sovereign.transfer.v1`.
//!
//! Ensures `Bulk` / `ObjectStream` transfer lanes yield immediately whenever
//! `ControlTunnel`, `Signaling`, `RealtimeAv`, or `SpatialSensor` frames are active.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use flx_core::QosClass;
use tokio::sync::Notify;

/// Lock-free atomic 4-lane QoS arbiter ensuring `Bulk` transfer slices immediately yield
/// whenever higher-priority `ControlTunnel`, `Signaling`, or `RealtimeAv` traffic is active.
#[derive(Debug, Default)]
pub struct TransferQosArbiter {
    high_priority_inflight: AtomicUsize,
    bulk_yields: AtomicU64,
    bulk_slices_sent: AtomicU64,
    high_priority_frames: AtomicU64,
    notify: Notify,
}

impl TransferQosArbiter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Enter a high-priority (`ControlTunnel` / `Signaling` / `RealtimeAv` / `SpatialSensor`)
    /// critical section; any `Bulk` lane yields until released.
    pub fn begin_high_priority(&self, class: QosClass) -> HighPriorityGuard<'_> {
        let is_high = !matches!(class, QosClass::Bulk | QosClass::ObjectStream);
        if is_high {
            self.high_priority_inflight.fetch_add(1, Ordering::AcqRel);
            self.high_priority_frames.fetch_add(1, Ordering::Relaxed);
        }
        HighPriorityGuard {
            arbiter: self,
            active: is_high,
        }
    }

    /// Cooperative lock-free yield point invoked by `Bulk` lanes before sending each slice.
    pub async fn yield_if_preempted(&self, class: QosClass) {
        if !matches!(class, QosClass::Bulk | QosClass::ObjectStream) {
            return;
        }
        while self.high_priority_inflight.load(Ordering::Acquire) > 0 {
            self.bulk_yields.fetch_add(1, Ordering::Relaxed);
            let notified = self.notify.notified();
            if self.high_priority_inflight.load(Ordering::Acquire) == 0 {
                break;
            }
            let _ = tokio::time::timeout(Duration::from_millis(2), notified).await;
            tokio::task::yield_now().await;
        }
        self.bulk_slices_sent.fetch_add(1, Ordering::Relaxed);
    }

    pub fn bulk_yields(&self) -> u64 {
        self.bulk_yields.load(Ordering::Relaxed)
    }

    pub fn bulk_slices_sent(&self) -> u64 {
        self.bulk_slices_sent.load(Ordering::Relaxed)
    }

    pub fn high_priority_frames(&self) -> u64 {
        self.high_priority_frames.load(Ordering::Relaxed)
    }
}

/// RAII guard releasing high-priority preemption on drop.
#[derive(Debug)]
pub struct HighPriorityGuard<'a> {
    arbiter: &'a TransferQosArbiter,
    active: bool,
}

impl Drop for HighPriorityGuard<'_> {
    fn drop(&mut self) {
        if self.active
            && self
                .arbiter
                .high_priority_inflight
                .fetch_sub(1, Ordering::AcqRel)
                == 1
        {
            self.arbiter.notify.notify_waiters();
        }
    }
}
