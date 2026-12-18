//! Wave 73 FEC DTOs, bounded reassembly state (`MAX_FEC_BLOCKS = 16`), domain-separated
//! `CircleManager` MAC framing, and length-prefixed equal-shard packing for `sovereign.stream.v1`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use flx_core::GuardrailError;
use flx_mesh::{
    REALTIME_FEC_MAX_DATA_SHARDS, REALTIME_FEC_MAX_PARITY_SHARDS, REALTIME_FEC_MAX_SHARD_BYTES,
};
use serde::Serialize;

use crate::sync_pipe::encode_standard_base64;

use super::types::StreamDirection;

/// Bounded maximum concurrent incomplete FEC blocks buffered per stream (anti-OOM).
pub const MAX_FEC_BLOCKS: usize = 16;
/// Maximum total shards (`k + m`) per FEC block (`16 + 8 = 24`).
pub const MAX_FEC_SHARDS_PER_BLOCK: usize =
    REALTIME_FEC_MAX_DATA_SHARDS + REALTIME_FEC_MAX_PARITY_SHARDS;
/// Maximum raw frame bytes per FEC data shard (`65_536 - 4` for big-endian u32 length header).
pub const MAX_FEC_FRAME_BYTES: usize = REALTIME_FEC_MAX_SHARD_BYTES - 4;
/// Default FEC block freshness budget (5 seconds; clamped to `MAX_FRAME_MAX_AGE_MS`).
pub const DEFAULT_FEC_MAX_AGE_MS: u64 = 5_000;

const STREAM_FEC_MAC_DOMAIN: &[u8] = b"sovereign.stream.v1:fec\0";

/// Composite FEC reassembly key isolating `(sender_peer_id, block_id)` across directions.
pub(super) type FecBlockKey = (String, u64);

#[derive(Clone)]
pub(super) struct PendingFecBlock {
    pub(super) sender_peer_id: String,
    pub(super) data_shards: usize,
    pub(super) parity_shards: usize,
    pub(super) shard_len: usize,
    pub(super) created_at_ms: u64,
    pub(super) expires_at_ms: u64,
    pub(super) shards: BTreeMap<usize, Vec<u8>>,
}

impl fmt::Debug for PendingFecBlock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingFecBlock")
            .field("sender_peer_id", &self.sender_peer_id)
            .field("k", &self.data_shards)
            .field("m", &self.parity_shards)
            .field("shard_len", &self.shard_len)
            .field("received", &self.shards.len())
            .field("expires_at_ms", &self.expires_at_ms)
            .finish()
    }
}

/// Per-stream bounded FEC reassembly buffer and telemetry counters.
#[derive(Debug, Clone)]
pub(super) struct StreamFecState {
    next_block_id: u64,
    pub(super) inflight: BTreeMap<FecBlockKey, PendingFecBlock>,
    pub(super) blocks_encoded: u64,
    pub(super) blocks_recovered: u64,
    pub(super) shards_recovered: u64,
    pub(super) blocks_evicted: u64,
}

impl Default for StreamFecState {
    fn default() -> Self {
        Self {
            next_block_id: 1,
            inflight: BTreeMap::new(),
            blocks_encoded: 0,
            blocks_recovered: 0,
            shards_recovered: 0,
            blocks_evicted: 0,
        }
    }
}

impl StreamFecState {
    pub(super) fn alloc_block_id(&mut self, requested: Option<u64>) -> u64 {
        if let Some(id) = requested {
            if id >= self.next_block_id {
                self.next_block_id = id.saturating_add(1);
            }
            return id;
        }
        let id = self.next_block_id;
        self.next_block_id = self.next_block_id.saturating_add(1).max(1);
        id
    }

    pub(super) fn inflight_len(&self) -> usize {
        self.inflight.len()
    }

    pub(super) fn clear_inflight(&mut self) -> usize {
        let n = self.inflight.len();
        self.inflight.clear();
        n
    }

    pub(super) fn purge_expired(&mut self, now_ms: u64) -> usize {
        let before = self.inflight.len();
        self.inflight.retain(|_, b| b.expires_at_ms > now_ms);
        before.saturating_sub(self.inflight.len())
    }

    pub(super) fn evict_oldest_if_full(&mut self) {
        while self.inflight.len() >= MAX_FEC_BLOCKS {
            let Some(oldest_key) = self
                .inflight
                .iter()
                .min_by_key(|((sender, id), b)| (b.created_at_ms, *id, sender.as_str()))
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            self.inflight.remove(&oldest_key);
            self.blocks_evicted = self.blocks_evicted.saturating_add(1);
        }
    }
}

/// Validated input for `stream.fec_encode` (redacted `Debug`).
#[derive(Clone)]
pub struct StreamFecEncodeInput {
    pub stream_id: String,
    pub frames: Vec<Vec<u8>>,
    pub block_id: Option<u64>,
    pub parity_shards: Option<usize>,
    pub redundancy_bps: Option<u16>,
    pub sender_peer_id: Option<String>,
    pub max_age_ms: Option<u64>,
    pub expires_at_ms: Option<u64>,
}

impl fmt::Debug for StreamFecEncodeInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamFecEncodeInput")
            .field("stream_id", &self.stream_id)
            .field("frame_count", &self.frames.len())
            .field("block_id", &self.block_id)
            .field("parity_shards", &self.parity_shards)
            .field("redundancy_bps", &self.redundancy_bps)
            .finish()
    }
}

/// One authenticated FEC shard produced by `stream.fec_encode` (redacted `Debug`).
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct FecEncodedShard {
    pub shard_index: usize,
    pub is_parity: bool,
    pub payload_b64: String,
    pub payload_bytes: usize,
    pub circle_mac: String,
}

impl fmt::Debug for FecEncodedShard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FecEncodedShard")
            .field("shard_index", &self.shard_index)
            .field("is_parity", &self.is_parity)
            .field("payload_bytes", &self.payload_bytes)
            .field("payload_b64", &"[REDACTED]")
            .finish()
    }
}

/// Receipt returned by `stream.fec_encode` (Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StreamFecEncodeReceipt {
    pub stream_id: String,
    pub circle_id: String,
    pub peer_id: String,
    pub sender_peer_id: String,
    pub block_id: u64,
    pub data_shards: usize,
    pub parity_shards: usize,
    pub total_shards: usize,
    pub shard_bytes: usize,
    pub redundancy_bps: u16,
    pub expires_at_ms: u64,
    pub fec_blocks_encoded: u64,
    pub shards: Vec<FecEncodedShard>,
}

/// One received shard submitted to `stream.fec_recover` (redacted `Debug`).
#[derive(Clone)]
pub struct FecRecoverShardInput {
    pub shard_index: usize,
    pub payload_b64: String,
    pub payload_bytes: Vec<u8>,
    pub circle_mac: [u8; 32],
}

impl fmt::Debug for FecRecoverShardInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FecRecoverShardInput")
            .field("shard_index", &self.shard_index)
            .field("payload_bytes", &self.payload_bytes.len())
            .finish()
    }
}

/// Validated input for `stream.fec_recover`.
#[derive(Debug, Clone)]
pub struct StreamFecRecoverInput {
    pub stream_id: String,
    pub block_id: u64,
    pub data_shards: usize,
    pub parity_shards: usize,
    pub shards: Vec<FecRecoverShardInput>,
    pub sender_peer_id: Option<String>,
    pub direction: Option<StreamDirection>,
    pub expires_at_ms: Option<u64>,
    pub max_age_ms: Option<u64>,
}

/// Receipt returned by `stream.fec_recover` (Serialize-only, redacted `Debug`).
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct StreamFecRecoverReceipt {
    pub stream_id: String,
    pub circle_id: String,
    pub peer_id: String,
    pub sender_peer_id: String,
    pub block_id: u64,
    pub data_shards: usize,
    pub parity_shards: usize,
    pub recovered: bool,
    pub received_shards: usize,
    pub needed_shards: usize,
    pub missing_data_shards: usize,
    pub frames_b64: Vec<String>,
    pub fec_blocks_recovered: u64,
    pub fec_shards_recovered: u64,
    pub inflight_blocks: usize,
}

impl fmt::Debug for StreamFecRecoverReceipt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamFecRecoverReceipt")
            .field("stream_id", &self.stream_id)
            .field("block_id", &self.block_id)
            .field("recovered", &self.recovered)
            .field("received_shards", &self.received_shards)
            .field("missing_data_shards", &self.missing_data_shards)
            .field("frames_count", &self.frames_b64.len())
            .finish()
    }
}

pub(super) struct FecMacFields<'a> {
    pub(super) circle_id: &'a str,
    pub(super) stream_id: &'a str,
    pub(super) sender_peer_id: &'a str,
    pub(super) payload_b64: &'a str,
    pub(super) block_id: u64,
    pub(super) shard_index: usize,
    pub(super) data_shards: usize,
    pub(super) parity_shards: usize,
    pub(super) expires_at_ms: u64,
}

pub(super) fn compute_fec_mac_input(f: &FecMacFields<'_>) -> Vec<u8> {
    let strs = [f.circle_id, f.stream_id, f.sender_peer_id, f.payload_b64];
    let cap = STREAM_FEC_MAC_DOMAIN.len() + strs.iter().map(|s| 4 + s.len()).sum::<usize>() + 24;
    let mut out = Vec::with_capacity(cap);
    out.extend_from_slice(STREAM_FEC_MAC_DOMAIN);
    for s in strs {
        out.extend_from_slice(&(s.len() as u32).to_be_bytes());
        out.extend_from_slice(s.as_bytes());
    }
    out.extend_from_slice(&f.block_id.to_be_bytes());
    out.extend_from_slice(&(f.shard_index as u16).to_be_bytes());
    out.extend_from_slice(&(f.data_shards as u16).to_be_bytes());
    out.extend_from_slice(&(f.parity_shards as u16).to_be_bytes());
    out.extend_from_slice(&f.expires_at_ms.to_be_bytes());
    out
}

pub(super) fn pack_length_prefixed_shards(
    frames: &[Vec<u8>],
) -> Result<(Vec<Vec<u8>>, usize), GuardrailError> {
    let max_frame = frames.iter().map(Vec::len).max().unwrap_or(0);
    let shard_len = max_frame.saturating_add(4);
    if max_frame == 0 || shard_len > REALTIME_FEC_MAX_SHARD_BYTES {
        return Err(GuardrailError::invalid_argument(
            "frames_b64",
            &format!("each frame must be 1..={MAX_FEC_FRAME_BYTES} decoded bytes"),
        ));
    }
    let mut padded = Vec::with_capacity(frames.len());
    for frame in frames {
        if frame.is_empty() || frame.len() > MAX_FEC_FRAME_BYTES {
            return Err(GuardrailError::invalid_argument(
                "frames_b64",
                &format!("each frame must be 1..={MAX_FEC_FRAME_BYTES} decoded bytes"),
            ));
        }
        let mut buf = vec![0u8; shard_len];
        buf[..4].copy_from_slice(&(frame.len() as u32).to_be_bytes());
        buf[4..4 + frame.len()].copy_from_slice(frame);
        padded.push(buf);
    }
    Ok((padded, shard_len))
}

pub(super) fn unpack_length_prefixed_frames(
    shards: &[Vec<u8>],
) -> Result<Vec<String>, GuardrailError> {
    let mut out = Vec::with_capacity(shards.len());
    for s in shards {
        if s.len() < 5 {
            return Err(GuardrailError::conflict(
                "recovered FEC shard too short to hold length-prefixed frame",
            ));
        }
        let orig_len = u32::from_be_bytes([s[0], s[1], s[2], s[3]]) as usize;
        if orig_len == 0 || 4usize.saturating_add(orig_len) > s.len() {
            return Err(GuardrailError::conflict(
                "recovered FEC shard contains invalid frame length header",
            ));
        }
        out.push(encode_standard_base64(&s[4..4 + orig_len]));
    }
    Ok(out)
}

pub(super) fn validate_recover_shards(
    input: &StreamFecRecoverInput,
    total: usize,
) -> Result<usize, GuardrailError> {
    let mut seen = BTreeSet::new();
    let mut req_len: Option<usize> = None;
    for sh in &input.shards {
        if sh.shard_index >= total || !seen.insert(sh.shard_index) {
            return Err(GuardrailError::invalid_argument(
                "shard_index",
                "shard_index out of bounds or duplicated",
            ));
        }
        let len = sh.payload_bytes.len();
        if len == 0 || len > REALTIME_FEC_MAX_SHARD_BYTES || req_len.is_some_and(|e| e != len) {
            return Err(GuardrailError::invalid_argument(
                "payload_b64",
                "shard payload length must be 1..=65536 and uniform across the block",
            ));
        }
        req_len = Some(len);
    }
    req_len.ok_or_else(|| GuardrailError::invalid_argument("shards", "shards must be non-empty"))
}
