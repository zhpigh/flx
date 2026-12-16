//! Wire framing, path metadata types, error codes, and deduplicating ordered receiver
//! for `MultipathSession` zero-drop failover.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Default primary timeout threshold triggering instant failover to hot-standby (`150ms`).
pub const DEFAULT_FAILOVER_TIMEOUT_MS: u64 = 150;

/// Default consecutive unacked loss count triggering immediate failover.
pub const DEFAULT_MAX_CONSECUTIVE_LOSSES: u32 = 3;

/// Wire magic for `MultipathFrame`.
pub const MULTIPATH_MAGIC: [u8; 4] = *b"FLXM";
/// Maximum permitted payload bytes in a single `MultipathFrame` (64 KiB OOM guard).
pub const MAX_MULTIPATH_PAYLOAD_BYTES: usize = 65_536;
/// Length of the BLAKE3 keyed authentication tag appended to authenticated frames.
pub const MULTIPATH_TAG_LEN: usize = 32;
/// Maximum out-of-order sequence window accepted by `MultipathReceiver`.
pub const MAX_REORDER_WINDOW: usize = 256;
/// Maximum buffered out-of-order payload bytes in `MultipathReceiver` (4 MiB OOM guard).
pub const MAX_REORDER_BYTES: usize = 4 * 1024 * 1024;
const MULTIPATH_MAC_DOMAIN: &[u8] = b"flx.multipath.v1:mac:";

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
    #[error("multipath frame authentication failed")]
    AuthenticationFailed,
    #[error("multipath reorder window or byte cap exceeded")]
    WindowExceeded,
    #[error("stale multipath path_epoch rejected")]
    StalePathEpoch,
    #[error("multipath sequence space exhausted; session rekey required")]
    RekeyRequired,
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

    /// Encode with a 32-byte BLAKE3 keyed MAC covering the entire header + payload.
    pub fn encode_authenticated(&self, auth_key: &[u8; 32]) -> Result<Vec<u8>, MultipathError> {
        if self.payload.len() > MAX_MULTIPATH_PAYLOAD_BYTES {
            return Err(MultipathError::MalformedFrame("payload exceeds cap".into()));
        }
        let mut out = Vec::with_capacity(Self::HEADER_LEN + self.payload.len() + MULTIPATH_TAG_LEN);
        out.extend_from_slice(&MULTIPATH_MAGIC);
        out.push(self.kind as u8);
        out.extend_from_slice(&self.session_id);
        out.extend_from_slice(&self.path_epoch.to_be_bytes());
        out.extend_from_slice(&self.path_id.to_be_bytes());
        out.extend_from_slice(&self.seq.to_be_bytes());
        out.extend_from_slice(&(self.payload.len() as u32).to_be_bytes());
        out.extend_from_slice(&self.payload);
        let tag = compute_multipath_mac(auth_key, &out);
        out.extend_from_slice(&tag);
        Ok(out)
    }

    /// Verify payload cap, overflow-safe framing, and BLAKE3 keyed MAC BEFORE allocating payload.
    pub fn decode_authenticated(bytes: &[u8], auth_key: &[u8; 32]) -> Result<Self, MultipathError> {
        let min_len = Self::HEADER_LEN + MULTIPATH_TAG_LEN;
        if bytes.len() < min_len {
            return Err(MultipathError::MalformedFrame(
                "truncated auth frame".into(),
            ));
        }
        let body_len = bytes.len() - MULTIPATH_TAG_LEN;
        let body = &bytes[..body_len];
        let tag = &bytes[body_len..];
        let payload_len = parse_and_validate_header_len(body)?;
        let expected_body = Self::HEADER_LEN
            .checked_add(payload_len)
            .ok_or_else(|| MultipathError::MalformedFrame("length overflow".into()))?;
        if body.len() != expected_body {
            return Err(MultipathError::MalformedFrame(
                "payload length mismatch".into(),
            ));
        }
        let expected_tag = compute_multipath_mac(auth_key, body);
        let actual_tag: [u8; MULTIPATH_TAG_LEN] = tag
            .try_into()
            .map_err(|_| MultipathError::AuthenticationFailed)?;
        if blake3::Hash::from(expected_tag) != blake3::Hash::from(actual_tag) {
            return Err(MultipathError::AuthenticationFailed);
        }
        Self::decode(body)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, MultipathError> {
        let payload_len = parse_and_validate_header_len(bytes)?;
        let expected_total = Self::HEADER_LEN
            .checked_add(payload_len)
            .ok_or_else(|| MultipathError::MalformedFrame("length overflow".into()))?;
        if bytes.len() != expected_total {
            return Err(MultipathError::MalformedFrame(
                "payload length mismatch".into(),
            ));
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

fn parse_and_validate_header_len(bytes: &[u8]) -> Result<usize, MultipathError> {
    if bytes.len() < MultipathFrame::HEADER_LEN {
        return Err(MultipathError::MalformedFrame("truncated header".into()));
    }
    if bytes[..4] != MULTIPATH_MAGIC {
        return Err(MultipathError::MalformedFrame("invalid magic".into()));
    }
    let raw_len = u32::from_be_bytes([bytes[35], bytes[36], bytes[37], bytes[38]]);
    let payload_len = usize::try_from(raw_len)
        .map_err(|_| MultipathError::MalformedFrame("payload length overflow".into()))?;
    if payload_len > MAX_MULTIPATH_PAYLOAD_BYTES {
        return Err(MultipathError::MalformedFrame(
            "payload length exceeds MAX_MULTIPATH_PAYLOAD_BYTES".into(),
        ));
    }
    Ok(payload_len)
}

fn compute_multipath_mac(auth_key: &[u8; 32], frame_bytes: &[u8]) -> [u8; MULTIPATH_TAG_LEN] {
    let mut h = blake3::Hasher::new_keyed(auth_key);
    h.update(MULTIPATH_MAC_DOMAIN);
    h.update(frame_bytes);
    *h.finalize().as_bytes()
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

/// Ordered deduplicating multipath receiver guaranteeing zero-gap, zero-duplicate stream continuity
/// with bounded sliding-window memory and monotonic `path_epoch` enforcement.
#[derive(Debug)]
pub struct MultipathReceiver {
    session_id: [u8; 16],
    expected_seq: u64,
    max_path_epoch: u32,
    reorder_buf: BTreeMap<u64, Vec<u8>>,
    reorder_bytes: usize,
    duplicates_ignored: u64,
    delivered_count: u64,
}

impl MultipathReceiver {
    pub fn new(session_id: [u8; 16]) -> Self {
        Self {
            session_id,
            expected_seq: 0,
            max_path_epoch: 0,
            reorder_buf: BTreeMap::new(),
            reorder_bytes: 0,
            duplicates_ignored: 0,
            delivered_count: 0,
        }
    }

    /// Ingest a received data frame, returning an ACK frame plus all newly contiguous payloads.
    pub fn ingest(
        &mut self,
        frame: MultipathFrame,
    ) -> Result<(MultipathFrame, Vec<DeliveredFrame>), MultipathError> {
        if frame.kind != MultipathFrameKind::Data {
            return Err(MultipathError::MalformedFrame(
                "ingest requires Data frame".into(),
            ));
        }
        if frame.session_id != self.session_id {
            return Err(MultipathError::SessionMismatch);
        }
        if frame.path_epoch == 0 {
            return Err(MultipathError::StalePathEpoch);
        }
        if frame.payload.len() > MAX_MULTIPATH_PAYLOAD_BYTES {
            return Err(MultipathError::MalformedFrame(
                "payload exceeds MAX_MULTIPATH_PAYLOAD_BYTES".into(),
            ));
        }
        let ack = MultipathFrame {
            kind: MultipathFrameKind::Ack,
            session_id: self.session_id,
            path_epoch: frame.path_epoch,
            path_id: frame.path_id,
            seq: frame.seq,
            payload: Vec::new(),
        };
        if frame.seq < self.expected_seq || self.reorder_buf.contains_key(&frame.seq) {
            self.duplicates_ignored += 1;
            return Ok((ack, Vec::new()));
        }
        if frame.path_epoch < self.max_path_epoch {
            return Err(MultipathError::StalePathEpoch);
        }
        let max_allowed_seq = self.expected_seq.saturating_add(MAX_REORDER_WINDOW as u64);
        if frame.seq >= max_allowed_seq
            || self.reorder_buf.len() >= MAX_REORDER_WINDOW
            || self.reorder_bytes.saturating_add(frame.payload.len()) > MAX_REORDER_BYTES
        {
            return Err(MultipathError::WindowExceeded);
        }
        self.max_path_epoch = self.max_path_epoch.max(frame.path_epoch);
        self.reorder_bytes = self.reorder_bytes.saturating_add(frame.payload.len());
        self.reorder_buf.insert(frame.seq, frame.payload);
        let mut delivered = Vec::new();
        while let Some(payload) = self.reorder_buf.remove(&self.expected_seq) {
            self.reorder_bytes = self.reorder_bytes.saturating_sub(payload.len());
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

    pub fn reorder_len(&self) -> usize {
        self.reorder_buf.len()
    }
}
