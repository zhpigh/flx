//! Compact base64url-no-pad chunk verification bitmap for `sovereign.transfer.v1`.
//!
//! Bit `i` (`byte[i / 8] & (1 << (i % 8))`) == `1` indicates chunk `i` is persisted on disk
//! and has passed per-chunk `BLAKE3` verification. Trailing unused bits in the final byte
//! MUST be zero; any non-zero trailing bit is rejected fail-closed.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Serialize, Serializer};

use crate::transfer::error::TransferError;

/// Maximum supported chunk count (1,048,576 chunks => up to 4 TiB at 4 MiB chunk size,
/// bitmap size <= 128 KiB).
pub const MAX_TRANSFER_CHUNKS: u32 = 1_048_576;

/// Compact verified chunk bitmap (`Serialize`-only per RSI #06).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkBitmap {
    chunk_count: u32,
    bytes: Vec<u8>,
}

impl ChunkBitmap {
    /// Allocate an all-zero bitmap for `chunk_count` chunks.
    pub fn empty(chunk_count: u32) -> Result<Self, TransferError> {
        if chunk_count > MAX_TRANSFER_CHUNKS {
            return Err(TransferError::InvalidChunkCount(format!(
                "chunk_count {chunk_count} exceeds cap {MAX_TRANSFER_CHUNKS}"
            )));
        }
        let byte_len = Self::expected_byte_len(chunk_count);
        Ok(Self {
            chunk_count,
            bytes: vec![0u8; byte_len],
        })
    }

    /// Allocate an all-one bitmap (every chunk verified; used for 0-byte instant skip).
    pub fn full(chunk_count: u32) -> Result<Self, TransferError> {
        let mut bm = Self::empty(chunk_count)?;
        for idx in 0..chunk_count {
            bm.set(idx)?;
        }
        Ok(bm)
    }

    /// Decode a base64url-no-pad bitmap string with strict length and zero-padding checks.
    pub fn from_base64url(encoded: &str, chunk_count: u32) -> Result<Self, TransferError> {
        if chunk_count > MAX_TRANSFER_CHUNKS {
            return Err(TransferError::InvalidChunkCount(format!(
                "chunk_count {chunk_count} exceeds cap {MAX_TRANSFER_CHUNKS}"
            )));
        }
        let expected_len = Self::expected_byte_len(chunk_count);
        if encoded.contains('=') || encoded.contains('+') || encoded.contains('/') {
            return Err(TransferError::InvalidBitmap(
                "chunk_bitmap must use base64url without padding".to_string(),
            ));
        }
        let decoded = URL_SAFE_NO_PAD
            .decode(encoded.as_bytes())
            .map_err(|_| TransferError::InvalidBitmap("invalid base64url encoding".to_string()))?;
        if decoded.len() != expected_len {
            return Err(TransferError::InvalidBitmap(format!(
                "bitmap byte length {} does not match expected {} for {} chunks",
                decoded.len(),
                expected_len,
                chunk_count
            )));
        }
        let rem = (chunk_count % 8) as u8;
        if rem != 0 {
            let valid_mask = (1u8 << rem) - 1;
            let last = *decoded.last().unwrap_or(&0);
            if (last & !valid_mask) != 0 {
                return Err(TransferError::InvalidBitmap(
                    "non-zero trailing padding bits in chunk_bitmap".to_string(),
                ));
            }
        }
        Ok(Self {
            chunk_count,
            bytes: decoded,
        })
    }

    /// Encode this bitmap to canonical base64url-no-pad wire format.
    pub fn to_base64url(&self) -> String {
        URL_SAFE_NO_PAD.encode(&self.bytes)
    }

    pub const fn expected_byte_len(chunk_count: u32) -> usize {
        (chunk_count as usize).div_ceil(8)
    }

    pub const fn chunk_count(&self) -> u32 {
        self.chunk_count
    }

    /// Mark chunk `index` as verified.
    pub fn set(&mut self, index: u32) -> Result<(), TransferError> {
        if index >= self.chunk_count {
            return Err(TransferError::InvalidBitmap(format!(
                "chunk index {index} out of bounds for chunk_count {}",
                self.chunk_count
            )));
        }
        let byte_idx = (index / 8) as usize;
        let bit_idx = (index % 8) as u8;
        self.bytes[byte_idx] |= 1u8 << bit_idx;
        Ok(())
    }

    /// Clear chunk `index`.
    pub fn clear(&mut self, index: u32) {
        if index < self.chunk_count {
            let byte_idx = (index / 8) as usize;
            let bit_idx = (index % 8) as u8;
            self.bytes[byte_idx] &= !(1u8 << bit_idx);
        }
    }

    /// Check whether chunk `index` is verified.
    pub fn is_set(&self, index: u32) -> bool {
        if index >= self.chunk_count {
            return false;
        }
        let byte_idx = (index / 8) as usize;
        let bit_idx = (index % 8) as u8;
        (self.bytes[byte_idx] & (1u8 << bit_idx)) != 0
    }

    /// Number of verified chunks currently set.
    pub fn completed_count(&self) -> u32 {
        self.bytes.iter().map(|b| b.count_ones()).sum()
    }

    /// Returns `true` when every chunk `0..chunk_count` is verified.
    pub fn is_complete(&self) -> bool {
        self.completed_count() == self.chunk_count
    }

    /// Ordered list of missing chunk indices (`bit == 0`).
    pub fn missing_chunks(&self) -> Vec<u32> {
        let missing = (self.chunk_count - self.completed_count()) as usize;
        let mut out = Vec::with_capacity(missing);
        for idx in 0..self.chunk_count {
            if !self.is_set(idx) {
                out.push(idx);
            }
        }
        out
    }

    /// Union another verified bitmap of the same `chunk_count` (cross-carrier handoff resume).
    pub fn merge_verified(&mut self, other: &Self) -> Result<(), TransferError> {
        if self.chunk_count != other.chunk_count {
            return Err(TransferError::InvalidBitmap(
                "cannot merge bitmaps with different chunk_count".to_string(),
            ));
        }
        for (dst, src) in self.bytes.iter_mut().zip(other.bytes.iter()) {
            *dst |= *src;
        }
        Ok(())
    }
}

impl Serialize for ChunkBitmap {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_base64url())
    }
}
