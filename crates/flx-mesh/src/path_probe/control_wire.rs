//! Compact UDP control-plane wire framing (`FLXC`) and real loopback multiplexed peer
//! (`UdpControlPeer`) handling both `FLXP` UDP hole-punch probes and ordered reliable
//! `FLXC` control frames on a single `tokio::net::UdpSocket`.

use std::collections::BTreeMap;
use std::io;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use tokio::net::UdpSocket;
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

use crate::replay::ReplayWindow;

use super::wire::{PathProbeError, UDP_PROBE_MAGIC, UdpProbeKind, UdpProbePacket};

/// 4-byte wire magic for reliable UDP control frames multiplexed alongside `FLXP` probes.
pub const CONTROL_WIRE_MAGIC: [u8; 4] = *b"FLXC";
/// Fixed header size: `magic(4) + kind(1) + session_id(16) + seq(8) + path_epoch(4) + len(2) = 35`.
pub const CONTROL_WIRE_HEADER_LEN: usize = 35;
/// Maximum payload bytes per UDP control frame (fits cleanly inside standard MTU).
pub const MAX_CONTROL_PAYLOAD_BYTES: usize = 1_200;

/// Maximum buffered out-of-order control frames ahead of `next_expected_seq`.
pub const MAX_REORDER_BUFFER: usize = 256;
const MAX_PEER_REPLAY_ENTRIES: usize = 256;

/// Wire frame kind for reliable UDP control channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ControlWireKind {
    Data = 0x01,
    Ack = 0x02,
}

impl ControlWireKind {
    fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0x01 => Some(Self::Data),
            0x02 => Some(Self::Ack),
            _ => None,
        }
    }
}

/// Wire representation of a reliable control frame or ACK.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControlWireFrame {
    pub kind: ControlWireKind,
    pub session_id: [u8; 16],
    pub seq: u64,
    pub path_epoch: u32,
    pub payload: Vec<u8>,
}

impl ControlWireFrame {
    pub fn data(session_id: [u8; 16], seq: u64, path_epoch: u32, payload: Vec<u8>) -> Self {
        Self {
            kind: ControlWireKind::Data,
            session_id,
            seq,
            path_epoch,
            payload,
        }
    }

    pub const fn ack(session_id: [u8; 16], seq: u64, path_epoch: u32) -> Self {
        Self {
            kind: ControlWireKind::Ack,
            session_id,
            seq,
            path_epoch,
            payload: Vec::new(),
        }
    }

    pub fn encode(&self) -> Result<Vec<u8>, PathProbeError> {
        if self.seq == 0 {
            return Err(PathProbeError::MalformedPacket("zero control sequence"));
        }
        if self.payload.len() > MAX_CONTROL_PAYLOAD_BYTES {
            return Err(PathProbeError::MalformedPacket("control payload too large"));
        }
        let len_u16 = u16::try_from(self.payload.len())
            .map_err(|_| PathProbeError::MalformedPacket("control payload exceeds u16"))?;
        let mut out = Vec::with_capacity(CONTROL_WIRE_HEADER_LEN + self.payload.len());
        out.extend_from_slice(&CONTROL_WIRE_MAGIC);
        out.push(self.kind as u8);
        out.extend_from_slice(&self.session_id);
        out.extend_from_slice(&self.seq.to_be_bytes());
        out.extend_from_slice(&self.path_epoch.to_be_bytes());
        out.extend_from_slice(&len_u16.to_be_bytes());
        out.extend_from_slice(&self.payload);
        Ok(out)
    }

    pub fn decode(buf: &[u8]) -> Result<Self, PathProbeError> {
        if buf.len() < CONTROL_WIRE_HEADER_LEN {
            return Err(PathProbeError::MalformedPacket("truncated control header"));
        }
        if buf[0..4] != CONTROL_WIRE_MAGIC {
            return Err(PathProbeError::MalformedPacket("invalid control magic"));
        }
        let kind = ControlWireKind::from_u8(buf[4]).ok_or(PathProbeError::MalformedPacket(
            "unknown control frame kind",
        ))?;
        let mut session_id = [0u8; 16];
        session_id.copy_from_slice(&buf[5..21]);
        let seq = u64::from_be_bytes([
            buf[21], buf[22], buf[23], buf[24], buf[25], buf[26], buf[27], buf[28],
        ]);
        if seq == 0 {
            return Err(PathProbeError::MalformedPacket("zero control sequence"));
        }
        let path_epoch = u32::from_be_bytes([buf[29], buf[30], buf[31], buf[32]]);
        let payload_len = u16::from_be_bytes([buf[33], buf[34]]) as usize;
        if payload_len > MAX_CONTROL_PAYLOAD_BYTES
            || buf.len() != CONTROL_WIRE_HEADER_LEN + payload_len
        {
            return Err(PathProbeError::MalformedPacket(
                "invalid control payload length",
            ));
        }
        Ok(Self {
            kind,
            session_id,
            seq,
            path_epoch,
            payload: buf[CONTROL_WIRE_HEADER_LEN..].to_vec(),
        })
    }
}

/// Ordered control payload delivered to [`UdpControlPeer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeliveredControlFrame {
    pub seq: u64,
    pub path_epoch: u32,
    pub payload: Vec<u8>,
}

#[derive(Debug)]
struct OrderedControlState {
    next_expected_seq: u64,
    reorder_buf: BTreeMap<u64, DeliveredControlFrame>,
    delivered: Vec<DeliveredControlFrame>,
    duplicates_ignored: u64,
}

impl OrderedControlState {
    fn new() -> Self {
        Self {
            next_expected_seq: 1,
            reorder_buf: BTreeMap::new(),
            delivered: Vec::new(),
            duplicates_ignored: 0,
        }
    }

    fn ingest(&mut self, frame: ControlWireFrame) -> bool {
        if frame.seq < self.next_expected_seq || self.reorder_buf.contains_key(&frame.seq) {
            self.duplicates_ignored = self.duplicates_ignored.saturating_add(1);
            return true;
        }
        let delivered = DeliveredControlFrame {
            seq: frame.seq,
            path_epoch: frame.path_epoch,
            payload: frame.payload,
        };
        if frame.seq == self.next_expected_seq {
            self.delivered.push(delivered);
            self.next_expected_seq = self.next_expected_seq.saturating_add(1);
            while let Some(next) = self.reorder_buf.remove(&self.next_expected_seq) {
                self.delivered.push(next);
                self.next_expected_seq = self.next_expected_seq.saturating_add(1);
            }
            return true;
        }
        if frame.seq
            > self
                .next_expected_seq
                .saturating_add(MAX_REORDER_BUFFER as u64)
            || self.reorder_buf.len() >= MAX_REORDER_BUFFER
        {
            return false;
        }
        self.reorder_buf.insert(frame.seq, delivered);
        true
    }
}

/// Real async UDP peer bound on `127.0.0.1:0` multiplexing `FLXP` hole-punch probes and
/// ordered reliable `FLXC` control frames (zero loss, zero duplicates, zero reordering).
#[derive(Debug)]
pub struct UdpControlPeer {
    pub listen_addr: SocketAddr,
    state: Arc<Mutex<OrderedControlState>>,
    pongs_sent: Arc<AtomicU64>,
    acks_sent: Arc<AtomicU64>,
    task: JoinHandle<()>,
}

impl UdpControlPeer {
    pub async fn start_loopback(session_id: [u8; 16]) -> io::Result<Self> {
        let sock = UdpSocket::bind("127.0.0.1:0").await?;
        let listen_addr = sock.local_addr()?;
        let state = Arc::new(Mutex::new(OrderedControlState::new()));
        let pongs_sent = Arc::new(AtomicU64::new(0));
        let acks_sent = Arc::new(AtomicU64::new(0));

        let st = Arc::clone(&state);
        let pongs = Arc::clone(&pongs_sent);
        let acks = Arc::clone(&acks_sent);

        let task = flx_core::spawn_boxed(async move {
            let mut buf = [0u8; 2048];
            let mut probe_peers: BTreeMap<SocketAddr, (ReplayWindow, u64)> = BTreeMap::new();
            let mut tick: u64 = 0;

            while let Ok((n, src)) = sock.recv_from(&mut buf).await {
                if n >= 4 && buf[0..4] == UDP_PROBE_MAGIC {
                    if let Ok(pkt) = UdpProbePacket::decode(&buf[..n])
                        && pkt.kind == UdpProbeKind::Ping
                    {
                        tick = tick.saturating_add(1);
                        if !probe_peers.contains_key(&src)
                            && probe_peers.len() >= MAX_PEER_REPLAY_ENTRIES
                            && let Some(oldest) = probe_peers
                                .iter()
                                .min_by_key(|(_, (_, t))| *t)
                                .map(|(&addr, _)| addr)
                        {
                            probe_peers.remove(&oldest);
                        }
                        let entry = probe_peers
                            .entry(src)
                            .or_insert_with(|| (ReplayWindow::new(), tick));
                        entry.1 = tick;
                        if entry.0.check_and_accept(pkt.seq).is_ok()
                            && sock.send_to(&pkt.pong_for().encode(), src).await.is_ok()
                        {
                            pongs.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    continue;
                }

                if n >= CONTROL_WIRE_HEADER_LEN
                    && buf[0..4] == CONTROL_WIRE_MAGIC
                    && let Ok(frame) = ControlWireFrame::decode(&buf[..n])
                    && frame.kind == ControlWireKind::Data
                    && frame.session_id == session_id
                {
                    let ack_seq = frame.seq;
                    let ack_epoch = frame.path_epoch;
                    let accepted = st.lock().await.ingest(frame);
                    if accepted
                        && let Ok(wire) =
                            ControlWireFrame::ack(session_id, ack_seq, ack_epoch).encode()
                        && sock.send_to(&wire, src).await.is_ok()
                    {
                        acks.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        });

        Ok(Self {
            listen_addr,
            state,
            pongs_sent,
            acks_sent,
            task,
        })
    }

    pub async fn delivered_frames(&self) -> Vec<DeliveredControlFrame> {
        self.state.lock().await.delivered.clone()
    }

    pub async fn duplicates_ignored(&self) -> u64 {
        self.state.lock().await.duplicates_ignored
    }

    pub fn pongs_sent(&self) -> u64 {
        self.pongs_sent.load(Ordering::Relaxed)
    }

    pub fn acks_sent(&self) -> u64 {
        self.acks_sent.load(Ordering::Relaxed)
    }
}

impl Drop for UdpControlPeer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Real loopback UDP path proxy with atomic blackhole + exact N-probe drop injection.
#[derive(Debug)]
pub struct FaultableDirectUdpProxy {
    pub entry_addr: SocketAddr,
    blackhole: Arc<AtomicBool>,
    drop_next_probes: Arc<AtomicU32>,
    task: JoinHandle<()>,
}

impl FaultableDirectUdpProxy {
    pub async fn start_loopback(
        peer_addr: SocketAddr,
        initially_blackholed: bool,
    ) -> io::Result<Self> {
        let front = UdpSocket::bind("127.0.0.1:0").await?;
        let back = UdpSocket::bind("127.0.0.1:0").await?;
        let entry_addr = front.local_addr()?;
        let blackhole = Arc::new(AtomicBool::new(initially_blackholed));
        let drop_next_probes = Arc::new(AtomicU32::new(0));
        let bh = Arc::clone(&blackhole);
        let dnp = Arc::clone(&drop_next_probes);

        let task = flx_core::spawn_boxed(async move {
            let mut client: Option<SocketAddr> = None;
            let mut fbuf = [0u8; 4096];
            let mut bbuf = [0u8; 4096];
            loop {
                tokio::select! {
                    res = front.recv_from(&mut fbuf) => {
                        let Ok((n, src)) = res else { break };
                        client = Some(src);
                        if bh.load(Ordering::Acquire) {
                            continue;
                        }
                        if n >= 4 && fbuf[0..4] == UDP_PROBE_MAGIC {
                            let rem = dnp.load(Ordering::Acquire);
                            if rem > 0
                                && dnp.compare_exchange(rem, rem - 1, Ordering::AcqRel, Ordering::Acquire).is_ok()
                            {
                                continue;
                            }
                        }
                        let _ = back.send_to(&fbuf[..n], peer_addr).await;
                    }
                    res = back.recv_from(&mut bbuf) => {
                        let Ok((n, _)) = res else { break };
                        if !bh.load(Ordering::Acquire)
                            && let Some(dst) = client
                        {
                            let _ = front.send_to(&bbuf[..n], dst).await;
                        }
                    }
                }
            }
        });

        Ok(Self {
            entry_addr,
            blackhole,
            drop_next_probes,
            task,
        })
    }

    pub fn set_blackhole(&self, drop_all: bool) {
        self.blackhole.store(drop_all, Ordering::Release);
    }

    pub fn drop_next_probes(&self, count: u32) {
        self.drop_next_probes.store(count, Ordering::Release);
    }
}

impl Drop for FaultableDirectUdpProxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}
