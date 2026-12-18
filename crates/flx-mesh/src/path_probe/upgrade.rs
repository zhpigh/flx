//! Real async UDP closed-loop `RelayFallback` -> UDP hole-punch -> `LanDirect`/`P2pPunch`
//! auto-upgrade and millisecond-level relay fallback session with zero-drop, zero-reorder
//! reliable control frames.

use std::collections::BTreeMap;
use std::io;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::{Interval, MissedTickBehavior, timeout};

use crate::replay::ReplayWindow;

use super::control_wire::{CONTROL_WIRE_MAGIC, ControlWireFrame, ControlWireKind};
use super::switcher::PathSwitchEngine;
use super::types::{
    ControlSendReceipt, DirectUpgradeConfig, DirectUpgradeTelemetry, PathProbeObservation,
    PathSwitchDecision, PathTier,
};
use super::udp::percentile_u64;
use super::wire::{PathProbeError, UDP_PROBE_MAGIC, UdpProbeKind, UdpProbePacket};

const MAX_DIRECT_RTT_SAMPLES: usize = 512;

enum DriverCmd {
    SendControl {
        payload: Vec<u8>,
        ack_tx: oneshot::Sender<Result<ControlSendReceipt, PathProbeError>>,
    },
    Telemetry(oneshot::Sender<DirectUpgradeTelemetry>),
}

struct PendingProbe {
    seq: u64,
    nonce: [u8; 16],
    sent_at_us: u64,
    started: Instant,
    tier: PathTier,
}

struct UpgradeDriver {
    session_id: [u8; 16],
    cfg: DirectUpgradeConfig,
    sock: UdpSocket,
    relay_addr: SocketAddr,
    direct_addr: SocketAddr,
    engine: PathSwitchEngine,
    origin: Instant,
    next_probe_seq: u64,
    probe_replay: ReplayWindow,
    pending_probe: Option<PendingProbe>,
    last_probe_sent: Instant,
    ack_waiters: BTreeMap<u64, oneshot::Sender<Result<ControlSendReceipt, PathProbeError>>>,
    inflight_last_sent: BTreeMap<u64, Instant>,
    direct_rtts_us: Vec<u64>,
    direct_loss_start: Option<Instant>,
    last_fallback_ms: Option<u64>,
    promotions: u64,
    fallbacks: u64,
    relay_frames_sent: u64,
    direct_frames_sent: u64,
    control_retransmits: u64,
    probes_sent: u64,
    probes_succeeded: u64,
    probes_failed: u64,
}

impl UpgradeDriver {
    fn active_addr(&self) -> SocketAddr {
        match self.engine.active_path() {
            PathTier::RelayFallback => self.relay_addr,
            PathTier::LanDirect | PathTier::P2pPunch => self.direct_addr,
        }
    }

    async fn send_wire_control(&mut self, seq: u64, path_epoch: u32, payload: Vec<u8>) {
        if let Ok(wire) = ControlWireFrame::data(self.session_id, seq, path_epoch, payload).encode()
        {
            let target = self.active_addr();
            if self.sock.send_to(&wire, target).await.is_ok() {
                if self.engine.active_path() == PathTier::RelayFallback {
                    self.relay_frames_sent = self.relay_frames_sent.saturating_add(1);
                } else {
                    self.direct_frames_sent = self.direct_frames_sent.saturating_add(1);
                }
            }
        }
    }

    async fn retransmit_all_pending(&mut self) {
        let now = Instant::now();
        for frame in self.engine.pending_control_frames() {
            self.control_retransmits = self.control_retransmits.saturating_add(1);
            self.inflight_last_sent.insert(frame.seq, now);
            self.send_wire_control(frame.seq, frame.path_epoch, frame.payload)
                .await;
        }
    }

    async fn handle_switch_decision(&mut self, dec: PathSwitchDecision) {
        if let PathSwitchDecision::Switched { from, to, .. } = dec {
            if from == PathTier::RelayFallback && to != PathTier::RelayFallback {
                self.promotions = self.promotions.saturating_add(1);
                self.direct_loss_start = None;
            } else if to == PathTier::RelayFallback && from != PathTier::RelayFallback {
                self.fallbacks = self.fallbacks.saturating_add(1);
                let elapsed = self
                    .direct_loss_start
                    .take()
                    .map_or(0, |s| s.elapsed().as_millis().min(u64::MAX as u128) as u64);
                self.last_fallback_ms = Some(elapsed);
            }
            self.retransmit_all_pending().await;
        }
    }

    async fn on_tick(&mut self) {
        let now = Instant::now();

        if let Some(p) = &self.pending_probe
            && p.started.elapsed() >= self.cfg.probe_timeout
        {
            let expired = self.pending_probe.take().expect("checked pending");
            self.probes_failed = self.probes_failed.saturating_add(1);
            if self.engine.active_path() == expired.tier && self.direct_loss_start.is_none() {
                self.direct_loss_start = Some(expired.started);
            }
            let dec = self
                .engine
                .observe(PathProbeObservation::timeout(expired.tier));
            self.handle_switch_decision(dec).await;
        }

        if self.pending_probe.is_none()
            && now.saturating_duration_since(self.last_probe_sent) >= self.cfg.probe_interval
        {
            let mut nonce = [0u8; 16];
            if getrandom::fill(&mut nonce).is_ok() {
                let seq = self.next_probe_seq;
                self.next_probe_seq = self.next_probe_seq.saturating_add(1).max(1);
                let sent_at_us = self.origin.elapsed().as_micros().min(u64::MAX as u128) as u64;
                let ping = UdpProbePacket::ping(seq, nonce, sent_at_us).encode();
                if self.sock.send_to(&ping, self.direct_addr).await.is_ok() {
                    let started = Instant::now();
                    self.last_probe_sent = started;
                    self.probes_sent = self.probes_sent.saturating_add(1);
                    self.pending_probe = Some(PendingProbe {
                        seq,
                        nonce,
                        sent_at_us,
                        started,
                        tier: self.cfg.direct_tier,
                    });
                }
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
            self.control_retransmits = self.control_retransmits.saturating_add(1);
            self.inflight_last_sent.insert(frame.seq, now);
            self.send_wire_control(frame.seq, frame.path_epoch, frame.payload)
                .await;
        }
    }

    async fn on_packet(&mut self, buf: &[u8], src: SocketAddr) {
        if buf.len() >= 4 && buf[0..4] == UDP_PROBE_MAGIC {
            if src != self.direct_addr {
                return;
            }
            let Ok(reply) = UdpProbePacket::decode(buf) else {
                return;
            };
            let matches = reply.kind == UdpProbeKind::Pong
                && self.pending_probe.as_ref().is_some_and(|p| {
                    p.seq == reply.seq && p.nonce == reply.nonce && p.sent_at_us == reply.sent_at_us
                });
            if !matches || self.probe_replay.check_and_accept(reply.seq).is_err() {
                return;
            }
            if let Some(p) = self.pending_probe.take() {
                let rtt_us = p.started.elapsed().as_micros().min(u64::MAX as u128) as u64;
                self.probes_succeeded = self.probes_succeeded.saturating_add(1);
                self.direct_loss_start = None;
                if self.direct_rtts_us.len() >= MAX_DIRECT_RTT_SAMPLES {
                    self.direct_rtts_us.remove(0);
                }
                self.direct_rtts_us.push(rtt_us);
                let dec = self
                    .engine
                    .observe(PathProbeObservation::success(p.tier, rtt_us, 0));
                self.handle_switch_decision(dec).await;
            }
            return;
        }

        if buf.len() >= 4
            && buf[0..4] == CONTROL_WIRE_MAGIC
            && (src == self.relay_addr || src == self.direct_addr)
            && let Ok(frame) = ControlWireFrame::decode(buf)
            && frame.kind == ControlWireKind::Ack
            && frame.session_id == self.session_id
        {
            let _ = self.engine.ack_control(frame.seq);
            self.inflight_last_sent.remove(&frame.seq);
            if let Some(tx) = self.ack_waiters.remove(&frame.seq) {
                let _ = tx.send(Ok(ControlSendReceipt {
                    seq: frame.seq,
                    acked_on_path: self.engine.active_path(),
                }));
            }
        }
    }

    fn snapshot(&self) -> DirectUpgradeTelemetry {
        let tel = self.engine.telemetry();
        let mut sorted = self.direct_rtts_us.clone();
        sorted.sort_unstable();
        DirectUpgradeTelemetry {
            active_path: tel.active_path,
            path_epoch: tel.path_epoch,
            promotions: self.promotions,
            fallbacks: self.fallbacks,
            flaps_suppressed: tel.flaps_suppressed,
            relay_frames_sent: self.relay_frames_sent,
            direct_frames_sent: self.direct_frames_sent,
            control_retransmits: self.control_retransmits,
            pending_control_frames: tel.pending_control_frames,
            delivered_control_frames: tel.delivered_control_frames,
            direct_p50_rtt_us: percentile_u64(&sorted, 50),
            direct_p99_rtt_us: percentile_u64(&sorted, 99),
            direct_samples: sorted.len(),
            last_fallback_ms: self.last_fallback_ms,
            probes_sent: self.probes_sent,
            probes_succeeded: self.probes_succeeded,
            probes_failed: self.probes_failed,
        }
    }

    async fn run(mut self, mut cmd_rx: mpsc::Receiver<DriverCmd>) {
        let tick_ms = (self.cfg.probe_interval.as_millis() as u64 / 2).clamp(2, 10);
        let mut ticker: Interval = tokio::time::interval(Duration::from_millis(tick_ms));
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
                        Some(DriverCmd::SendControl { payload, ack_tx }) => {
                            match self.engine.enqueue_control(payload) {
                                Ok(frame) => {
                                    self.inflight_last_sent.insert(frame.seq, Instant::now());
                                    self.ack_waiters.insert(frame.seq, ack_tx);
                                    self.send_wire_control(frame.seq, frame.path_epoch, frame.payload).await;
                                }
                                Err(err) => {
                                    let _ = ack_tx.send(Err(err));
                                }
                            }
                        }
                        Some(DriverCmd::Telemetry(tx)) => {
                            let _ = tx.send(self.snapshot());
                        }
                        None => break,
                    }
                }
                _ = ticker.tick() => {
                    self.on_tick().await;
                }
            }
        }
    }
}

/// Real async closed-loop session: starts immediately on `RelayFallback` (0s first-connect),
/// continuously hole-punches `direct_addr` in the background, auto-promotes to direct P2P/LAN
/// once hysteresis streak passes, and falls back to `RelayFallback` in milliseconds on cut.
#[derive(Debug)]
pub struct RelayDirectUpgradeSession {
    cmd_tx: mpsc::Sender<DriverCmd>,
    max_send_wait: Duration,
    task: JoinHandle<()>,
}

impl RelayDirectUpgradeSession {
    pub async fn start_loopback(
        session_id: [u8; 16],
        relay_addr: SocketAddr,
        direct_addr: SocketAddr,
        mut cfg: DirectUpgradeConfig,
    ) -> io::Result<Self> {
        if cfg.direct_tier == PathTier::RelayFallback {
            cfg.direct_tier = PathTier::LanDirect;
        }
        let sock = UdpSocket::bind("127.0.0.1:0").await?;
        let mut engine = PathSwitchEngine::new(session_id, PathTier::RelayFallback, cfg.switch);
        match cfg.direct_tier {
            PathTier::LanDirect => engine.set_path_available(PathTier::P2pPunch, false),
            PathTier::P2pPunch => engine.set_path_available(PathTier::LanDirect, false),
            PathTier::RelayFallback => {}
        }

        let (cmd_tx, cmd_rx) = mpsc::channel(256);
        let origin = Instant::now();
        let driver = UpgradeDriver {
            session_id,
            cfg,
            sock,
            relay_addr,
            direct_addr,
            engine,
            origin,
            next_probe_seq: 1,
            probe_replay: ReplayWindow::new(),
            pending_probe: None,
            last_probe_sent: origin.checked_sub(cfg.probe_interval).unwrap_or(origin),
            ack_waiters: BTreeMap::new(),
            inflight_last_sent: BTreeMap::new(),
            direct_rtts_us: Vec::with_capacity(MAX_DIRECT_RTT_SAMPLES),
            direct_loss_start: None,
            last_fallback_ms: None,
            promotions: 0,
            fallbacks: 0,
            relay_frames_sent: 0,
            direct_frames_sent: 0,
            control_retransmits: 0,
            probes_sent: 0,
            probes_succeeded: 0,
            probes_failed: 0,
        };
        let task = flx_core::spawn_boxed(driver.run(cmd_rx));
        Ok(Self {
            cmd_tx,
            max_send_wait: cfg.max_send_wait,
            task,
        })
    }

    /// Send a reliable control frame over the active UDP path and await real end-to-end ACK.
    pub async fn send_control(
        &self,
        payload: Vec<u8>,
    ) -> Result<ControlSendReceipt, PathProbeError> {
        let (ack_tx, ack_rx) = oneshot::channel();
        self.cmd_tx
            .send(DriverCmd::SendControl { payload, ack_tx })
            .await
            .map_err(|_| PathProbeError::Io("upgrade session closed".to_string()))?;
        timeout(self.max_send_wait, ack_rx)
            .await
            .map_err(|_| PathProbeError::Timeout)?
            .map_err(|_| PathProbeError::Io("ack channel dropped".to_string()))?
    }

    /// Fetch a consistent live telemetry snapshot from the background driver.
    pub async fn telemetry(&self) -> Result<DirectUpgradeTelemetry, PathProbeError> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(DriverCmd::Telemetry(tx))
            .await
            .map_err(|_| PathProbeError::Io("upgrade session closed".to_string()))?;
        rx.await
            .map_err(|_| PathProbeError::Io("telemetry channel dropped".to_string()))
    }
}

impl Drop for RelayDirectUpgradeSession {
    fn drop(&mut self) {
        self.task.abort();
    }
}
