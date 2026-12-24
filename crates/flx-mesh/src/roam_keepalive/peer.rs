//! Real async UDP responder peer (`RoamUdpPeer`) enforcing circle-keyed MAC verification,
//! monotonic `migration_epoch` 3-way challenge/confirm handshakes, zero-leakage cross-circle
//! isolation, and zero-drop/zero-reorder reliable control delivery.

use flx_core::VecMap;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;

use tokio::net::UdpSocket;
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

use crate::circle::CircleRootKey;
use crate::path_probe::DeliveredControlFrame;
use crate::replay::ReplayWindow;

use super::types::{RoamError, RoamPathSlot, RoamPeerTelemetry};
use super::wire::{RoamFrameKind, RoamWireFrame, peek_roam_frame_kind};

const MAX_PENDING_CHALLENGES: usize = 64;
const MAX_REORDER_BUFFER: usize = 256;

#[derive(Debug, Clone, Copy)]
struct PendingChallenge {
    client_nonce: [u8; 16],
    challenge_nonce: [u8; 16],
    created_tick: u64,
}

#[derive(Debug, Clone, Copy)]
struct ConfirmedBinding {
    addr: SocketAddr,
    epoch: u64,
    challenge_nonce: [u8; 16],
    client_nonce: [u8; 16],
}

#[derive(Debug)]
struct PeerState {
    circle_id: String,
    circle_key: CircleRootKey,
    session_id: [u8; 16],
    slot_addr: [Option<SocketAddr>; 2],
    slot_epoch: [u64; 2],
    last_confirmed: [Option<ConfirmedBinding>; 2],
    max_epoch: u64,
    tick: u64,
    pending_challenges: VecMap<(SocketAddr, u8, u64), PendingChallenge>,
    probe_replay: [ReplayWindow; 2],
    next_expected_seq: u64,
    reorder_buf: VecMap<u64, DeliveredControlFrame>,
    delivered: Vec<DeliveredControlFrame>,
    duplicates_ignored: u64,
    migrations_accepted: u64,
    rejected_spoofed_migrations: u64,
    rejected_cross_circle: u64,
    probes_answered: u64,
    control_acks_sent: u64,
}

impl PeerState {
    fn new(circle_id: String, circle_key: CircleRootKey, session_id: [u8; 16]) -> Self {
        Self {
            circle_id,
            circle_key,
            session_id,
            slot_addr: [None, None],
            slot_epoch: [0, 0],
            last_confirmed: [None, None],
            max_epoch: 0,
            tick: 0,
            pending_challenges: VecMap::new(),
            probe_replay: [ReplayWindow::new(), ReplayWindow::new()],
            next_expected_seq: 1,
            reorder_buf: VecMap::new(),
            delivered: Vec::new(),
            duplicates_ignored: 0,
            migrations_accepted: 0,
            rejected_spoofed_migrations: 0,
            rejected_cross_circle: 0,
            probes_answered: 0,
            control_acks_sent: 0,
        }
    }

    fn reject_spoof(&mut self) -> Option<Vec<u8>> {
        self.rejected_spoofed_migrations = self.rejected_spoofed_migrations.saturating_add(1);
        None
    }

    fn handle_datagram(&mut self, buf: &[u8], src: SocketAddr) -> Option<Vec<u8>> {
        let frame = match RoamWireFrame::decode_verified(buf, &self.circle_key, &self.circle_id) {
            Ok(f) => f,
            Err(RoamError::CrossCircleRejected) => {
                self.rejected_cross_circle = self.rejected_cross_circle.saturating_add(1);
                if peek_roam_frame_kind(buf).is_some_and(RoamFrameKind::is_migration) {
                    return self.reject_spoof();
                }
                return None;
            }
            Err(RoamError::InvalidAuth) => return self.reject_spoof(),
            Err(_) => {
                if peek_roam_frame_kind(buf).is_some_and(RoamFrameKind::is_migration) {
                    return self.reject_spoof();
                }
                return None;
            }
        };

        if frame.session_id != self.session_id {
            return self.reject_spoof();
        }

        match frame.kind {
            RoamFrameKind::MigrateInit => self.handle_migrate_init(frame, src),
            RoamFrameKind::MigrateConfirm => self.handle_migrate_confirm(frame, src),
            RoamFrameKind::ProbePing => self.handle_probe_ping(frame, src),
            RoamFrameKind::ControlData => self.handle_control_data(frame, src),
            _ => None,
        }
    }

    fn handle_migrate_init(&mut self, frame: RoamWireFrame, src: SocketAddr) -> Option<Vec<u8>> {
        let slot = frame.path_slot.index();
        if frame.migration_epoch <= self.slot_epoch[slot] || frame.migration_epoch < self.max_epoch
        {
            return self.reject_spoof();
        }
        self.tick = self.tick.saturating_add(1);
        let key = (src, frame.path_slot as u8, frame.migration_epoch);
        let challenge_nonce = if let Some(existing) = self.pending_challenges.get_mut(&key)
            && existing.client_nonce == frame.nonce
        {
            existing.created_tick = self.tick;
            existing.challenge_nonce
        } else {
            let mut nonce = [0u8; 16];
            getrandom::fill(&mut nonce).ok()?;
            if !self.pending_challenges.contains_key(&key)
                && self.pending_challenges.len() >= MAX_PENDING_CHALLENGES
                && let Some(oldest) = self
                    .pending_challenges
                    .iter()
                    .min_by_key(|(_, v)| v.created_tick)
                    .map(|(&k, _)| k)
            {
                self.pending_challenges.remove(&oldest);
            }
            self.pending_challenges.insert(
                key,
                PendingChallenge {
                    client_nonce: frame.nonce,
                    challenge_nonce: nonce,
                    created_tick: self.tick,
                },
            );
            nonce
        };
        self.sign_reply(
            RoamFrameKind::MigrateChallenge,
            frame.path_slot,
            frame.migration_epoch,
            0,
            challenge_nonce,
            frame.nonce.to_vec(),
        )
    }

    fn handle_migrate_confirm(&mut self, frame: RoamWireFrame, src: SocketAddr) -> Option<Vec<u8>> {
        let slot = frame.path_slot.index();
        if let Some(prev) = self.last_confirmed[slot]
            && prev.addr == src
            && prev.epoch == frame.migration_epoch
            && prev.challenge_nonce == frame.nonce
            && frame.payload.as_slice() == prev.client_nonce.as_slice()
        {
            return self.sign_reply(
                RoamFrameKind::MigrateAck,
                frame.path_slot,
                frame.migration_epoch,
                0,
                prev.challenge_nonce,
                prev.client_nonce.to_vec(),
            );
        }

        if frame.migration_epoch <= self.slot_epoch[slot] || frame.migration_epoch < self.max_epoch
        {
            return self.reject_spoof();
        }
        let key = (src, frame.path_slot as u8, frame.migration_epoch);
        let Some(pending) = self.pending_challenges.get(&key).copied() else {
            return self.reject_spoof();
        };
        if pending.challenge_nonce != frame.nonce
            || frame.payload.as_slice() != pending.client_nonce.as_slice()
        {
            return self.reject_spoof();
        }

        self.pending_challenges.remove(&key);
        self.slot_addr[slot] = Some(src);
        self.slot_epoch[slot] = frame.migration_epoch;
        self.max_epoch = self.max_epoch.max(frame.migration_epoch);
        self.last_confirmed[slot] = Some(ConfirmedBinding {
            addr: src,
            epoch: frame.migration_epoch,
            challenge_nonce: pending.challenge_nonce,
            client_nonce: pending.client_nonce,
        });
        self.migrations_accepted = self.migrations_accepted.saturating_add(1);

        self.sign_reply(
            RoamFrameKind::MigrateAck,
            frame.path_slot,
            frame.migration_epoch,
            0,
            pending.challenge_nonce,
            pending.client_nonce.to_vec(),
        )
    }

    fn handle_probe_ping(&mut self, frame: RoamWireFrame, src: SocketAddr) -> Option<Vec<u8>> {
        let slot = frame.path_slot.index();
        if self.slot_addr[slot] != Some(src)
            || frame.migration_epoch != self.slot_epoch[slot]
            || frame.seq == 0
            || self.probe_replay[slot].check_and_accept(frame.seq).is_err()
        {
            return self.reject_spoof();
        }
        self.probes_answered = self.probes_answered.saturating_add(1);
        self.sign_reply(
            RoamFrameKind::ProbePong,
            frame.path_slot,
            frame.migration_epoch,
            frame.seq,
            frame.nonce,
            frame.payload,
        )
    }

    fn handle_control_data(&mut self, frame: RoamWireFrame, src: SocketAddr) -> Option<Vec<u8>> {
        let slot = frame.path_slot.index();
        if self.slot_addr[slot] != Some(src)
            || frame.migration_epoch != self.slot_epoch[slot]
            || frame.seq == 0
        {
            return self.reject_spoof();
        }
        let (seq, epoch, nonce) = (frame.seq, frame.migration_epoch, frame.nonce);
        if !self.ingest_control(seq, epoch, frame.payload) {
            return None;
        }
        self.control_acks_sent = self.control_acks_sent.saturating_add(1);
        self.sign_reply(
            RoamFrameKind::ControlAck,
            frame.path_slot,
            epoch,
            seq,
            nonce,
            Vec::new(),
        )
    }

    fn ingest_control(&mut self, seq: u64, epoch: u64, payload: Vec<u8>) -> bool {
        if seq < self.next_expected_seq || self.reorder_buf.contains_key(&seq) {
            self.duplicates_ignored = self.duplicates_ignored.saturating_add(1);
            return true;
        }
        let item = DeliveredControlFrame {
            seq,
            path_epoch: epoch.min(u32::MAX as u64) as u32,
            payload,
        };
        if seq == self.next_expected_seq {
            self.delivered.push(item);
            self.next_expected_seq = self.next_expected_seq.saturating_add(1);
            while let Some(next) = self.reorder_buf.remove(&self.next_expected_seq) {
                self.delivered.push(next);
                self.next_expected_seq = self.next_expected_seq.saturating_add(1);
            }
            return true;
        }
        if seq
            > self
                .next_expected_seq
                .saturating_add(MAX_REORDER_BUFFER as u64)
            || self.reorder_buf.len() >= MAX_REORDER_BUFFER
        {
            return false;
        }
        self.reorder_buf.insert(seq, item);
        true
    }

    fn sign_reply(
        &self,
        kind: RoamFrameKind,
        path_slot: RoamPathSlot,
        migration_epoch: u64,
        seq: u64,
        nonce: [u8; 16],
        payload: Vec<u8>,
    ) -> Option<Vec<u8>> {
        RoamWireFrame {
            kind,
            path_slot,
            circle_tag: [0u8; 8],
            session_id: self.session_id,
            migration_epoch,
            seq,
            nonce,
            payload,
        }
        .encode_signed(&self.circle_key, &self.circle_id)
        .ok()
    }

    fn telemetry(&self) -> RoamPeerTelemetry {
        RoamPeerTelemetry {
            migration_epoch: self.max_epoch,
            relay_epoch: self.slot_epoch[RoamPathSlot::Relay.index()],
            direct_epoch: self.slot_epoch[RoamPathSlot::Direct.index()],
            authorized_relay_addr: self.slot_addr[RoamPathSlot::Relay.index()],
            authorized_direct_addr: self.slot_addr[RoamPathSlot::Direct.index()],
            migrations_accepted: self.migrations_accepted,
            rejected_spoofed_migrations: self.rejected_spoofed_migrations,
            rejected_cross_circle: self.rejected_cross_circle,
            probes_answered: self.probes_answered,
            control_frames_delivered: self.delivered.len() as u64,
            control_duplicates_ignored: self.duplicates_ignored,
            control_acks_sent: self.control_acks_sent,
        }
    }
}

/// Real async UDP peer bound to `127.0.0.1:0` handling circle-authenticated migration,
/// hole-punch probes, and zero-drop ordered control frames with zero-leakage fail-closed drops.
#[derive(Debug)]
pub struct RoamUdpPeer {
    pub listen_addr: SocketAddr,
    state: Arc<Mutex<PeerState>>,
    task: JoinHandle<()>,
}

impl RoamUdpPeer {
    pub async fn start_loopback(
        circle_id: impl Into<String>,
        circle_key: CircleRootKey,
        session_id: [u8; 16],
    ) -> io::Result<Self> {
        let sock = UdpSocket::bind("127.0.0.1:0").await?;
        let listen_addr = sock.local_addr()?;
        let state = Arc::new(Mutex::new(PeerState::new(
            circle_id.into(),
            circle_key,
            session_id,
        )));
        let st = Arc::clone(&state);

        let task = flx_core::spawn_boxed(async move {
            let mut buf = [0u8; 2048];
            while let Ok((n, src)) = sock.recv_from(&mut buf).await {
                let reply = st.lock().await.handle_datagram(&buf[..n], src);
                if let Some(wire) = reply {
                    let _ = sock.send_to(&wire, src).await;
                }
            }
        });

        Ok(Self {
            listen_addr,
            state,
            task,
        })
    }

    pub async fn delivered_frames(&self) -> Vec<DeliveredControlFrame> {
        self.state.lock().await.delivered.clone()
    }

    pub async fn telemetry(&self) -> RoamPeerTelemetry {
        self.state.lock().await.telemetry()
    }
}

impl Drop for RoamUdpPeer {
    fn drop(&mut self) {
        self.task.abort();
    }
}
