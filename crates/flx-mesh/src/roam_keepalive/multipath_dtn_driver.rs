//! Async multi-path concurrent probing + bounded DTN outage replay driver & public handle
//! ([`MultipathDtnSession`]).

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::{Interval, MissedTickBehavior, timeout};

use crate::circle::CircleRootKey;

use super::dtn_queue::{DtnEnqueueOutcome, DtnOutageQueue, DtnPriority};
use super::multipath_dtn::{
    CandidatePathSpec, DtnWireFrame, DtnWireKind, MultipathDtnConfig, MultipathDtnTelemetry,
    PathSlot,
};
use super::types::RoamError;

enum DriverCmd {
    Enqueue {
        priority: DtnPriority,
        payload: Vec<u8>,
        reply: oneshot::Sender<DtnEnqueueOutcome>,
    },
    WaitDrained(oneshot::Sender<()>),
    Telemetry(oneshot::Sender<MultipathDtnTelemetry>),
}

#[derive(Default)]
struct DriverCounters {
    path_switches: u64,
    outage_events: u64,
    recoveries: u64,
    frames_sent: u64,
    frames_acked: u64,
    dtn_buffered: u64,
    dtn_replayed: u64,
}

struct MultipathDtnDriver {
    circle_id: String,
    circle_key: CircleRootKey,
    session_id: [u8; 16],
    cfg: MultipathDtnConfig,
    sock: UdpSocket,
    paths: Vec<PathSlot>,
    active_idx: Option<usize>,
    in_outage: bool,
    next_probe_seq: u64,
    next_ctrl_seq: u64,
    next_non_ctrl_seq: u64,
    last_probe_tick: Instant,
    dtn: DtnOutageQueue,
    drain_waiters: Vec<oneshot::Sender<()>>,
    stats: DriverCounters,
}

impl MultipathDtnDriver {
    async fn run(mut self, mut cmd_rx: mpsc::Receiver<DriverCmd>) {
        self.send_concurrent_probes(Instant::now()).await;
        let tick_ms = (self.cfg.probe_interval.as_millis() as u64 / 2).clamp(2, 10);
        let mut ticker: Interval = tokio::time::interval(Duration::from_millis(tick_ms));
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut buf = [0u8; 2048];
        loop {
            tokio::select! {
                res = self.sock.recv_from(&mut buf) => match res {
                    Ok((n, src)) => self.on_packet(&buf[..n], src).await,
                    Err(_) => break,
                },
                cmd = cmd_rx.recv() => match cmd {
                    Some(cmd) => self.on_cmd(cmd).await,
                    None => break,
                },
                _ = ticker.tick() => self.on_tick().await,
            }
        }
    }

    async fn on_cmd(&mut self, cmd: DriverCmd) {
        match cmd {
            DriverCmd::Enqueue {
                priority,
                payload,
                reply,
            } => {
                let is_ctrl = priority == DtnPriority::CriticalControl;
                let seq = if is_ctrl {
                    self.next_ctrl_seq
                } else {
                    self.next_non_ctrl_seq
                };
                let now = Instant::now();
                let during_outage = self.active_idx.is_none();
                let outcome = self.dtn.enqueue(seq, priority, payload, now, during_outage);
                if matches!(outcome, DtnEnqueueOutcome::Enqueued { .. }) {
                    if is_ctrl {
                        self.next_ctrl_seq = self.next_ctrl_seq.saturating_add(1);
                    } else {
                        self.next_non_ctrl_seq = self.next_non_ctrl_seq.saturating_add(1);
                    }
                    if during_outage {
                        self.stats.dtn_buffered = self.stats.dtn_buffered.saturating_add(1);
                    } else {
                        self.flush_pending(now, false).await;
                    }
                }
                let _ = reply.send(outcome);
            }
            DriverCmd::WaitDrained(tx) => {
                if self.dtn.is_empty() {
                    let _ = tx.send(());
                } else {
                    self.drain_waiters.push(tx);
                }
            }
            DriverCmd::Telemetry(tx) => {
                let _ = tx.send(self.snapshot());
            }
        }
    }

    async fn on_packet(&mut self, raw: &[u8], _src: SocketAddr) {
        let Ok(frame) = DtnWireFrame::decode_verified(raw, &self.circle_key, &self.circle_id)
        else {
            return;
        };
        if frame.session_id != self.session_id {
            return;
        }
        let now = Instant::now();
        match frame.kind {
            DtnWireKind::ProbePong => {
                if let Some(slot) = self.paths.iter_mut().find(|p| p.spec.id == frame.path_id) {
                    slot.on_pong(frame.seq, now);
                }
                self.reselect_best_path(now).await;
            }
            DtnWireKind::DtnAck if self.dtn.ack(frame.priority, frame.seq).is_some() => {
                self.stats.frames_acked = self.stats.frames_acked.saturating_add(1);
                if self.dtn.is_empty() {
                    for tx in self.drain_waiters.drain(..) {
                        let _ = tx.send(());
                    }
                }
            }
            _ => {}
        }
    }

    async fn on_tick(&mut self) {
        let now = Instant::now();
        let mut any_timeout = false;
        for slot in &mut self.paths {
            if slot.check_timeout(
                now,
                self.cfg.probe_timeout,
                self.cfg.outage_timeout_threshold,
            ) {
                any_timeout = true;
            }
        }
        if any_timeout {
            self.reselect_best_path(now).await;
        }
        if now.saturating_duration_since(self.last_probe_tick) >= self.cfg.probe_interval {
            self.send_concurrent_probes(now).await;
        }
        if self.active_idx.is_some() && !self.dtn.is_empty() {
            self.flush_pending(now, false).await;
        }
    }

    async fn send_concurrent_probes(&mut self, now: Instant) {
        self.last_probe_tick = now;
        for slot in &mut self.paths {
            if slot.pending_probe.is_some() {
                continue;
            }
            let seq = self.next_probe_seq;
            self.next_probe_seq = self.next_probe_seq.saturating_add(1);
            let frame = DtnWireFrame {
                kind: DtnWireKind::ProbePing,
                path_id: slot.spec.id,
                priority: DtnPriority::CriticalControl,
                session_id: self.session_id,
                seq,
                payload: Vec::new(),
            };
            if let Ok(wire) = frame.encode_signed(&self.circle_key, &self.circle_id)
                && self.sock.send_to(&wire, slot.spec.addr).await.is_ok()
            {
                slot.probes_sent = slot.probes_sent.saturating_add(1);
                slot.pending_probe = Some((seq, now));
            }
        }
    }

    async fn reselect_best_path(&mut self, now: Instant) {
        let best = self
            .paths
            .iter()
            .enumerate()
            .filter(|(_, p)| p.reachable)
            .min_by_key(|(_, p)| (p.score(), p.spec.id))
            .map(|(idx, p)| (idx, p.score()));

        match (self.active_idx, best) {
            (Some(_), None) => {
                self.active_idx = None;
                self.in_outage = true;
                self.stats.outage_events = self.stats.outage_events.saturating_add(1);
            }
            (None, Some((new_idx, _))) => {
                self.active_idx = Some(new_idx);
                if self.in_outage {
                    self.in_outage = false;
                    self.stats.recoveries = self.stats.recoveries.saturating_add(1);
                    self.flush_pending(now, true).await;
                } else {
                    self.flush_pending(now, false).await;
                }
            }
            (Some(cur_idx), Some((best_idx, best_score))) if cur_idx != best_idx => {
                let cur_reachable = self.paths[cur_idx].reachable;
                let cur_score = self.paths[cur_idx].score();
                let should_switch = !cur_reachable
                    || cur_score > best_score.saturating_add(self.cfg.switch_hysteresis_us);
                if should_switch {
                    self.active_idx = Some(best_idx);
                    self.stats.path_switches = self.stats.path_switches.saturating_add(1);
                    if !self.dtn.is_empty() {
                        self.flush_pending(now, true).await;
                    }
                }
            }
            _ => {}
        }
    }

    async fn flush_pending(&mut self, now: Instant, force_replay: bool) {
        let Some(idx) = self.active_idx else {
            return;
        };
        let target = self.paths[idx].spec;
        let mut replayed_count = 0u64;
        let mut wires = Vec::new();
        for frame in self.dtn.iter_mut() {
            let due = force_replay
                || frame.last_sent.is_none_or(|t| {
                    now.saturating_duration_since(t) >= self.cfg.retransmit_interval
                });
            if !due {
                continue;
            }
            let wire_frame = DtnWireFrame {
                kind: DtnWireKind::DtnData,
                path_id: target.id,
                priority: frame.priority,
                session_id: self.session_id,
                seq: frame.seq,
                payload: frame.payload.clone(),
            };
            if let Ok(wire) = wire_frame.encode_signed(&self.circle_key, &self.circle_id) {
                frame.last_sent = Some(now);
                if frame.buffered_during_outage {
                    replayed_count = replayed_count.saturating_add(1);
                }
                wires.push(wire);
            }
        }
        for wire in wires {
            if self.sock.send_to(&wire, target.addr).await.is_ok() {
                self.stats.frames_sent = self.stats.frames_sent.saturating_add(1);
            }
        }
        if force_replay && replayed_count > 0 {
            self.dtn.record_replayed(replayed_count);
            self.stats.dtn_replayed = self.stats.dtn_replayed.saturating_add(replayed_count);
        }
    }

    fn snapshot(&self) -> MultipathDtnTelemetry {
        let active = self.active_idx.map(|i| self.paths[i].spec);
        MultipathDtnTelemetry {
            active_path_id: active.map(|s| s.id),
            active_path_kind: active.map(|s| s.kind),
            all_paths_down: self.active_idx.is_none(),
            path_switches: self.stats.path_switches,
            outage_events: self.stats.outage_events,
            recoveries: self.stats.recoveries,
            frames_sent: self.stats.frames_sent,
            frames_acked: self.stats.frames_acked,
            dtn_buffered_during_outage: self.stats.dtn_buffered,
            dtn_replayed_on_recovery: self.stats.dtn_replayed,
            dtn_stats: self.dtn.stats(),
            paths: self.paths.iter().map(PathSlot::snapshot).collect(),
        }
    }
}

/// Real async multi-path concurrent probing + bounded DTN outage session handle.
#[derive(Debug)]
pub struct MultipathDtnSession {
    cmd_tx: mpsc::Sender<DriverCmd>,
    task: JoinHandle<()>,
}

impl MultipathDtnSession {
    /// Start a real loopback UDP session probing all registered `paths` concurrently.
    pub async fn start_loopback(
        circle_id: impl Into<String>,
        circle_key: CircleRootKey,
        session_id: [u8; 16],
        paths: Vec<CandidatePathSpec>,
        cfg: MultipathDtnConfig,
    ) -> Result<Self, RoamError> {
        if paths.is_empty() {
            return Err(RoamError::MalformedFrame(
                "at least one candidate path required",
            ));
        }
        let sock = UdpSocket::bind("127.0.0.1:0")
            .await
            .map_err(|e| RoamError::Io(e.to_string()))?;
        let (cmd_tx, cmd_rx) = mpsc::channel(512);
        let now = Instant::now();
        let driver = MultipathDtnDriver {
            circle_id: circle_id.into(),
            circle_key,
            session_id,
            cfg,
            sock,
            paths: paths.into_iter().map(PathSlot::new).collect(),
            active_idx: None,
            in_outage: false,
            next_probe_seq: 1,
            next_ctrl_seq: 1,
            next_non_ctrl_seq: 1,
            last_probe_tick: now.checked_sub(cfg.probe_interval).unwrap_or(now),
            dtn: DtnOutageQueue::new(cfg.dtn),
            drain_waiters: Vec::new(),
            stats: DriverCounters::default(),
        };
        let task = flx_core::spawn_boxed(driver.run(cmd_rx));
        Ok(Self { cmd_tx, task })
    }

    /// Enqueue a frame for immediate send (when a path is up) or bounded DTN outage buffering.
    pub async fn enqueue_frame(
        &self,
        priority: DtnPriority,
        payload: Vec<u8>,
    ) -> Result<DtnEnqueueOutcome, RoamError> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(DriverCmd::Enqueue {
                priority,
                payload,
                reply: tx,
            })
            .await
            .map_err(|_| RoamError::SessionClosed)?;
        rx.await.map_err(|_| RoamError::SessionClosed)
    }

    /// Wait until every currently buffered/in-flight frame has been ACKed end-to-end.
    pub async fn wait_all_acked(&self, max_wait: Duration) -> Result<(), RoamError> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(DriverCmd::WaitDrained(tx))
            .await
            .map_err(|_| RoamError::SessionClosed)?;
        timeout(max_wait, rx)
            .await
            .map_err(|_| RoamError::Timeout)?
            .map_err(|_| RoamError::SessionClosed)
    }

    /// Fetch a consistent live telemetry snapshot including per-path EWMA metrics & DTN stats.
    pub async fn telemetry(&self) -> Result<MultipathDtnTelemetry, RoamError> {
        let (tx, rx) = oneshot::channel();
        self.cmd_tx
            .send(DriverCmd::Telemetry(tx))
            .await
            .map_err(|_| RoamError::SessionClosed)?;
        rx.await.map_err(|_| RoamError::SessionClosed)
    }
}

impl Drop for MultipathDtnSession {
    fn drop(&mut self) {
        self.task.abort();
    }
}
