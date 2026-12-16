//! Wire framing, path metadata types, error codes, and deduplicating ordered receiver
//! for `MultipathSession` zero-drop failover.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Default primary timeout threshold triggering instant failover to hot-standby (`150ms`).
pub const DEFAULT_FAILOVER_TIMEOUT_MS: u64 = 150;

/// Default consecutive unacked loss count triggering immediate failover.
pub const DEFAULT_MAX_CONSECUTIVE_LOSSES: u32 = 3;

/// Wire magic for `MultipathFrame`.
pub const MULTIPATH_MAGIC: [u8; 4] = *b"FLXM";

/// Transport medium classification for a multipath leg.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathKind {
    Wifi,
    Cellular5g,
    DirectUdp,
    RelayTcp,
    Ethernet,
}

/// Active lifecycle role of a path inside `MultipathSession`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathRole {
    Primary,
    HotStandby,
    Failed,
}

/// Why a path switch occurred.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailoverReason {
    TimeoutExceeded,
    ConsecutivePacketLoss,
    ExplicitFault,
}

/// Multipath errors.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum MultipathError {
    #[error("no active or standby path available for transmission")]
    NoHealthyPath,
    #[error("unknown path id: {0}")]
    UnknownPath(u16),
    #[error("session_id mismatch on incoming frame")]
    SessionMismatch,
    #[error("malformed multipath wire frame: {0}")]
    MalformedFrame(String),
}

/// Failover configuration parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MultipathConfig {
    pub failover_timeout: Duration,
    pub max_consecutive_losses: u32,
    pub max_inflight_window: usize,
}

impl Default for MultipathConfig {
    fn default() -> Self {
        Self {
            failover_timeout: Duration::from_millis(DEFAULT_FAILOVER_TIMEOUT_MS),
            max_consecutive_losses: DEFAULT_MAX_CONSECUTIVE_LOSSES,
            max_inflight_window: 512,
        }
    }
}

/// Wire frame kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum MultipathFrameKind {
    Data = 1,
    Ack = 2,
    ProbePing = 3,
    ProbePong = 4,
}

impl MultipathFrameKind {
    fn from_u8(v: u8) -> Option<Self> {
        match v {
            1 => Some(Self::Data),
            2 => Some(Self::Ack),
            3 => Some(Self::ProbePing),
            4 => Some(Self::ProbePong),
            _ => None,
        }
    }
}

/// Self-describing wire frame preserving `session_id`, `path_epoch`, `path_id`, and monotonic `seq`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MultipathFrame {
    pub kind: MultipathFrameKind,
    pub session_id: [u8; 16],
    pub path_epoch: u32,
    pub path_id: u16,
    pub seq: u64,
    pub payload: Vec<u8>,
}

impl MultipathFrame {
    pub const HEADER_LEN: usize = 4 + 1 + 16 + 4 + 2 + 8 + 4;

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(Self::HEADER_LEN + self.payload.len());
        out.extend_from_slice(&MULTIPATH_MAGIC);
        out.push(self.kind as u8);
        out.extend_from_slice(&self.session_id);
        out.extend_from_slice(&self.path_epoch.to_be_bytes());
        out.extend_from_slice(&self.path_id.to_be_bytes());
        out.extend_from_slice(&self.seq.to_be_bytes());
        out.extend_from_slice(&(self.payload.len() as u32).to_be_bytes());
        out.extend_from_slice(&self.payload);
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, MultipathError> {
        if bytes.len() < Self::HEADER_LEN {
            return Err(MultipathError::MalformedFrame("truncated header".into()));
        }
        if bytes[..4] != MULTIPATH_MAGIC {
            return Err(MultipathError::MalformedFrame("invalid magic".into()));
        }
        let kind = MultipathFrameKind::from_u8(bytes[4])
            .ok_or_else(|| MultipathError::MalformedFrame("unknown kind".into()))?;
        let mut session_id = [0u8; 16];
        session_id.copy_from_slice(&bytes[5..21]);
        let path_epoch = u32::from_be_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
        let path_id = u16::from_be_bytes([bytes[25], bytes[26]]);
        let seq = u64::from_be_bytes([
            bytes[27], bytes[28], bytes[29], bytes[30], bytes[31], bytes[32], bytes[33], bytes[34],
        ]);
        let payload_len = u32::from_be_bytes([bytes[35], bytes[36], bytes[37], bytes[38]]) as usize;
        if bytes.len() != Self::HEADER_LEN + payload_len {
            return Err(MultipathError::MalformedFrame(
                "payload length mismatch".into(),
            ));
        }
        Ok(Self {
            kind,
            session_id,
            path_epoch,
            path_id,
            seq,
            payload: bytes[Self::HEADER_LEN..].to_vec(),
        })
    }
}

/// Recorded zero-drop failover telemetry event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FailoverEvent {
    pub from_path_id: u16,
    pub to_path_id: u16,
    pub reason: FailoverReason,
    pub path_epoch: u32,
    pub switch_latency_us: u64,
    pub next_seq: u64,
    pub retransmitted_frames: usize,
}

/// Delivered contiguous payload tagged with its monotonic sequence number.
pub type DeliveredFrame = (u64, Vec<u8>);

/// Ordered deduplicating multipath receiver guaranteeing zero-gap, zero-duplicate stream continuity.
#[derive(Debug)]
pub struct MultipathReceiver {
    session_id: [u8; 16],
    expected_seq: u64,
    seen: BTreeSet<u64>,
    reorder_buf: BTreeMap<u64, Vec<u8>>,
    duplicates_ignored: u64,
    delivered_count: u64,
}

impl MultipathReceiver {
    pub fn new(session_id: [u8; 16]) -> Self {
        Self {
            session_id,
            expected_seq: 0,
            seen: BTreeSet::new(),
            reorder_buf: BTreeMap::new(),
            duplicates_ignored: 0,
            delivered_count: 0,
        }
    }

    /// Ingest a received data frame, returning an ACK frame plus all newly contiguous payloads.
    pub fn ingest(
        &mut self,
        frame: MultipathFrame,
    ) -> Result<(MultipathFrame, Vec<DeliveredFrame>), MultipathError> {
        if frame.session_id != self.session_id {
            return Err(MultipathError::SessionMismatch);
        }
        let ack = MultipathFrame {
            kind: MultipathFrameKind::Ack,
            session_id: self.session_id,
            path_epoch: frame.path_epoch,
            path_id: frame.path_id,
            seq: frame.seq,
            payload: Vec::new(),
        };
        if frame.seq < self.expected_seq || !self.seen.insert(frame.seq) {
            self.duplicates_ignored += 1;
            return Ok((ack, Vec::new()));
        }
        self.reorder_buf.insert(frame.seq, frame.payload);
        let mut delivered = Vec::new();
        while let Some(payload) = self.reorder_buf.remove(&self.expected_seq) {
            delivered.push((self.expected_seq, payload));
            self.expected_seq = self.expected_seq.saturating_add(1);
            self.delivered_count += 1;
        }
        Ok((ack, delivered))
    }

    pub fn expected_seq(&self) -> u64 {
        self.expected_seq
    }

    pub fn delivered_count(&self) -> u64 {
        self.delivered_count
    }

    pub fn duplicates_ignored(&self) -> u64 {
        self.duplicates_ignored
    }
}
