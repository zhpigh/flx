//! Configuration, statistics, and byte-bounded in-memory queues/caches for `LocalMeshRelay`.

use flx_core::VecMap;
use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, mpsc, watch};

pub const MAX_RELAY_FRAME_BYTES: usize = 65_536;
pub const DEFAULT_RESUME_GRACE_SECS: u64 = 30;
pub const DEFAULT_HANDSHAKE_TIMEOUT_SECS: u64 = 5;
pub const DEFAULT_FRAME_BODY_TIMEOUT_SECS: u64 = 10;
pub const DEFAULT_MAX_ACTIVE_PEERS: usize = 1024;
pub const DEFAULT_MAX_SESSIONS: usize = 2048;
pub const DEFAULT_DATA_QUEUE_CAP: usize = 64;
pub const DEFAULT_DATA_QUEUE_MAX_BYTES: usize = 1024 * 1024;
pub const DEFAULT_RESUME_CACHE_CAP: usize = 64;
pub const DEFAULT_RESUME_CACHE_MAX_BYTES: usize = 256 * 1024;
pub const DEFAULT_GLOBAL_RESUME_CACHE_MAX_BYTES: usize = 4 * 1024 * 1024;
pub const DEFAULT_PER_SENDER_CACHE_CAP: usize = 16;
pub const DEFAULT_PER_SENDER_CACHE_MAX_BYTES: usize = 64 * 1024;

pub const RELAY_V2_MAGIC: [u8; 8] = *b"FLXR2\x00\x00\x02";
pub const CTRL_MAGIC_PING: [u8; 4] = *b"FLXP";
pub const CTRL_MAGIC_PONG: [u8; 4] = *b"FLXQ";
pub const CTRL_MAGIC_CONTROL: [u8; 4] = *b"FLXC";
pub const CTRL_MAGIC_ACK: [u8; 4] = *b"FLXA";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RelayConfig {
    pub listen_addr: SocketAddr,
    pub resume_grace: Duration,
    pub handshake_timeout: Duration,
    pub frame_body_timeout: Duration,
    pub max_active_peers: usize,
    pub max_sessions: usize,
    pub data_queue_cap: usize,
    pub data_queue_max_bytes: usize,
    pub resume_cache_cap: usize,
    pub resume_cache_max_bytes: usize,
    pub global_resume_cache_max_bytes: usize,
    pub per_sender_cache_cap: usize,
    pub per_sender_cache_max_bytes: usize,
}

impl RelayConfig {
    pub fn loopback() -> Self {
        Self::new(
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
            Duration::from_secs(DEFAULT_RESUME_GRACE_SECS),
        )
    }

    pub fn new(listen_addr: SocketAddr, resume_grace: Duration) -> Self {
        Self {
            listen_addr,
            resume_grace,
            handshake_timeout: Duration::from_secs(DEFAULT_HANDSHAKE_TIMEOUT_SECS),
            frame_body_timeout: Duration::from_secs(DEFAULT_FRAME_BODY_TIMEOUT_SECS),
            max_active_peers: DEFAULT_MAX_ACTIVE_PEERS,
            max_sessions: DEFAULT_MAX_SESSIONS,
            data_queue_cap: DEFAULT_DATA_QUEUE_CAP,
            data_queue_max_bytes: DEFAULT_DATA_QUEUE_MAX_BYTES,
            resume_cache_cap: DEFAULT_RESUME_CACHE_CAP,
            resume_cache_max_bytes: DEFAULT_RESUME_CACHE_MAX_BYTES,
            global_resume_cache_max_bytes: DEFAULT_GLOBAL_RESUME_CACHE_MAX_BYTES,
            per_sender_cache_cap: DEFAULT_PER_SENDER_CACHE_CAP,
            per_sender_cache_max_bytes: DEFAULT_PER_SENDER_CACHE_MAX_BYTES,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayStats {
    pub active_peers: usize,
    pub dormant_sessions: usize,
    pub total_sessions: usize,
    pub cached_resume_bytes: usize,
    pub resumed_sessions: u64,
    pub expired_sessions: u64,
    pub rejected_connections: u64,
    pub dropped_slow_frames: u64,
    pub pongs_sent: u64,
}

/// Per-peer bounded data queue enforcing BOTH frame count and byte ceilings (drop-oldest).
#[derive(Debug)]
pub(crate) struct BoundedDataQueue {
    frames: VecDeque<Vec<u8>>,
    bytes: usize,
}

impl BoundedDataQueue {
    pub(crate) fn with_capacity(cap: usize) -> Self {
        Self {
            frames: VecDeque::with_capacity(cap),
            bytes: 0,
        }
    }

    pub(crate) fn push_bounded(
        &mut self,
        wire: Vec<u8>,
        max_frames: usize,
        max_bytes: usize,
    ) -> u64 {
        if wire.len() > max_bytes || max_frames == 0 {
            return 1;
        }
        let mut dropped = 0u64;
        while self.frames.len() >= max_frames || self.bytes.saturating_add(wire.len()) > max_bytes {
            let Some(old) = self.frames.pop_front() else {
                break;
            };
            self.bytes = self.bytes.saturating_sub(old.len());
            dropped += 1;
        }
        self.bytes = self.bytes.saturating_add(wire.len());
        self.frames.push_back(wire);
        dropped
    }

    pub(crate) fn pop(&mut self) -> Option<Vec<u8>> {
        let frame = self.frames.pop_front()?;
        self.bytes = self.bytes.saturating_sub(frame.len());
        Some(frame)
    }
}

#[derive(Debug)]
pub(crate) struct CachedControlFrame {
    pub(crate) src_tag: [u8; 8],
    pub(crate) seq: u64,
    pub(crate) wire: Vec<u8>,
}

#[derive(Debug)]
pub(crate) struct SessionState {
    pub(crate) server_verifier: [u8; 32],
    pub(crate) group_verifier: [u8; 32],
    pub(crate) acked_seq: u64,
    pub(crate) cached_control: VecDeque<CachedControlFrame>,
    pub(crate) cached_bytes: usize,
    pub(crate) disconnected_at: Option<Instant>,
}

impl SessionState {
    pub(crate) fn new(server_verifier: [u8; 32], group_verifier: [u8; 32], acked_seq: u64) -> Self {
        Self {
            server_verifier,
            group_verifier,
            acked_seq,
            cached_control: VecDeque::new(),
            cached_bytes: 0,
            disconnected_at: None,
        }
    }

    /// Advance ACK watermark and return total bytes freed from `cached_control`.
    pub(crate) fn advance_ack(&mut self, ack: u64) -> usize {
        self.acked_seq = self.acked_seq.max(ack);
        let floor = self.acked_seq;
        let before = self.cached_bytes;
        self.cached_control.retain(|f| f.seq > floor);
        self.cached_bytes = self.cached_control.iter().map(|f| f.wire.len()).sum();
        before.saturating_sub(self.cached_bytes)
    }

    /// Attempt to cache a control frame respecting per-sender, per-session, and global byte caps.
    /// Returns bytes added (`0` if rejected due to quota/cap overflow — never evicts other senders).
    pub(crate) fn try_cache_control(
        &mut self,
        src_tag: [u8; 8],
        seq: u64,
        wire: Vec<u8>,
        cfg: &RelayConfig,
        global_cached_bytes: usize,
    ) -> usize {
        if seq <= self.acked_seq {
            return 0;
        }
        let len = wire.len();
        if self.cached_control.len() >= cfg.resume_cache_cap
            || self.cached_bytes.saturating_add(len) > cfg.resume_cache_max_bytes
            || global_cached_bytes.saturating_add(len) > cfg.global_resume_cache_max_bytes
        {
            return 0;
        }
        let (mut sender_frames, mut sender_bytes) = (0usize, 0usize);
        for item in &self.cached_control {
            if item.src_tag == src_tag {
                sender_frames += 1;
                sender_bytes = sender_bytes.saturating_add(item.wire.len());
            }
        }
        if sender_frames >= cfg.per_sender_cache_cap
            || sender_bytes.saturating_add(len) > cfg.per_sender_cache_max_bytes
        {
            return 0;
        }
        self.cached_bytes = self.cached_bytes.saturating_add(len);
        self.cached_control
            .push_back(CachedControlFrame { src_tag, seq, wire });
        len
    }
}

pub(crate) type DataQueue = Arc<StdMutex<BoundedDataQueue>>;

#[derive(Debug)]
pub(crate) struct PeerHandshake {
    pub(crate) tag: [u8; 8],
    pub(crate) server_verifier: [u8; 32],
    pub(crate) group_verifier: [u8; 32],
    pub(crate) last_acked_seq: u64,
}

#[derive(Debug)]
pub(crate) struct ActivePeer {
    pub(crate) conn_id: u64,
    pub(crate) ctrl_tx: mpsc::Sender<Vec<u8>>,
    pub(crate) data_queue: DataQueue,
    pub(crate) data_notify: Arc<Notify>,
    pub(crate) peer_stop: watch::Sender<bool>,
}

#[derive(Debug, Default)]
pub(crate) struct HubInner {
    pub(crate) active: VecMap<[u8; 8], ActivePeer>,
    pub(crate) sessions: VecMap<[u8; 8], SessionState>,
    pub(crate) global_cached_bytes: usize,
    pub(crate) next_conn_id: u64,
    pub(crate) resumed_sessions: u64,
    pub(crate) expired_sessions: u64,
    pub(crate) rejected_connections: u64,
}

impl HubInner {
    pub(crate) fn snapshot_stats(&self, dropped_slow_frames: u64, pongs_sent: u64) -> RelayStats {
        RelayStats {
            active_peers: self.active.len(),
            dormant_sessions: self
                .sessions
                .values()
                .filter(|s| s.disconnected_at.is_some())
                .count(),
            total_sessions: self.sessions.len(),
            cached_resume_bytes: self.global_cached_bytes,
            resumed_sessions: self.resumed_sessions,
            expired_sessions: self.expired_sessions,
            rejected_connections: self.rejected_connections,
            dropped_slow_frames,
            pongs_sent,
        }
    }

    pub(crate) fn admit_and_attach(
        &mut self,
        hs: PeerHandshake,
        cfg: &RelayConfig,
        ctrl_tx: mpsc::Sender<Vec<u8>>,
        data_queue: DataQueue,
        data_notify: Arc<Notify>,
        peer_stop: watch::Sender<bool>,
    ) -> Option<(u64, Vec<Vec<u8>>)> {
        if let Some(sess) = self.sessions.get(&hs.tag) {
            if sess.server_verifier != hs.server_verifier
                || sess.group_verifier != hs.group_verifier
            {
                self.rejected_connections += 1;
                return None;
            }
        } else if self.sessions.len() >= cfg.max_sessions {
            self.rejected_connections += 1;
            return None;
        }
        if !self.active.contains_key(&hs.tag) && self.active.len() >= cfg.max_active_peers {
            self.rejected_connections += 1;
            return None;
        }

        let replay = if let Some(s) = self.sessions.get_mut(&hs.tag) {
            let resumed = s.disconnected_at.take().is_some();
            let freed = s.advance_ack(hs.last_acked_seq);
            let pending = s.cached_control.iter().map(|f| f.wire.clone()).collect();
            self.global_cached_bytes = self.global_cached_bytes.saturating_sub(freed);
            self.resumed_sessions += u64::from(resumed);
            pending
        } else {
            self.sessions.insert(
                hs.tag,
                SessionState::new(hs.server_verifier, hs.group_verifier, hs.last_acked_seq),
            );
            Vec::new()
        };

        self.next_conn_id += 1;
        let conn_id = self.next_conn_id;
        let peer = ActivePeer {
            conn_id,
            ctrl_tx,
            data_queue,
            data_notify,
            peer_stop,
        };
        if let Some(prev) = self.active.insert(hs.tag, peer) {
            let _ = prev.peer_stop.send(true);
        }
        Some((conn_id, replay))
    }
}
