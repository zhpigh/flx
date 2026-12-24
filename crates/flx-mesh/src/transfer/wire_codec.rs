//! Wire frame codec & compact binary hash batching (`sovereign.transfer.v1`, P1-4).
//!
//! Uses compact binary `FRAME_HASH_BATCH` frames (`<= 128 KiB` each, `4096` x 32-byte BLAKE3 digests)
//! so 10 GiB+ manifests (`5120+` chunks) fit cleanly within bounded `256 KiB` control frames.

use flx_core::VecMap;
use std::net::IpAddr;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::transfer::error::TransferError;

pub(crate) const WIRE_MAGIC: &[u8; 4] = b"FXT1";
pub(crate) const FRAME_OFFER: u8 = 0x01;
pub(crate) const FRAME_RESUME_PLAN: u8 = 0x02;
pub(crate) const FRAME_CHUNK_SLICE: u8 = 0x03;
pub(crate) const FRAME_CHUNK_ACK: u8 = 0x04;
pub(crate) const FRAME_FINALIZE: u8 = 0x05;
pub(crate) const FRAME_COMPLETE: u8 = 0x06;
pub(crate) const FRAME_ERROR: u8 = 0x07;
pub(crate) const FRAME_HASH_BATCH: u8 = 0x08;
pub(crate) const FRAME_CANCEL: u8 = 0x09;

pub const CHUNK_SLICE_BYTES: usize = 256 * 1024;
pub const MAX_CONNS_PER_IP: usize = 8;
pub const MAX_GLOBAL_CONNS: usize = 32;
pub const HASH_BATCH_MAX_COUNT: usize = 4096;
pub const MAX_WIRE_OFFER_CHUNKS: u32 = 65_536;
pub(crate) const MAX_CONTROL_FRAME_BYTES: usize = 256 * 1024;
pub(crate) const IO_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Default)]
pub(crate) struct ConnLimiter {
    global: usize,
    per_ip: VecMap<IpAddr, usize>,
}

impl ConnLimiter {
    pub(crate) fn acquire(&mut self, ip: IpAddr) -> bool {
        if self.global >= MAX_GLOBAL_CONNS {
            return false;
        }
        let cur = self.per_ip.get(&ip).copied().unwrap_or(0);
        if cur >= MAX_CONNS_PER_IP {
            return false;
        }
        self.global += 1;
        self.per_ip.insert(ip, cur + 1);
        true
    }

    pub(crate) fn release(&mut self, ip: IpAddr) {
        self.global = self.global.saturating_sub(1);
        if let Some(c) = self.per_ip.get_mut(&ip) {
            *c = c.saturating_sub(1);
            if *c == 0 {
                self.per_ip.remove(&ip);
            }
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct WireOfferPayload {
    pub manifest: serde_json::Value,
    #[serde(default)]
    pub owner_actor: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct WireResumeResponse {
    pub transfer_id: String,
    pub chunk_bitmap: String,
    pub missing_chunks: Vec<u32>,
    pub skip_zero_bytes: bool,
    pub bytes_remaining: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct WireCompletePayload {
    pub transfer_id: String,
    pub blake3_root: String,
    pub final_rel_path: String,
    pub skipped_zero_bytes: bool,
}

/// Encode up to `HASH_BATCH_MAX_COUNT` 32-byte BLAKE3 chunk hashes into a bounded binary frame:
/// `[start_idx: u32 BE][count: u32 BE][count * 32B hashes]`.
pub fn encode_hash_batch(start_idx: u32, hashes: &[[u8; 32]]) -> Result<Vec<u8>, TransferError> {
    if hashes.is_empty() || hashes.len() > HASH_BATCH_MAX_COUNT {
        return Err(TransferError::BudgetExceeded(
            "hash batch count out of bounds".to_string(),
        ));
    }
    let mut out = Vec::with_capacity(8 + hashes.len() * 32);
    out.extend_from_slice(&start_idx.to_be_bytes());
    out.extend_from_slice(&(hashes.len() as u32).to_be_bytes());
    for h in hashes {
        out.extend_from_slice(h);
    }
    Ok(out)
}

/// Decode and bounds-check a binary `FRAME_HASH_BATCH` payload.
pub fn decode_hash_batch(payload: &[u8]) -> Result<(u32, Vec<[u8; 32]>), TransferError> {
    if payload.len() < 8 {
        return Err(TransferError::Protocol("hash batch too short".to_string()));
    }
    let start_idx = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
    let count = u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]) as usize;
    if count == 0 || count > HASH_BATCH_MAX_COUNT {
        return Err(TransferError::BudgetExceeded(
            "hash batch count exceeds limit".to_string(),
        ));
    }
    let expected = count
        .checked_mul(32)
        .and_then(|n| n.checked_add(8))
        .ok_or_else(|| TransferError::Protocol("hash batch length overflow".to_string()))?;
    if payload.len() != expected {
        return Err(TransferError::Protocol(
            "hash batch byte length mismatch".to_string(),
        ));
    }
    let mut out = Vec::with_capacity(count);
    for chunk in payload[8..].chunks_exact(32) {
        let mut arr = [0u8; 32];
        arr.copy_from_slice(chunk);
        out.push(arr);
    }
    Ok((start_idx, out))
}

pub(crate) fn encode_slice_frame(
    tid: &str,
    chunk_idx: u32,
    slice_off: u32,
    is_last: bool,
    data: &[u8],
) -> Vec<u8> {
    let tb = tid.as_bytes();
    let mut out = Vec::with_capacity(2 + tb.len() + 9 + data.len());
    out.extend_from_slice(&(tb.len() as u16).to_be_bytes());
    out.extend_from_slice(tb);
    out.extend_from_slice(&chunk_idx.to_be_bytes());
    out.extend_from_slice(&slice_off.to_be_bytes());
    out.push(u8::from(is_last));
    out.extend_from_slice(data);
    out
}

pub(crate) async fn write_json_frame<T: Serialize>(
    stream: &mut TcpStream,
    ftype: u8,
    val: &T,
) -> Result<(), TransferError> {
    let bytes =
        flx_core::to_compact_json_vec(val).map_err(|e| TransferError::Protocol(e.to_string()))?;
    write_frame(stream, ftype, &bytes).await
}

pub(crate) async fn write_frame(
    stream: &mut TcpStream,
    ftype: u8,
    payload: &[u8],
) -> Result<(), TransferError> {
    let mut hdr = [0u8; 9];
    hdr[..4].copy_from_slice(WIRE_MAGIC);
    hdr[4] = ftype;
    hdr[5..9].copy_from_slice(&(payload.len() as u32).to_be_bytes());
    tokio::time::timeout(IO_TIMEOUT, async {
        stream.write_all(&hdr).await?;
        stream.write_all(payload).await?;
        stream.flush().await
    })
    .await
    .map_err(|_| TransferError::Protocol("frame write timeout".to_string()))??;
    Ok(())
}

pub(crate) async fn read_frame(
    stream: &mut TcpStream,
    max_len: usize,
) -> Result<(u8, Vec<u8>), TransferError> {
    let mut hdr = [0u8; 9];
    tokio::time::timeout(IO_TIMEOUT, stream.read_exact(&mut hdr))
        .await
        .map_err(|_| TransferError::Protocol("frame header timeout".to_string()))??;
    if &hdr[..4] != WIRE_MAGIC {
        return Err(TransferError::Protocol(
            "invalid transfer wire magic".to_string(),
        ));
    }
    let len = u32::from_be_bytes([hdr[5], hdr[6], hdr[7], hdr[8]]) as usize;
    if len > max_len {
        return Err(TransferError::BudgetExceeded(format!(
            "frame payload {len} exceeds cap {max_len}"
        )));
    }
    let mut body = vec![0u8; len];
    tokio::time::timeout(IO_TIMEOUT, stream.read_exact(&mut body))
        .await
        .map_err(|_| TransferError::Protocol("frame body timeout".to_string()))??;
    Ok((hdr[4], body))
}
