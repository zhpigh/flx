//! Zero-drop multipath session failover (`MultipathSession`):
//! maintains simultaneous primary + hot-standby paths (Wi-Fi + 5G / Direct + Relay),
//! triggers millisecond failover when primary loss or timeout exceeds `150ms`, and preserves
//! exact `session_id` and monotonic `seq` continuity with zero-reconnect retransmission.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::time::Instant;

pub use crate::multipath_wire::{
    DEFAULT_FAILOVER_TIMEOUT_MS, DEFAULT_MAX_CONSECUTIVE_LOSSES, FailoverEvent, FailoverReason,
    MAX_MULTIPATH_PAYLOAD_BYTES, MAX_REORDER_BYTES, MAX_REORDER_WINDOW, MULTIPATH_MAGIC,
    MULTIPATH_TAG_LEN, MultipathConfig, MultipathError, MultipathFrame, MultipathFrameKind,
    MultipathReceiver, PathKind, PathRole,
};

/// Maximum failover telemetry events retained in `MultipathSession` (bounded ring cap).
pub const MAX_FAILOVER_HISTORY: usize = 128;

/// Per-path health and addressing state.
#[derive(Debug, Clone)]
pub struct MultipathLeg {
    pub path_id: u16,
    pub label: String,
    pub kind: PathKind,
    pub remote_addr: SocketAddr,
    pub role: PathRole,
    pub rtt_ms: u32,
    pub consecutive_losses: u32,
    pub last_ack_at: Instant,
    pub oldest_unacked_at: Option<Instant>,
    pub sent_frames: u64,
    pub acked_frames: u64,
}

#[derive(Debug, Clone)]
struct InflightEntry {
    frame: MultipathFrame,
    sent_at: Instant,
    path_id: u16,
}

/// Multipath session controller maintaining active primary + hot-standby paths with zero-drop failover.
#[derive(Debug)]
pub struct MultipathSession {
    session_id: [u8; 16],
    config: MultipathConfig,
    path_epoch: u32,
    next_seq: u64,
    active_path_id: u16,
    paths: BTreeMap<u16, MultipathLeg>,
    inflight: BTreeMap<u64, InflightEntry>,
    failovers: Vec<FailoverEvent>,
}

impl MultipathSession {
    pub fn new(
        session_id: [u8; 16],
        config: MultipathConfig,
        initial_paths: Vec<(u16, String, PathKind, SocketAddr)>,
        now: Instant,
    ) -> Result<Self, MultipathError> {
        if initial_paths.is_empty() {
            return Err(MultipathError::NoHealthyPath);
        }
        let active_path_id = initial_paths[0].0;
        let mut paths = BTreeMap::new();
        for (idx, (path_id, label, kind, remote_addr)) in initial_paths.into_iter().enumerate() {
            paths.insert(
                path_id,
                MultipathLeg {
                    path_id,
                    label,
                    kind,
                    remote_addr,
                    role: if idx == 0 {
                        PathRole::Primary
                    } else {
                        PathRole::HotStandby
                    },
                    rtt_ms: 10,
                    consecutive_losses: 0,
                    last_ack_at: now,
                    oldest_unacked_at: None,
                    sent_frames: 0,
                    acked_frames: 0,
                },
            );
        }
        Ok(Self {
            session_id,
            config,
            path_epoch: 1,
            next_seq: 0,
            active_path_id,
            paths,
            inflight: BTreeMap::new(),
            failovers: Vec::new(),
        })
    }

    pub fn session_id(&self) -> [u8; 16] {
        self.session_id
    }

    pub fn active_path_id(&self) -> u16 {
        self.active_path_id
    }

    pub fn active_remote_addr(&self) -> Result<SocketAddr, MultipathError> {
        self.paths
            .get(&self.active_path_id)
            .map(|p| p.remote_addr)
            .ok_or(MultipathError::NoHealthyPath)
    }

    pub fn leg_remote_addr(&self, path_id: u16) -> Option<SocketAddr> {
        self.paths.get(&path_id).map(|p| p.remote_addr)
    }

    pub fn path_epoch(&self) -> u32 {
        self.path_epoch
    }

    pub fn next_seq(&self) -> u64 {
        self.next_seq
    }

    pub fn failover_events(&self) -> &[FailoverEvent] {
        &self.failovers
    }

    pub fn inflight_len(&self) -> usize {
        self.inflight.len()
    }

    /// Build the next monotonic data frame on the currently active path.
    pub fn prepare_send(
        &mut self,
        payload: Vec<u8>,
        now: Instant,
    ) -> Result<(SocketAddr, MultipathFrame), MultipathError> {
        let leg = self
            .paths
            .get_mut(&self.active_path_id)
            .ok_or(MultipathError::NoHealthyPath)?;
        let seq = self.next_seq;
        let next = self
            .next_seq
            .checked_add(1)
            .ok_or(MultipathError::RekeyRequired)?;
        self.next_seq = next;
        let frame = MultipathFrame {
            kind: MultipathFrameKind::Data,
            session_id: self.session_id,
            path_epoch: self.path_epoch,
            path_id: leg.path_id,
            seq,
            payload,
        };
        leg.sent_frames += 1;
        if leg.oldest_unacked_at.is_none() {
            leg.oldest_unacked_at = Some(now);
        }
        if self.inflight.len() >= self.config.max_inflight_window
            && let Some(oldest_seq) = self.inflight.keys().next().copied()
        {
            self.inflight.remove(&oldest_seq);
        }
        self.inflight.insert(
            seq,
            InflightEntry {
                frame: frame.clone(),
                sent_at: now,
                path_id: leg.path_id,
            },
        );
        Ok((leg.remote_addr, frame))
    }

    /// Record an ACK for `seq` on `path_id`, updating EWMA RTT and clearing unacked timer.
    pub fn on_ack(&mut self, path_id: u16, seq: u64, now: Instant) -> Result<(), MultipathError> {
        let entry = self.inflight.remove(&seq);
        let leg = self
            .paths
            .get_mut(&path_id)
            .ok_or(MultipathError::UnknownPath(path_id))?;
        leg.acked_frames += 1;
        leg.consecutive_losses = 0;
        leg.last_ack_at = now;
        if leg.role == PathRole::Failed {
            leg.role = PathRole::HotStandby;
        }
        if let Some(inflight) = entry {
            let sample_ms = now
                .saturating_duration_since(inflight.sent_at)
                .as_millis()
                .min(u32::MAX as u128) as u64;
            leg.rtt_ms =
                (((leg.rtt_ms as u64) * 3 + sample_ms.max(1)) / 4).min(u32::MAX as u64) as u32;
        }
        leg.oldest_unacked_at = self
            .inflight
            .values()
            .filter(|e| e.path_id == path_id)
            .map(|e| e.sent_at)
            .min();
        Ok(())
    }

    /// Record a probe pong on a standby path to keep its RTT fresh and confirm readiness.
    pub fn on_standby_pong(&mut self, path_id: u16, rtt_ms: u32, now: Instant) {
        if let Some(leg) = self.paths.get_mut(&path_id) {
            leg.rtt_ms = rtt_ms.max(1);
            leg.last_ack_at = now;
            leg.consecutive_losses = 0;
            if leg.role == PathRole::Failed {
                leg.role = PathRole::HotStandby;
            }
        }
    }

    /// Record an explicit packet loss on a path.
    pub fn record_loss(&mut self, path_id: u16) {
        if let Some(leg) = self.paths.get_mut(&path_id) {
            leg.consecutive_losses = leg.consecutive_losses.saturating_add(1);
        }
    }

    /// Check if active primary exceeded `failover_timeout` (> 150ms) or loss threshold;
    /// if so, immediately switch to the healthiest `HotStandby` and return inflight retransmits.
    pub fn evaluate_failover(
        &mut self,
        now: Instant,
    ) -> Result<Option<(FailoverEvent, SocketAddr, Vec<MultipathFrame>)>, MultipathError> {
        let started = Instant::now();
        let active = self
            .paths
            .get(&self.active_path_id)
            .ok_or(MultipathError::NoHealthyPath)?;

        let reason = if active.consecutive_losses >= self.config.max_consecutive_losses {
            Some(FailoverReason::ConsecutivePacketLoss)
        } else if let Some(oldest) = active.oldest_unacked_at {
            if now.saturating_duration_since(oldest) > self.config.failover_timeout {
                Some(FailoverReason::TimeoutExceeded)
            } else {
                None
            }
        } else {
            None
        };

        let Some(reason) = reason else {
            return Ok(None);
        };
        self.switch_to_best_standby(reason, now, started).map(Some)
    }

    /// Force failover away from active primary (e.g., OS link-down event).
    pub fn trigger_failover(
        &mut self,
        reason: FailoverReason,
        now: Instant,
    ) -> Result<(FailoverEvent, SocketAddr, Vec<MultipathFrame>), MultipathError> {
        self.switch_to_best_standby(reason, now, Instant::now())
    }

    fn switch_to_best_standby(
        &mut self,
        reason: FailoverReason,
        now: Instant,
        started: Instant,
    ) -> Result<(FailoverEvent, SocketAddr, Vec<MultipathFrame>), MultipathError> {
        let from_path_id = self.active_path_id;
        let next_path_id = self
            .paths
            .values()
            .filter(|p| p.path_id != from_path_id && p.role == PathRole::HotStandby)
            .min_by_key(|p| (p.consecutive_losses, p.rtt_ms, p.path_id))
            .map(|p| p.path_id)
            .ok_or(MultipathError::NoHealthyPath)?;

        if let Some(old_leg) = self.paths.get_mut(&from_path_id) {
            old_leg.role = PathRole::Failed;
            old_leg.oldest_unacked_at = None;
        }
        self.path_epoch = self.path_epoch.saturating_add(1);
        self.active_path_id = next_path_id;
        let new_addr = {
            let new_leg = self
                .paths
                .get_mut(&next_path_id)
                .ok_or(MultipathError::NoHealthyPath)?;
            new_leg.role = PathRole::Primary;
            new_leg.oldest_unacked_at = if self.inflight.is_empty() {
                None
            } else {
                Some(now)
            };
            new_leg.remote_addr
        };

        let mut retransmits = Vec::with_capacity(self.inflight.len());
        for entry in self.inflight.values_mut() {
            entry.frame.path_epoch = self.path_epoch;
            entry.frame.path_id = next_path_id;
            entry.path_id = next_path_id;
            entry.sent_at = now;
            retransmits.push(entry.frame.clone());
        }

        let event = FailoverEvent {
            from_path_id,
            to_path_id: next_path_id,
            reason,
            path_epoch: self.path_epoch,
            switch_latency_us: started.elapsed().as_micros() as u64,
            next_seq: self.next_seq,
            retransmitted_frames: retransmits.len(),
        };
        if self.failovers.len() >= MAX_FAILOVER_HISTORY {
            self.failovers.remove(0);
        }
        self.failovers.push(event.clone());
        Ok((event, new_addr, retransmits))
    }
}
