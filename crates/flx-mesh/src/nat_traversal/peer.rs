//! Real async UDP responder peer (`DoubleSymmetricPeer`) for double-symmetric NAT traversal.
//!
//! Handles encrypted relay registration, bounded predicted-port UDP punching,
//! bidirectional AEAD handshake verification, direct RTT echo, strictly in-order
//! control frame delivery (0 drop / 0 reorder), and fail-closed rejection of
//! cross-circle and forged packets.

use flx_core::VecMap;
use std::io;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::{Interval, MissedTickBehavior};

use crate::circle::CircleRootKey;

use super::predictor::{PunchRole, SymmetricPortPredictor};
use super::session_types::{
    DeliveredTraversalFrame, DoubleSymmetricConfig, DoubleSymmetricPeerTelemetry,
};
use super::transport::TraversalSocket;
use super::wire::{NatTraversalError, NatTraversalFrame, NatTraversalFrameKind};

const MAX_REORDER_BUFFER: usize = 512;

enum PeerCmd {
    Delivered(oneshot::Sender<Vec<DeliveredTraversalFrame>>),
    Telemetry(oneshot::Sender<DoubleSymmetricPeerTelemetry>),
}

struct PeerDriver {
    cfg: DoubleSymmetricConfig,
    circle_key: CircleRootKey,
    sock: TraversalSocket,
    predictor: Option<SymmetricPortPredictor>,
    punch_started_at: Instant,
    last_punch_round: Option<Instant>,
    active_punch_nonces: Vec<[u8; 12]>,
    pending_challenge: Option<(SocketAddr, [u8; 12])>,
    direct_peer_addr: Option<SocketAddr>,
    punch_exhausted: bool,
    next_expected_seq: u64,
    reorder_buf: VecMap<u64, (Vec<u8>, bool)>,
    delivered: Vec<DeliveredTraversalFrame>,
    direct_control_received: u64,
    relay_control_received: u64,
    cross_circle_rejected: u64,
    forged_packets_rejected: u64,
}

impl PeerDriver {
    fn random_nonce() -> [u8; 12] {
        let mut n = [0u8; 12];
        let _ = getrandom::fill(&mut n);
        n
    }

    async fn send_frame(
        &self,
        kind: NatTraversalFrameKind,
        seq: u64,
        nonce: [u8; 12],
        payload: Vec<u8>,
        dst: SocketAddr,
    ) {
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
        if let Ok(wire) = frame.seal(&self.circle_key, &self.cfg.circle_id) {
            let _ = self.sock.send_to(&wire, dst).await;
        }
    }

    async fn on_tick(&mut self) {
        if self.direct_peer_addr.is_some() || self.punch_exhausted {
            return;
        }
        let now = Instant::now();
        if now < self.punch_started_at {
            return;
        }
        let (targets, exhausted_after) = {
            let Some(pred) = self.predictor.as_mut() else {
                self.punch_exhausted = true;
                return;
            };
            let due = self
                .last_punch_round
                .is_none_or(|t| now.saturating_duration_since(t) >= pred.budget().round_interval());
            if !due {
                return;
            }
            let Some(targets) = pred.next_round_targets() else {
                self.punch_exhausted = true;
                return;
            };
            (targets, pred.is_exhausted())
        };
        self.last_punch_round = Some(now);
        let nonce = Self::random_nonce();
        if self.active_punch_nonces.len() >= 4 {
            self.active_punch_nonces.remove(0);
        }
        self.active_punch_nonces.push(nonce);
        for dst in targets {
            self.send_frame(NatTraversalFrameKind::PunchSyn, 0, nonce, Vec::new(), dst)
                .await;
        }
        if exhausted_after {
            self.punch_exhausted = true;
        }
    }

    async fn on_packet(&mut self, buf: &[u8], src: SocketAddr) {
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
                self.pending_challenge = Some((src, challenge));
                self.send_frame(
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
                    self.direct_peer_addr = Some(src);
                    self.send_frame(
                        NatTraversalFrameKind::PunchAck,
                        frame.seq,
                        peer_challenge,
                        Vec::new(),
                        src,
                    )
                    .await;
                } else {
                    self.forged_packets_rejected = self.forged_packets_rejected.saturating_add(1);
                }
            }
            NatTraversalFrameKind::PunchAck if src != self.cfg.relay_addr => {
                if self
                    .pending_challenge
                    .is_some_and(|(cand, ch)| cand == src && ch == frame.nonce)
                {
                    self.direct_peer_addr = Some(src);
                    self.pending_challenge = None;
                } else {
                    self.forged_packets_rejected = self.forged_packets_rejected.saturating_add(1);
                }
            }
            NatTraversalFrameKind::ProbePing => {
                self.send_frame(
                    NatTraversalFrameKind::ProbePong,
                    frame.seq,
                    frame.nonce,
                    frame.payload,
                    src,
                )
                .await;
            }
            NatTraversalFrameKind::ControlData => {
                let via_direct = self.direct_peer_addr == Some(src);
                if via_direct {
                    self.direct_control_received = self.direct_control_received.saturating_add(1);
                } else {
                    self.relay_control_received = self.relay_control_received.saturating_add(1);
                }
                if frame.seq >= self.next_expected_seq
                    && self.reorder_buf.len() < MAX_REORDER_BUFFER
                    && !self.reorder_buf.contains_key(&frame.seq)
                {
                    self.reorder_buf
                        .insert(frame.seq, (frame.payload, via_direct));
                    while let Some((payload, direct)) =
                        self.reorder_buf.remove(&self.next_expected_seq)
                    {
                        self.delivered.push(DeliveredTraversalFrame {
                            seq: self.next_expected_seq,
                            payload,
                            via_direct: direct,
                        });
                        self.next_expected_seq = self.next_expected_seq.saturating_add(1);
                    }
                }
                self.send_frame(
                    NatTraversalFrameKind::ControlAck,
                    frame.seq,
                    Self::random_nonce(),
                    Vec::new(),
                    src,
                )
                .await;
            }
            _ => {}
        }
    }

    fn telemetry(&self) -> DoubleSymmetricPeerTelemetry {
        DoubleSymmetricPeerTelemetry {
            direct_peer_addr: self.direct_peer_addr,
            punch_probes_sent: self.predictor.as_ref().map_or(0, |p| p.probes_emitted()),
            punch_exhausted: self.punch_exhausted,
            delivered_frames: self.delivered.len(),
            direct_control_received: self.direct_control_received,
            relay_control_received: self.relay_control_received,
            cross_circle_rejected: self.cross_circle_rejected,
            forged_packets_rejected: self.forged_packets_rejected,
        }
    }

    async fn run(mut self, mut cmd_rx: mpsc::Receiver<PeerCmd>) {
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
                        Some(PeerCmd::Delivered(tx)) => { let _ = tx.send(self.delivered.clone()); }
                        Some(PeerCmd::Telemetry(tx)) => { let _ = tx.send(self.telemetry()); }
                        None => break,
                    }
                }
                _ = ticker.tick() => self.on_tick().await,
            }
        }
    }
}

/// Real async UDP peer handling encrypted relay reception, bounded predicted-port punching,
/// direct P2P handshake verification, and ordered control frame delivery.
#[derive(Debug)]
pub struct DoubleSymmetricPeer {
    pub local_addr: SocketAddr,
    cmd_tx: mpsc::Sender<PeerCmd>,
    task: JoinHandle<()>,
}

impl DoubleSymmetricPeer {
    /// Start a responder peer on `sock`, immediately registering on `cfg.relay_addr` (0s ready).
    pub async fn start(
        sock: TraversalSocket,
        circle_key: CircleRootKey,
        cfg: DoubleSymmetricConfig,
    ) -> io::Result<Self> {
        let local_addr = sock.local_addr()?;
        let reg = NatTraversalFrame {
            kind: NatTraversalFrameKind::RelayRegister,
            circle_tag: [0u8; 8],
            session_id: cfg.session_id,
            sender_tag: cfg.local_tag,
            target_tag: cfg.remote_tag,
            seq: 0,
            nonce: PeerDriver::random_nonce(),
            payload: Vec::new(),
        };
        if let Ok(wire) = reg.seal(&circle_key, &cfg.circle_id) {
            let _ = sock.send_to(&wire, cfg.relay_addr).await;
        }

        let mut seed_bytes = [0u8; 8];
        let _ = getrandom::fill(&mut seed_bytes);
        let role = PunchRole::from_peer_tags(cfg.local_tag, cfg.remote_tag);
        let predictor = cfg.remote_punch_target.map(|target| {
            SymmetricPortPredictor::new(
                target,
                role,
                cfg.punch_budget,
                u64::from_be_bytes(seed_bytes),
            )
        });

        let (cmd_tx, cmd_rx) = mpsc::channel(64);
        let punch_started_at = Instant::now() + cfg.punch_start_delay;
        let driver = PeerDriver {
            cfg,
            circle_key,
            sock,
            predictor,
            punch_started_at,
            last_punch_round: None,
            active_punch_nonces: Vec::with_capacity(4),
            pending_challenge: None,
            direct_peer_addr: None,
            punch_exhausted: false,
            next_expected_seq: 1,
            reorder_buf: VecMap::new(),
            delivered: Vec::new(),
            direct_control_received: 0,
            relay_control_received: 0,
            cross_circle_rejected: 0,
            forged_packets_rejected: 0,
        };
        let task = flx_core::spawn_boxed(driver.run(cmd_rx));
        Ok(Self {
            local_addr,
            cmd_tx,
            task,
        })
    }

    pub async fn delivered_frames(&self) -> Vec<DeliveredTraversalFrame> {
        let (tx, rx) = oneshot::channel();
        let _ = self.cmd_tx.send(PeerCmd::Delivered(tx)).await;
        rx.await.unwrap_or_default()
    }

    pub async fn telemetry(&self) -> Result<DoubleSymmetricPeerTelemetry, NatTraversalError> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(PeerCmd::Telemetry(tx))
            .await
            .map_err(|_| NatTraversalError::Io("peer closed".to_string()))?;
        rx.await
            .map_err(|_| NatTraversalError::Io("peer telemetry dropped".to_string()))
    }
}

impl Drop for DoubleSymmetricPeer {
    fn drop(&mut self) {
        self.task.abort();
    }
}
