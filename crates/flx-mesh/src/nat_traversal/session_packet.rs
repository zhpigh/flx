//! Packet handler, periodic probe/punch scheduler, and telemetry snapshot for `SessionDriver`.

use std::net::SocketAddr;
use std::time::Instant;

use super::session_driver::{PendingProbe, SessionDriver};
use super::session_types::{
    DoubleSymmetricTelemetry, TraversalSendReceipt, TraversalTransportPath, percentile_u64,
};
use super::wire::{NatTraversalError, NatTraversalFrame, NatTraversalFrameKind};

impl SessionDriver {
    async fn tick_direct_probe(&mut self, now: Instant) {
        if let Some(p) = &self.pending_probe
            && p.sent_at.elapsed() >= self.cfg.direct_probe_timeout
        {
            self.pending_probe = None;
            self.consecutive_direct_failures = self.consecutive_direct_failures.saturating_add(1);
            if self.consecutive_direct_failures >= self.cfg.direct_fail_threshold {
                self.activate_fallback_path(true).await;
            }
        }
        if self.active_path == TraversalTransportPath::DirectP2p
            && self.pending_probe.is_none()
            && now.saturating_duration_since(self.last_probe_sent) >= self.cfg.direct_probe_interval
            && let Some(peer_addr) = self.direct_peer_addr
        {
            let seq = self.next_probe_seq;
            self.next_probe_seq = self.next_probe_seq.saturating_add(1).max(1);
            let nonce = Self::random_nonce();
            if self
                .send_frame(
                    NatTraversalFrameKind::ProbePing,
                    seq,
                    nonce,
                    Vec::new(),
                    peer_addr,
                )
                .await
            {
                let started = Instant::now();
                self.last_probe_sent = started;
                self.pending_probe = Some(PendingProbe {
                    seq,
                    nonce,
                    sent_at: started,
                });
            }
        }
    }

    async fn tick_punch_budget(&mut self, now: Instant) {
        if self.punch_exhausted || now < self.punch_started_at {
            return;
        }
        let mut exhausted_now = false;
        if let Some(pred) = self.predictor.as_mut() {
            let due = self
                .last_punch_round
                .is_none_or(|t| now.saturating_duration_since(t) >= pred.budget().round_interval());
            if due {
                if let Some(targets) = pred.next_round_targets() {
                    self.last_punch_round = Some(now);
                    let nonce = Self::random_nonce();
                    if self.active_punch_nonces.len() >= 4 {
                        self.active_punch_nonces.remove(0);
                    }
                    self.active_punch_nonces.push(nonce);
                    for dst in targets {
                        let _ = self
                            .send_frame(NatTraversalFrameKind::PunchSyn, 0, nonce, Vec::new(), dst)
                            .await;
                    }
                } else {
                    exhausted_now = true;
                }
            }
        } else {
            exhausted_now = true;
        }
        if exhausted_now {
            self.punch_exhausted = true;
            self.activate_fallback_path(false).await;
        }
    }

    pub(super) async fn on_tick(&mut self) {
        let now = Instant::now();
        if self.active_path == TraversalTransportPath::DirectP2p {
            self.tick_direct_probe(now).await;
        } else {
            self.tick_punch_budget(now).await;
        }
        let due_seqs: Vec<(u64, Vec<u8>)> = self
            .inflight
            .iter_mut()
            .filter(|(_, item)| {
                now.saturating_duration_since(item.last_sent_at)
                    >= self.cfg.control_retransmit_interval
            })
            .map(|(seq, item)| {
                item.last_sent_at = now;
                (*seq, item.payload.clone())
            })
            .collect();
        for (seq, payload) in due_seqs {
            self.control_retransmits = self.control_retransmits.saturating_add(1);
            self.send_control_wire(seq, payload).await;
        }
    }

    pub(super) async fn on_packet(&mut self, buf: &[u8], src: SocketAddr) {
        let frame = match NatTraversalFrame::open(buf, &self.circle_key, &self.cfg.circle_id) {
            Ok(f) => f,
            Err(NatTraversalError::CrossCircleRejected) => {
                self.cross_circle_rejected = self.cross_circle_rejected.saturating_add(1);
                return;
            }
            Err(NatTraversalError::InvalidAuth) => {
                self.forged_packets_rejected = self.forged_packets_rejected.saturating_add(1);
                return;
            }
            Err(_) => return,
        };
        if frame.session_id != self.cfg.session_id || frame.sender_tag != self.cfg.remote_tag {
            self.forged_packets_rejected = self.forged_packets_rejected.saturating_add(1);
            return;
        }
        match frame.kind {
            NatTraversalFrameKind::PunchSyn if src != self.cfg.relay_addr => {
                let challenge = Self::random_nonce();
                self.pending_challenge = Some((src, challenge, Instant::now()));
                let _ = self
                    .send_frame(
                        NatTraversalFrameKind::PunchSynAck,
                        frame.seq,
                        frame.nonce,
                        challenge.to_vec(),
                        src,
                    )
                    .await;
            }
            NatTraversalFrameKind::PunchSynAck if src != self.cfg.relay_addr => {
                if self.active_punch_nonces.contains(&frame.nonce) && frame.payload.len() == 12 {
                    let mut peer_challenge = [0u8; 12];
                    peer_challenge.copy_from_slice(&frame.payload);
                    let _ = self
                        .send_frame(
                            NatTraversalFrameKind::PunchAck,
                            frame.seq,
                            peer_challenge,
                            Vec::new(),
                            src,
                        )
                        .await;
                    self.promote_to_direct(src, None).await;
                } else {
                    self.forged_packets_rejected = self.forged_packets_rejected.saturating_add(1);
                }
            }
            NatTraversalFrameKind::PunchAck if src != self.cfg.relay_addr => {
                if let Some((cand, ch, started)) = self.pending_challenge
                    && cand == src
                    && ch == frame.nonce
                {
                    let rtt_us = started.elapsed().as_micros().min(u64::MAX as u128) as u64;
                    self.pending_challenge = None;
                    self.promote_to_direct(src, Some(rtt_us)).await;
                } else {
                    self.forged_packets_rejected = self.forged_packets_rejected.saturating_add(1);
                }
            }
            NatTraversalFrameKind::ProbePong if self.direct_peer_addr == Some(src) => {
                if let Some(p) = &self.pending_probe
                    && p.seq == frame.seq
                    && p.nonce == frame.nonce
                {
                    let rtt_us = p.sent_at.elapsed().as_micros().min(u64::MAX as u128) as u64;
                    self.pending_probe = None;
                    self.consecutive_direct_failures = 0;
                    self.record_direct_rtt(rtt_us);
                }
            }
            NatTraversalFrameKind::ControlAck => {
                if let Some(item) = self.inflight.remove(&frame.seq) {
                    let rtt_us =
                        item.enqueued_at.elapsed().as_micros().min(u64::MAX as u128) as u64;
                    self.acked_control_frames = self.acked_control_frames.saturating_add(1);
                    let path = if self.direct_peer_addr == Some(src) {
                        TraversalTransportPath::DirectP2p
                    } else {
                        self.active_path.clone()
                    };
                    let _ = item.ack_tx.send(Ok(TraversalSendReceipt {
                        seq: frame.seq,
                        path,
                        rtt_us,
                    }));
                }
            }
            _ => {}
        }
    }

    pub(super) fn snapshot(&self) -> DoubleSymmetricTelemetry {
        let mut sorted = self.direct_rtts_us.clone();
        flx_core::compact_sort(&mut sorted);
        DoubleSymmetricTelemetry {
            active_path: self.active_path.clone(),
            direct_peer_addr: self.direct_peer_addr,
            promotions: self.promotions,
            fallbacks: self.fallbacks,
            punch_probes_sent: self.predictor.as_ref().map_or(0, |p| p.probes_emitted()),
            punch_exhausted: self.punch_exhausted,
            relay_frames_sent: self.relay_frames_sent,
            direct_frames_sent: self.direct_frames_sent,
            borrow_frames_sent: self.borrow_frames_sent,
            control_retransmits: self.control_retransmits,
            acked_control_frames: self.acked_control_frames,
            pending_control_frames: self.inflight.len(),
            direct_p50_rtt_us: percentile_u64(&sorted, 50),
            direct_p99_rtt_us: percentile_u64(&sorted, 99),
            direct_samples: sorted.len(),
            cross_circle_rejected: self.cross_circle_rejected,
            forged_packets_rejected: self.forged_packets_rejected,
            circle_borrow_denied: self.circle_borrow_denied,
        }
    }
}
