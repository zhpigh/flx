//! Inbound packet handling and outbound wire transmission helpers for [`RoamDriver`].

use std::net::SocketAddr;
use std::time::Instant;

use crate::path_probe::{PathProbeObservation, PathSwitchDecision, PathTier};

use super::driver::{MAX_DIRECT_RTT_SAMPLES, PendingProbe, RoamDriver, SlotState};
use super::types::{RoamControlReceipt, RoamError, RoamPathSlot};
use super::wire::{RoamFrameKind, RoamWireFrame, peek_roam_frame_kind};

impl RoamDriver {
    pub(super) const fn active_slot(&self) -> RoamPathSlot {
        match self.engine.active_path() {
            PathTier::RelayFallback => RoamPathSlot::Relay,
            PathTier::LanDirect | PathTier::P2pPunch => RoamPathSlot::Direct,
        }
    }

    pub(super) const fn slot_target(&self, slot: RoamPathSlot) -> SocketAddr {
        match slot {
            RoamPathSlot::Relay => self.relay_addr,
            RoamPathSlot::Direct => self.direct_addr,
        }
    }

    pub(super) async fn send_frame(
        &self,
        slot: RoamPathSlot,
        kind: RoamFrameKind,
        migration_epoch: u64,
        seq: u64,
        nonce: [u8; 16],
        payload: Vec<u8>,
    ) -> bool {
        let frame = RoamWireFrame {
            kind,
            path_slot: slot,
            circle_tag: [0u8; 8],
            session_id: self.session_id,
            migration_epoch,
            seq,
            nonce,
            payload,
        };
        let Ok(wire) = frame.encode_signed(&self.circle_key, &self.circle_id) else {
            return false;
        };
        self.sock
            .send_to(&wire, self.slot_target(slot))
            .await
            .is_ok()
    }

    pub(super) async fn start_slot_migration(&mut self, slot: RoamPathSlot, epoch: u64) {
        let mut client_nonce = [0u8; 16];
        if getrandom::fill(&mut client_nonce).is_err() {
            return;
        }
        self.slots[slot.index()] = SlotState::Migrating {
            epoch,
            client_nonce,
            challenge_nonce: None,
            last_sent: Instant::now(),
        };
        let _ = self
            .send_frame(
                slot,
                RoamFrameKind::MigrateInit,
                epoch,
                0,
                client_nonce,
                Vec::new(),
            )
            .await;
    }

    pub(super) async fn send_control_wire(&mut self, seq: u64, payload: Vec<u8>) -> bool {
        let slot = self.active_slot();
        let Some(epoch) = self.slots[slot.index()].confirmed_epoch() else {
            return false;
        };
        let mut nonce = [0u8; 16];
        if getrandom::fill(&mut nonce).is_err() {
            return false;
        }
        if self
            .send_frame(slot, RoamFrameKind::ControlData, epoch, seq, nonce, payload)
            .await
        {
            if slot == RoamPathSlot::Relay {
                self.relay_frames_sent = self.relay_frames_sent.saturating_add(1);
            } else {
                self.direct_frames_sent = self.direct_frames_sent.saturating_add(1);
            }
            true
        } else {
            false
        }
    }

    pub(super) async fn flush_pending_control(&mut self) {
        let now = Instant::now();
        for frame in self.engine.pending_control_frames() {
            let was_sent = self.inflight_last_sent.contains_key(&frame.seq);
            if self.send_control_wire(frame.seq, frame.payload).await {
                if was_sent {
                    self.control_retransmits = self.control_retransmits.saturating_add(1);
                }
                self.inflight_last_sent.insert(frame.seq, now);
            }
        }
    }

    pub(super) async fn handle_switch_decision(&mut self, dec: PathSwitchDecision) {
        if let PathSwitchDecision::Switched { from, to, .. } = dec {
            if from == PathTier::RelayFallback && to != PathTier::RelayFallback {
                self.direct_upgrades = self.direct_upgrades.saturating_add(1);
                self.direct_loss_start = None;
                if let Some(start) = self.direct_recovery_start.take() {
                    let ms = start.elapsed().as_millis().min(u64::MAX as u128) as u64;
                    self.last_direct_upgrade_ms = Some(ms);
                }
            } else if to == PathTier::RelayFallback && from != PathTier::RelayFallback {
                self.relay_fallbacks = self.relay_fallbacks.saturating_add(1);
                let elapsed = self
                    .direct_loss_start
                    .take()
                    .map_or(0, |s| s.elapsed().as_millis().min(u64::MAX as u128) as u64);
                self.last_handoff_ms = Some(elapsed);
                self.max_handoff_ms = self.max_handoff_ms.max(elapsed);
            }
            self.flush_pending_control().await;
        }
    }

    pub(super) async fn send_direct_probe(&mut self, direct_epoch: u64) {
        if self.pending_probe.is_some() {
            return;
        }
        let mut nonce = [0u8; 16];
        if getrandom::fill(&mut nonce).is_err() {
            return;
        }
        let seq = self.next_probe_seq;
        self.next_probe_seq = self.next_probe_seq.saturating_add(1).max(1);
        let sent_at_us = self.origin.elapsed().as_micros().min(u64::MAX as u128) as u64;
        if self
            .send_frame(
                RoamPathSlot::Direct,
                RoamFrameKind::ProbePing,
                direct_epoch,
                seq,
                nonce,
                sent_at_us.to_be_bytes().to_vec(),
            )
            .await
        {
            let started = Instant::now();
            self.last_probe_sent = started;
            self.pending_probe = Some(PendingProbe {
                seq,
                epoch: direct_epoch,
                nonce,
                sent_at_us,
                started,
                tier: self.cfg.direct_tier,
            });
        }
    }

    pub(super) async fn on_packet(&mut self, buf: &[u8], src: SocketAddr) {
        let frame = match RoamWireFrame::decode_verified(buf, &self.circle_key, &self.circle_id) {
            Ok(f) => f,
            Err(RoamError::CrossCircleRejected) => {
                self.rejected_cross_circle = self.rejected_cross_circle.saturating_add(1);
                if peek_roam_frame_kind(buf).is_some_and(RoamFrameKind::is_migration) {
                    self.rejected_spoofed_migrations =
                        self.rejected_spoofed_migrations.saturating_add(1);
                }
                return;
            }
            Err(RoamError::InvalidAuth) => {
                self.rejected_spoofed_migrations =
                    self.rejected_spoofed_migrations.saturating_add(1);
                return;
            }
            Err(_) => return,
        };
        if frame.session_id != self.session_id || src != self.slot_target(frame.path_slot) {
            self.rejected_spoofed_migrations = self.rejected_spoofed_migrations.saturating_add(1);
            return;
        }
        match frame.kind {
            RoamFrameKind::MigrateChallenge => self.on_migrate_challenge(frame).await,
            RoamFrameKind::MigrateAck => self.on_migrate_ack(frame).await,
            RoamFrameKind::ProbePong => self.on_probe_pong(frame).await,
            RoamFrameKind::ControlAck => self.on_control_ack(frame),
            _ => {}
        }
    }

    async fn on_migrate_challenge(&mut self, frame: RoamWireFrame) {
        let idx = frame.path_slot.index();
        let SlotState::Migrating {
            epoch,
            client_nonce,
            ..
        } = self.slots[idx]
        else {
            return;
        };
        if frame.migration_epoch != epoch || frame.payload.as_slice() != client_nonce.as_slice() {
            self.rejected_spoofed_migrations = self.rejected_spoofed_migrations.saturating_add(1);
            return;
        }
        self.slots[idx] = SlotState::Migrating {
            epoch,
            client_nonce,
            challenge_nonce: Some(frame.nonce),
            last_sent: Instant::now(),
        };
        let _ = self
            .send_frame(
                frame.path_slot,
                RoamFrameKind::MigrateConfirm,
                epoch,
                0,
                frame.nonce,
                client_nonce.to_vec(),
            )
            .await;
    }

    async fn on_migrate_ack(&mut self, frame: RoamWireFrame) {
        let idx = frame.path_slot.index();
        let SlotState::Migrating {
            epoch,
            client_nonce,
            challenge_nonce: Some(cn),
            ..
        } = self.slots[idx]
        else {
            return;
        };
        if frame.migration_epoch != epoch
            || frame.nonce != cn
            || frame.payload.as_slice() != client_nonce.as_slice()
        {
            self.rejected_spoofed_migrations = self.rejected_spoofed_migrations.saturating_add(1);
            return;
        }
        self.slots[idx] = SlotState::Confirmed { epoch };
        match frame.path_slot {
            RoamPathSlot::Relay => {
                if let Some(roam) = self.active_roam.as_mut()
                    && roam.epoch == epoch
                {
                    let elapsed = roam.started.elapsed().as_millis().min(u64::MAX as u128) as u64;
                    if roam.counts_as_roam {
                        self.roam_count = self.roam_count.saturating_add(1);
                        self.last_handoff_ms = Some(elapsed);
                        self.max_handoff_ms = self.max_handoff_ms.max(elapsed);
                    }
                    if let Some(tx) = roam.reply_tx.take() {
                        let _ = tx.send(Ok(elapsed));
                    }
                    self.active_roam = None;
                }
                self.flush_pending_control().await;
            }
            RoamPathSlot::Direct => {
                self.last_probe_sent = Instant::now()
                    .checked_sub(self.cfg.probe_interval)
                    .unwrap_or(self.origin);
                self.send_direct_probe(epoch).await;
            }
        }
    }

    async fn on_probe_pong(&mut self, frame: RoamWireFrame) {
        if frame.path_slot != RoamPathSlot::Direct || frame.payload.len() != 8 {
            return;
        }
        let sent_at_us = u64::from_be_bytes([
            frame.payload[0],
            frame.payload[1],
            frame.payload[2],
            frame.payload[3],
            frame.payload[4],
            frame.payload[5],
            frame.payload[6],
            frame.payload[7],
        ]);
        let matches = self.pending_probe.as_ref().is_some_and(|p| {
            p.seq == frame.seq
                && p.epoch == frame.migration_epoch
                && p.nonce == frame.nonce
                && p.sent_at_us == sent_at_us
        });
        if !matches || self.probe_replay.check_and_accept(frame.seq).is_err() {
            self.rejected_spoofed_migrations = self.rejected_spoofed_migrations.saturating_add(1);
            return;
        }
        if let Some(p) = self.pending_probe.take() {
            let rtt_us = p.started.elapsed().as_micros().min(u64::MAX as u128) as u64;
            self.direct_loss_start = None;
            if self.engine.active_path() == PathTier::RelayFallback
                && self.direct_recovery_start.is_none()
            {
                self.direct_recovery_start = Some(p.started);
            }
            if self.direct_rtts_us.len() >= MAX_DIRECT_RTT_SAMPLES {
                self.direct_rtts_us.remove(0);
            }
            self.direct_rtts_us.push(rtt_us);
            let dec = self
                .engine
                .observe(PathProbeObservation::success(p.tier, rtt_us, 0));
            self.handle_switch_decision(dec).await;
        }
    }

    fn on_control_ack(&mut self, frame: RoamWireFrame) {
        if self.slots[frame.path_slot.index()].confirmed_epoch() != Some(frame.migration_epoch) {
            return;
        }
        if self.engine.ack_control(frame.seq) {
            self.control_frames_acked = self.control_frames_acked.saturating_add(1);
        }
        self.inflight_last_sent.remove(&frame.seq);
        self.inflight_deadlines.remove(&frame.seq);
        if let Some(tx) = self.ack_waiters.remove(&frame.seq) {
            let _ = tx.send(Ok(RoamControlReceipt {
                seq: frame.seq,
                acked_on_path: self.engine.active_path(),
                migration_epoch: frame.migration_epoch,
            }));
        }
    }
}
