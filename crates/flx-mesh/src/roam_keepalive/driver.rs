//! Async background event-loop driver state & command/timer dispatch for `RoamKeepaliveSession`.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Interval, MissedTickBehavior};

use crate::circle::CircleRootKey;
use crate::path_probe::{PathSwitchEngine, PathTier};
use crate::replay::ReplayWindow;

use super::types::{
    RoamControlReceipt, RoamError, RoamKeepaliveConfig, RoamKeepaliveTelemetry, RoamPathSlot,
};

pub(super) const MAX_DIRECT_RTT_SAMPLES: usize = 512;

pub(super) enum DriverCmd {
    SendControl {
        payload: Vec<u8>,
        ack_tx: oneshot::Sender<Result<RoamControlReceipt, RoamError>>,
    },
    RebindLocalSocket {
        new_direct_addr: Option<SocketAddr>,
        reply_tx: oneshot::Sender<Result<u64, RoamError>>,
    },
    UpdateDirectEndpoint {
        new_direct_addr: SocketAddr,
        reply_tx: oneshot::Sender<Result<u64, RoamError>>,
    },
    Telemetry(oneshot::Sender<RoamKeepaliveTelemetry>),
}

pub(super) struct DriverInit {
    pub circle_id: String,
    pub circle_key: CircleRootKey,
    pub session_id: [u8; 16],
    pub cfg: RoamKeepaliveConfig,
    pub sock: UdpSocket,
    pub local_addr: SocketAddr,
    pub relay_addr: SocketAddr,
    pub direct_addr: SocketAddr,
    pub engine: PathSwitchEngine,
    pub bootstrap_tx: oneshot::Sender<Result<u64, RoamError>>,
}

#[derive(Debug, Clone, Copy)]
pub(super) enum SlotState {
    Migrating {
        epoch: u64,
        client_nonce: [u8; 16],
        challenge_nonce: Option<[u8; 16]>,
        last_sent: Instant,
    },
    Confirmed {
        epoch: u64,
    },
}

impl SlotState {
    pub(super) const fn confirmed_epoch(self) -> Option<u64> {
        match self {
            Self::Confirmed { epoch } => Some(epoch),
            Self::Migrating { .. } => None,
        }
    }
}

pub(super) struct ActiveRoam {
    pub started: Instant,
    pub epoch: u64,
    pub counts_as_roam: bool,
    pub reply_tx: Option<oneshot::Sender<Result<u64, RoamError>>>,
}

pub(super) struct PendingProbe {
    pub seq: u64,
    pub epoch: u64,
    pub nonce: [u8; 16],
    pub sent_at_us: u64,
    pub started: Instant,
    pub tier: PathTier,
}

pub(super) struct RoamDriver {
    pub circle_id: String,
    pub circle_key: CircleRootKey,
    pub session_id: [u8; 16],
    pub cfg: RoamKeepaliveConfig,
    pub sock: UdpSocket,
    pub local_addr: SocketAddr,
    pub relay_addr: SocketAddr,
    pub direct_addr: SocketAddr,
    pub engine: PathSwitchEngine,
    pub origin: Instant,
    pub migration_epoch: u64,
    pub slots: [SlotState; 2],
    pub active_roam: Option<ActiveRoam>,
    pub direct_recovery_start: Option<Instant>,
    pub direct_loss_start: Option<Instant>,
    pub next_probe_seq: u64,
    pub probe_replay: ReplayWindow,
    pub pending_probe: Option<PendingProbe>,
    pub last_probe_sent: Instant,
    pub ack_waiters: BTreeMap<u64, oneshot::Sender<Result<RoamControlReceipt, RoamError>>>,
    pub inflight_last_sent: BTreeMap<u64, Instant>,
    pub inflight_deadlines: BTreeMap<u64, Instant>,
    pub direct_rtts_us: Vec<u64>,
    pub roam_count: u64,
    pub last_handoff_ms: Option<u64>,
    pub max_handoff_ms: u64,
    pub last_direct_upgrade_ms: Option<u64>,
    pub control_frames_sent: u64,
    pub control_frames_acked: u64,
    pub control_frames_lost: u64,
    pub control_retransmits: u64,
    pub direct_upgrades: u64,
    pub relay_fallbacks: u64,
    pub rejected_spoofed_migrations: u64,
    pub rejected_cross_circle: u64,
    pub relay_frames_sent: u64,
    pub direct_frames_sent: u64,
}

impl RoamDriver {
    pub(super) fn new(init: DriverInit) -> Self {
        let origin = Instant::now();
        let placeholder = SlotState::Migrating {
            epoch: 1,
            client_nonce: [0u8; 16],
            challenge_nonce: None,
            last_sent: origin,
        };
        Self {
            circle_id: init.circle_id,
            circle_key: init.circle_key,
            session_id: init.session_id,
            cfg: init.cfg,
            sock: init.sock,
            local_addr: init.local_addr,
            relay_addr: init.relay_addr,
            direct_addr: init.direct_addr,
            engine: init.engine,
            origin,
            migration_epoch: 1,
            slots: [placeholder, placeholder],
            active_roam: Some(ActiveRoam {
                started: origin,
                epoch: 1,
                counts_as_roam: false,
                reply_tx: Some(init.bootstrap_tx),
            }),
            direct_recovery_start: Some(origin),
            direct_loss_start: None,
            next_probe_seq: 1,
            probe_replay: ReplayWindow::new(),
            pending_probe: None,
            last_probe_sent: origin
                .checked_sub(init.cfg.probe_interval)
                .unwrap_or(origin),
            ack_waiters: BTreeMap::new(),
            inflight_last_sent: BTreeMap::new(),
            inflight_deadlines: BTreeMap::new(),
            direct_rtts_us: Vec::with_capacity(MAX_DIRECT_RTT_SAMPLES),
            roam_count: 0,
            last_handoff_ms: None,
            max_handoff_ms: 0,
            last_direct_upgrade_ms: None,
            control_frames_sent: 0,
            control_frames_acked: 0,
            control_frames_lost: 0,
            control_retransmits: 0,
            direct_upgrades: 0,
            relay_fallbacks: 0,
            rejected_spoofed_migrations: 0,
            rejected_cross_circle: 0,
            relay_frames_sent: 0,
            direct_frames_sent: 0,
        }
    }

    pub(super) async fn run(mut self, mut cmd_rx: mpsc::Receiver<DriverCmd>) {
        self.start_slot_migration(RoamPathSlot::Relay, 1).await;
        self.start_slot_migration(RoamPathSlot::Direct, 1).await;

        let tick_ms = (self.cfg.probe_interval.as_millis() as u64 / 2).clamp(2, 8);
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
                        Some(cmd) => self.on_command(cmd).await,
                        None => break,
                    }
                }
                _ = ticker.tick() => {
                    self.on_tick().await;
                }
            }
        }
    }

    async fn on_command(&mut self, cmd: DriverCmd) {
        match cmd {
            DriverCmd::SendControl { payload, ack_tx } => {
                self.cmd_send_control(payload, ack_tx).await;
            }
            DriverCmd::RebindLocalSocket {
                new_direct_addr,
                reply_tx,
            } => {
                self.cmd_rebind_socket(new_direct_addr, reply_tx).await;
            }
            DriverCmd::UpdateDirectEndpoint {
                new_direct_addr,
                reply_tx,
            } => {
                let started = Instant::now();
                self.direct_addr = new_direct_addr;
                if self.engine.active_path() != PathTier::RelayFallback {
                    self.relay_fallbacks = self.relay_fallbacks.saturating_add(1);
                }
                let _ = self.engine.force_switch(PathTier::RelayFallback);
                self.pending_probe = None;
                self.direct_loss_start = None;
                self.direct_recovery_start = Some(started);
                self.migration_epoch = self.migration_epoch.saturating_add(1);
                let epoch = self.migration_epoch;
                self.start_slot_migration(RoamPathSlot::Direct, epoch).await;
                let _ = reply_tx.send(Ok(epoch));
            }
            DriverCmd::Telemetry(tx) => {
                let _ = tx.send(self.snapshot());
            }
        }
    }

    async fn cmd_send_control(
        &mut self,
        payload: Vec<u8>,
        ack_tx: oneshot::Sender<Result<RoamControlReceipt, RoamError>>,
    ) {
        match self.engine.enqueue_control(payload) {
            Ok(frame) => {
                let now = Instant::now();
                self.control_frames_sent = self.control_frames_sent.saturating_add(1);
                self.ack_waiters.insert(frame.seq, ack_tx);
                self.inflight_deadlines
                    .insert(frame.seq, now + self.cfg.max_send_wait);
                if self.send_control_wire(frame.seq, frame.payload).await {
                    self.inflight_last_sent.insert(frame.seq, now);
                }
            }
            Err(err) => {
                let mapped = match err {
                    crate::path_probe::PathProbeError::ControlQueueFull { cap } => {
                        RoamError::ControlQueueFull { cap }
                    }
                    other => RoamError::Io(other.to_string()),
                };
                let _ = ack_tx.send(Err(mapped));
            }
        }
    }

    async fn cmd_rebind_socket(
        &mut self,
        new_direct_addr: Option<SocketAddr>,
        reply_tx: oneshot::Sender<Result<u64, RoamError>>,
    ) {
        let started = Instant::now();
        let new_sock = match UdpSocket::bind("127.0.0.1:0").await {
            Ok(s) => s,
            Err(e) => {
                let _ = reply_tx.send(Err(RoamError::Io(e.to_string())));
                return;
            }
        };
        let new_local = match new_sock.local_addr() {
            Ok(a) => a,
            Err(e) => {
                let _ = reply_tx.send(Err(RoamError::Io(e.to_string())));
                return;
            }
        };
        self.sock = new_sock;
        self.local_addr = new_local;
        if let Some(addr) = new_direct_addr {
            self.direct_addr = addr;
        }
        if self.engine.active_path() != PathTier::RelayFallback {
            self.relay_fallbacks = self.relay_fallbacks.saturating_add(1);
        }
        let _ = self.engine.force_switch(PathTier::RelayFallback);
        self.pending_probe = None;
        self.direct_loss_start = None;
        self.direct_recovery_start = Some(started);
        self.migration_epoch = self.migration_epoch.saturating_add(1);
        let epoch = self.migration_epoch;
        if let Some(mut prev) = self.active_roam.take()
            && let Some(tx) = prev.reply_tx.take()
        {
            let _ = tx.send(Err(RoamError::Timeout));
        }
        self.active_roam = Some(ActiveRoam {
            started,
            epoch,
            counts_as_roam: true,
            reply_tx: Some(reply_tx),
        });
        self.start_slot_migration(RoamPathSlot::Relay, epoch).await;
        self.start_slot_migration(RoamPathSlot::Direct, epoch).await;
    }
}
