//! Timer tick maintenance and Serialize-only telemetry snapshot for [`RoamDriver`].

use std::time::Instant;

use crate::path_probe::PathProbeObservation;

use super::driver::{RoamDriver, SlotState};
use super::types::{RoamError, RoamKeepaliveTelemetry, RoamPathSlot};
use super::wire::RoamFrameKind;

impl RoamDriver {
    pub(super) async fn on_tick(&mut self) {
        let now = Instant::now();

        if let Some(roam) = &self.active_roam
            && roam.started.elapsed() >= self.cfg.rebind_timeout
            && let Some(mut expired) = self.active_roam.take()
            && let Some(tx) = expired.reply_tx.take()
        {
            let _ = tx.send(Err(RoamError::Timeout));
        }

        for slot in [RoamPathSlot::Relay, RoamPathSlot::Direct] {
            if let SlotState::Migrating {
                epoch,
                client_nonce,
                challenge_nonce,
                last_sent,
            } = self.slots[slot.index()]
                && now.saturating_duration_since(last_sent) >= self.cfg.migrate_retransmit_interval
            {
                self.slots[slot.index()] = SlotState::Migrating {
                    epoch,
                    client_nonce,
                    challenge_nonce,
                    last_sent: now,
                };
                let (kind, nonce, payload) = match challenge_nonce {
                    Some(cn) => (RoamFrameKind::MigrateConfirm, cn, client_nonce.to_vec()),
                    None => (RoamFrameKind::MigrateInit, client_nonce, Vec::new()),
                };
                let _ = self.send_frame(slot, kind, epoch, 0, nonce, payload).await;
            }
        }

        if let Some(p) = &self.pending_probe
            && p.started.elapsed() >= self.cfg.probe_timeout
        {
            let expired = self.pending_probe.take().expect("checked pending");
            if self.engine.active_path() == expired.tier && self.direct_loss_start.is_none() {
                self.direct_loss_start = Some(expired.started);
            }
            let dec = self
                .engine
                .observe(PathProbeObservation::timeout(expired.tier));
            self.handle_switch_decision(dec).await;
        }

        if let Some(direct_epoch) = self.slots[RoamPathSlot::Direct.index()].confirmed_epoch()
            && self.pending_probe.is_none()
            && now.saturating_duration_since(self.last_probe_sent) >= self.cfg.probe_interval
        {
            self.send_direct_probe(direct_epoch).await;
        }

        let expired_seqs: Vec<u64> = self
            .inflight_deadlines
            .iter()
            .filter_map(|(&seq, &dl)| (now >= dl).then_some(seq))
            .collect();
        for seq in expired_seqs {
            self.inflight_deadlines.remove(&seq);
            self.inflight_last_sent.remove(&seq);
            if self.engine.expire_control(seq) {
                self.control_frames_lost = self.control_frames_lost.saturating_add(1);
            }
            if let Some(tx) = self.ack_waiters.remove(&seq) {
                let _ = tx.send(Err(RoamError::Timeout));
            }
        }

        let due: Vec<_> = self
            .engine
            .pending_control_frames()
            .into_iter()
            .filter(|f| {
                self.inflight_last_sent.get(&f.seq).is_none_or(|t| {
                    now.saturating_duration_since(*t) >= self.cfg.control_retransmit_interval
                })
            })
            .collect();
        for frame in due {
            let was_sent = self.inflight_last_sent.contains_key(&frame.seq);
            if self.send_control_wire(frame.seq, frame.payload).await {
                if was_sent {
                    self.control_retransmits = self.control_retransmits.saturating_add(1);
                }
                self.inflight_last_sent.insert(frame.seq, now);
            }
        }
    }

    pub(super) fn snapshot(&self) -> RoamKeepaliveTelemetry {
        let tel = self.engine.telemetry();
        let mut sorted = self.direct_rtts_us.clone();
        flx_core::compact_sort(&mut sorted);
        RoamKeepaliveTelemetry {
            active_path: tel.active_path,
            migration_epoch: self.migration_epoch,
            roam_count: self.roam_count,
            last_handoff_ms: self.last_handoff_ms,
            max_handoff_ms: self.max_handoff_ms,
            last_direct_upgrade_ms: self.last_direct_upgrade_ms,
            control_frames_sent: self.control_frames_sent,
            control_frames_acked: self.control_frames_acked,
            control_frames_lost: self.control_frames_lost,
            control_retransmits: self.control_retransmits,
            pending_control_frames: tel.pending_control_frames,
            direct_upgrades: self.direct_upgrades,
            relay_fallbacks: self.relay_fallbacks,
            rejected_spoofed_migrations: self.rejected_spoofed_migrations,
            rejected_cross_circle: self.rejected_cross_circle,
            direct_p50_rtt_us: percentile_u64(&sorted, 50),
            direct_p99_rtt_us: percentile_u64(&sorted, 99),
            relay_frames_sent: self.relay_frames_sent,
            direct_frames_sent: self.direct_frames_sent,
            local_addr: self.local_addr,
        }
    }
}

fn percentile_u64(sorted: &[u64], pct: usize) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    let idx = (sorted.len().saturating_mul(pct))
        .div_ceil(100)
        .saturating_sub(1)
        .min(sorted.len() - 1);
    sorted[idx]
}
