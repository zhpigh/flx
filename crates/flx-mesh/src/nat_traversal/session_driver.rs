//! Internal async driver for `DoubleSymmetricSession`: state, control frame lifecycle,
//! path promotion/fallback transitions, and event loop.

use flx_core::VecMap;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use tokio::sync::{mpsc, oneshot};
use tokio::time::{Interval, MissedTickBehavior};

use crate::circle::{CircleRootKey, ExitDenyReason};

use super::predictor::SymmetricPortPredictor;
use super::session_types::{DoubleSymmetricConfig, TraversalSendReceipt, TraversalTransportPath};
use super::transport::TraversalSocket;
use super::wire::{NatTraversalError, NatTraversalFrame, NatTraversalFrameKind};

pub(super) const MAX_DIRECT_RTT_SAMPLES: usize = 512;

pub(super) enum SessionCmd {
    SendControl {
        payload: Vec<u8>,
        ack_tx: oneshot::Sender<Result<TraversalSendReceipt, NatTraversalError>>,
    },
    Telemetry(oneshot::Sender<super::session_types::DoubleSymmetricTelemetry>),
}

pub(super) struct InflightControl {
    pub(super) payload: Vec<u8>,
    pub(super) enqueued_at: Instant,
    pub(super) last_sent_at: Instant,
    pub(super) ack_tx: oneshot::Sender<Result<TraversalSendReceipt, NatTraversalError>>,
}

pub(super) struct PendingProbe {
    pub(super) seq: u64,
    pub(super) nonce: [u8; 12],
    pub(super) sent_at: Instant,
}

pub(super) struct SessionDriver {
    pub(super) cfg: DoubleSymmetricConfig,
    pub(super) circle_key: CircleRootKey,
    pub(super) sock: TraversalSocket,
    pub(super) active_path: TraversalTransportPath,
    pub(super) borrow_endpoint: Option<SocketAddr>,
    pub(super) direct_peer_addr: Option<SocketAddr>,
    pub(super) predictor: Option<SymmetricPortPredictor>,
    pub(super) punch_started_at: Instant,
    pub(super) last_punch_round: Option<Instant>,
    pub(super) active_punch_nonces: Vec<[u8; 12]>,
    pub(super) pending_challenge: Option<(SocketAddr, [u8; 12], Instant)>,
    pub(super) punch_exhausted: bool,
    pub(super) next_control_seq: u64,
    pub(super) inflight: VecMap<u64, InflightControl>,
    pub(super) next_probe_seq: u64,
    pub(super) pending_probe: Option<PendingProbe>,
    pub(super) last_probe_sent: Instant,
    pub(super) consecutive_direct_failures: u32,
    pub(super) direct_rtts_us: Vec<u64>,
    pub(super) promotions: u64,
    pub(super) fallbacks: u64,
    pub(super) relay_frames_sent: u64,
    pub(super) direct_frames_sent: u64,
    pub(super) borrow_frames_sent: u64,
    pub(super) control_retransmits: u64,
    pub(super) acked_control_frames: u64,
    pub(super) cross_circle_rejected: u64,
    pub(super) forged_packets_rejected: u64,
    pub(super) circle_borrow_denied: Option<ExitDenyReason>,
}

impl SessionDriver {
    pub(super) fn random_nonce() -> [u8; 12] {
        let mut n = [0u8; 12];
        let _ = getrandom::fill(&mut n);
        n
    }

    pub(super) fn new(
        cfg: DoubleSymmetricConfig,
        circle_key: CircleRootKey,
        sock: TraversalSocket,
        predictor: Option<SymmetricPortPredictor>,
    ) -> Self {
        let now = Instant::now();
        let punch_started_at = now + cfg.punch_start_delay;
        Self {
            cfg,
            circle_key,
            sock,
            active_path: TraversalTransportPath::EncryptedRelay,
            borrow_endpoint: None,
            direct_peer_addr: None,
            predictor,
            punch_started_at,
            last_punch_round: None,
            active_punch_nonces: Vec::with_capacity(4),
            pending_challenge: None,
            punch_exhausted: false,
            next_control_seq: 1,
            inflight: VecMap::new(),
            next_probe_seq: 1,
            pending_probe: None,
            last_probe_sent: now,
            consecutive_direct_failures: 0,
            direct_rtts_us: Vec::with_capacity(MAX_DIRECT_RTT_SAMPLES),
            promotions: 0,
            fallbacks: 0,
            relay_frames_sent: 0,
            direct_frames_sent: 0,
            borrow_frames_sent: 0,
            control_retransmits: 0,
            acked_control_frames: 0,
            cross_circle_rejected: 0,
            forged_packets_rejected: 0,
            circle_borrow_denied: None,
        }
    }

    pub(super) fn active_target_addr(&self) -> SocketAddr {
        match &self.active_path {
            TraversalTransportPath::DirectP2p => {
                self.direct_peer_addr.unwrap_or(self.cfg.relay_addr)
            }
            TraversalTransportPath::CircleExitBorrow { .. } => {
                self.borrow_endpoint.unwrap_or(self.cfg.relay_addr)
            }
            TraversalTransportPath::EncryptedRelay => self.cfg.relay_addr,
        }
    }

    pub(super) async fn send_frame(
        &self,
        kind: NatTraversalFrameKind,
        seq: u64,
        nonce: [u8; 12],
        payload: Vec<u8>,
        dst: SocketAddr,
    ) -> bool {
        let frame = NatTraversalFrame {
            kind,
            circle_tag: [0u8; 8],
            session_id: self.cfg.session_id,
            sender_tag: self.cfg.local_tag,
            target_tag: self.cfg.remote_tag,
            seq,
            nonce,
            payload,
        };
        let Ok(wire) = frame.seal(&self.circle_key, &self.cfg.circle_id) else {
            return false;
        };
        self.sock.send_to(&wire, dst).await.is_ok()
    }

    pub(super) async fn send_control_wire(&mut self, seq: u64, payload: Vec<u8>) {
        let dst = self.active_target_addr();
        if self
            .send_frame(
                NatTraversalFrameKind::ControlData,
                seq,
                Self::random_nonce(),
                payload,
                dst,
            )
            .await
        {
            match self.active_path {
                TraversalTransportPath::DirectP2p => {
                    self.direct_frames_sent = self.direct_frames_sent.saturating_add(1);
                }
                TraversalTransportPath::CircleExitBorrow { .. } => {
                    self.borrow_frames_sent = self.borrow_frames_sent.saturating_add(1);
                }
                TraversalTransportPath::EncryptedRelay => {
                    self.relay_frames_sent = self.relay_frames_sent.saturating_add(1);
                }
            }
        }
    }

    pub(super) fn record_direct_rtt(&mut self, rtt_us: u64) {
        if self.direct_rtts_us.len() >= MAX_DIRECT_RTT_SAMPLES {
            self.direct_rtts_us.remove(0);
        }
        self.direct_rtts_us.push(rtt_us);
    }

    pub(super) async fn promote_to_direct(&mut self, peer_addr: SocketAddr, rtt_us: Option<u64>) {
        let was_direct = self.active_path == TraversalTransportPath::DirectP2p;
        self.direct_peer_addr = Some(peer_addr);
        self.active_path = TraversalTransportPath::DirectP2p;
        self.consecutive_direct_failures = 0;
        if let Some(us) = rtt_us {
            self.record_direct_rtt(us);
        }
        if !was_direct {
            self.promotions = self.promotions.saturating_add(1);
            self.retransmit_all_inflight().await;
        }
    }

    pub(super) async fn activate_fallback_path(&mut self, count_as_fallback: bool) {
        let was_direct = self.active_path == TraversalTransportPath::DirectP2p;
        if let Some(borrow) = self.cfg.circle_borrow.as_mut() {
            match borrow.resolve_same_circle_exit(&self.cfg.circle_id) {
                Ok((path, endpoint)) => {
                    self.active_path = path;
                    self.borrow_endpoint = endpoint;
                    self.circle_borrow_denied = None;
                    if let Some(ep) = endpoint {
                        let _ = self
                            .send_frame(
                                NatTraversalFrameKind::RelayRegister,
                                0,
                                Self::random_nonce(),
                                Vec::new(),
                                ep,
                            )
                            .await;
                    }
                }
                Err(reason) => {
                    self.active_path = TraversalTransportPath::EncryptedRelay;
                    self.borrow_endpoint = None;
                    self.circle_borrow_denied = Some(reason);
                }
            }
        } else {
            self.active_path = TraversalTransportPath::EncryptedRelay;
            self.borrow_endpoint = None;
        }
        if count_as_fallback && was_direct {
            self.fallbacks = self.fallbacks.saturating_add(1);
            self.retransmit_all_inflight().await;
        }
    }

    async fn retransmit_all_inflight(&mut self) {
        let now = Instant::now();
        let pending: Vec<(u64, Vec<u8>)> = self
            .inflight
            .iter_mut()
            .map(|(seq, item)| {
                item.last_sent_at = now;
                (*seq, item.payload.clone())
            })
            .collect();
        for (seq, payload) in pending {
            self.control_retransmits = self.control_retransmits.saturating_add(1);
            self.send_control_wire(seq, payload).await;
        }
    }

    pub(super) async fn run(mut self, mut cmd_rx: mpsc::Receiver<SessionCmd>) {
        let mut ticker: Interval = tokio::time::interval(Duration::from_millis(5));
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut buf = [0u8; 2048];
        loop {
            tokio::select! {
                res = self.sock.recv_from(&mut buf) => {
                    match res {
                        Ok((n, src)) => self.on_packet(&buf[..n], src).await,
                        Err(_) => break,
                    }
                }
                cmd = cmd_rx.recv() => {
                    match cmd {
                        Some(SessionCmd::SendControl { payload, ack_tx }) => {
                            let seq = self.next_control_seq;
                            self.next_control_seq = self.next_control_seq.saturating_add(1);
                            let now = Instant::now();
                            self.inflight.insert(seq, InflightControl {
                                payload: payload.clone(),
                                enqueued_at: now,
                                last_sent_at: now,
                                ack_tx,
                            });
                            self.send_control_wire(seq, payload).await;
                        }
                        Some(SessionCmd::Telemetry(tx)) => { let _ = tx.send(self.snapshot()); }
                        None => break,
                    }
                }
                _ = ticker.tick() => self.on_tick().await,
            }
        }
    }
}
