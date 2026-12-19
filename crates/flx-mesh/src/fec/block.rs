//! L5 FLX-100 Pure-Rust Zero-Dep GF(256) Cauchy Forward Error Correction (FEC) Engine.
//!
//! Splits logical blocks into `k` data shards + `m` Cauchy parity shards over GF(2^8) for
//! dispatch across heterogeneous paths. Any subset of `k` out of `k + m` shards reconstructs
//! 100% of the original bytes with zero retransmission; losing > `m` shards returns a clean
//! recoverable error (`FecError::InsufficientShards`) and never emits corrupted bytes.

use std::collections::VecDeque;

use flx_core::VecMap;
use serde::Serialize;
use thiserror::Error;

use super::gf256::{cauchy_coeff, compute_checksum_prefix, mul_add_slice, reconstruct_fec_block};

pub const DEFAULT_FEC_DATA_SHARDS: u8 = 4;
pub const DEFAULT_FEC_PARITY_SHARDS: u8 = 2;
pub const DEFAULT_FEC_MAX_INFLIGHT_BLOCKS: usize = 64;
pub const DEFAULT_FEC_MAX_BLOCK_BYTES: usize = 1024 * 1024;
pub const FEC_MAX_TOTAL_SHARDS: usize = 255;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum FecError {
    #[error("invalid FEC shard parameters k={data_shards}, m={parity_shards}")]
    InvalidParameters { data_shards: u8, parity_shards: u8 },
    #[error("block size {size} exceeds maximum {max} bytes")]
    BlockTooLarge { size: usize, max: usize },
    #[error("invalid shard index {index} for total shards {total}")]
    InvalidShardIndex { index: u8, total: usize },
    #[error("shard metadata mismatch within block {block_id}: {reason}")]
    ShardMismatch { block_id: u64, reason: &'static str },
    #[error("insufficient shards for block {block_id}: received {received}, required {required}")]
    InsufficientShards {
        block_id: u64,
        received: usize,
        required: usize,
    },
    #[error("FEC matrix inversion failed (singular submatrix)")]
    SingularMatrix,
    #[error("decoded block {block_id} failed BLAKE3 integrity verification")]
    IntegrityCheckFailed { block_id: u64 },
}

/// One encoded FEC data or Cauchy parity shard ready for multipath dispatch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FecShard {
    pub block_id: u64,
    pub shard_index: u8,
    pub data_shards: u8,
    pub parity_shards: u8,
    pub original_len: u32,
    pub checksum_prefix: [u8; 8],
    pub payload: Vec<u8>,
}

impl FecShard {
    pub const fn is_parity(&self) -> bool {
        self.shard_index >= self.data_shards
    }
}

/// Read-only operational metrics for `FecBlockDecoder` (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FecDecoderStats {
    pub inflight_blocks: usize,
    pub max_inflight_blocks: usize,
    pub decoded_blocks: u64,
    pub evicted_incomplete_blocks: u64,
}

/// Pure-Rust GF(256) systematic Cauchy FEC block encoder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FecBlockEncoder {
    data_shards: u8,
    parity_shards: u8,
    max_block_bytes: usize,
}

impl Default for FecBlockEncoder {
    fn default() -> Self {
        Self::new(DEFAULT_FEC_DATA_SHARDS, DEFAULT_FEC_PARITY_SHARDS)
            .expect("default k=4, m=2 valid")
    }
}

impl FecBlockEncoder {
    pub fn new(data_shards: u8, parity_shards: u8) -> Result<Self, FecError> {
        Self::with_max_block_bytes(data_shards, parity_shards, DEFAULT_FEC_MAX_BLOCK_BYTES)
    }

    pub fn with_max_block_bytes(
        data_shards: u8,
        parity_shards: u8,
        max_block_bytes: usize,
    ) -> Result<Self, FecError> {
        let total = (data_shards as usize) + (parity_shards as usize);
        if data_shards == 0 || parity_shards == 0 || total > FEC_MAX_TOTAL_SHARDS {
            return Err(FecError::InvalidParameters {
                data_shards,
                parity_shards,
            });
        }
        Ok(Self {
            data_shards,
            parity_shards,
            max_block_bytes: max_block_bytes.max(1),
        })
    }

    pub const fn data_shards(&self) -> u8 {
        self.data_shards
    }

    pub const fn parity_shards(&self) -> u8 {
        self.parity_shards
    }

    pub const fn total_shards(&self) -> usize {
        (self.data_shards as usize) + (self.parity_shards as usize)
    }

    /// Encode `data` into `k` systematic data shards + `m` GF(256) Cauchy parity shards.
    pub fn encode(&self, block_id: u64, data: &[u8]) -> Result<Vec<FecShard>, FecError> {
        if data.len() > self.max_block_bytes {
            return Err(FecError::BlockTooLarge {
                size: data.len(),
                max: self.max_block_bytes,
            });
        }
        let k = self.data_shards as usize;
        let m = self.parity_shards as usize;
        let shard_len = data.len().div_ceil(k).max(1);
        let checksum_prefix = compute_checksum_prefix(data);
        let original_len = u32::try_from(data.len()).map_err(|_| FecError::BlockTooLarge {
            size: data.len(),
            max: self.max_block_bytes,
        })?;

        let mut data_bufs = vec![vec![0u8; shard_len]; k];
        for (idx, chunk) in data.chunks(shard_len).enumerate() {
            data_bufs[idx][..chunk.len()].copy_from_slice(chunk);
        }

        let mut shards = Vec::with_capacity(k + m);
        for (idx, buf) in data_bufs.iter().enumerate() {
            shards.push(FecShard {
                block_id,
                shard_index: idx as u8,
                data_shards: self.data_shards,
                parity_shards: self.parity_shards,
                original_len,
                checksum_prefix,
                payload: buf.clone(),
            });
        }

        for p in 0..m {
            let row = (k + p) as u8;
            let mut parity = vec![0u8; shard_len];
            for (c, src) in data_bufs.iter().enumerate() {
                let coeff = cauchy_coeff(self.data_shards, row, c as u8);
                mul_add_slice(&mut parity, src, coeff);
            }
            shards.push(FecShard {
                block_id,
                shard_index: row,
                data_shards: self.data_shards,
                parity_shards: self.parity_shards,
                original_len,
                checksum_prefix,
                payload: parity,
            });
        }
        Ok(shards)
    }

    /// Distribute `k + m` shards across `path_count` heterogeneous paths in round-robin stripes.
    pub fn stripe_across_paths(shards: Vec<FecShard>, path_count: usize) -> Vec<Vec<FecShard>> {
        let count = path_count.max(1);
        let mut buckets: Vec<Vec<FecShard>> = (0..count).map(|_| Vec::new()).collect();
        for (idx, shard) in shards.into_iter().enumerate() {
            buckets[idx % count].push(shard);
        }
        buckets
    }
}

#[derive(Debug)]
struct PendingFecBlock {
    data_shards: u8,
    parity_shards: u8,
    original_len: u32,
    shard_len: usize,
    checksum_prefix: [u8; 8],
    shards: VecMap<u8, Vec<u8>>,
    last_tick: u64,
}

/// Bounded-memory GF(256) Cauchy FEC block decoder with LRU incomplete-block eviction.
#[derive(Debug)]
pub struct FecBlockDecoder {
    max_inflight_blocks: usize,
    max_block_bytes: usize,
    tick: u64,
    blocks: VecMap<u64, PendingFecBlock>,
    completed_ids: VecDeque<u64>,
    decoded_blocks: u64,
    evicted_incomplete_blocks: u64,
}

impl Default for FecBlockDecoder {
    fn default() -> Self {
        Self::new(DEFAULT_FEC_MAX_INFLIGHT_BLOCKS, DEFAULT_FEC_MAX_BLOCK_BYTES)
    }
}

impl FecBlockDecoder {
    pub fn new(max_inflight_blocks: usize, max_block_bytes: usize) -> Self {
        Self {
            max_inflight_blocks: max_inflight_blocks.max(1),
            max_block_bytes: max_block_bytes.max(1),
            tick: 0,
            blocks: VecMap::new(),
            completed_ids: VecDeque::new(),
            decoded_blocks: 0,
            evicted_incomplete_blocks: 0,
        }
    }

    pub fn stats(&self) -> FecDecoderStats {
        FecDecoderStats {
            inflight_blocks: self.blocks.len(),
            max_inflight_blocks: self.max_inflight_blocks,
            decoded_blocks: self.decoded_blocks,
            evicted_incomplete_blocks: self.evicted_incomplete_blocks,
        }
    }

    /// Ingest a single `FecShard`. Returns `Ok(Some(original_bytes))` as soon as `k` unique
    /// shards for `shard.block_id` have arrived, or `Ok(None)` while waiting for more shards.
    pub fn push_shard(&mut self, shard: FecShard) -> Result<Option<Vec<u8>>, FecError> {
        let total = (shard.data_shards as usize) + (shard.parity_shards as usize);
        if shard.data_shards == 0 || shard.parity_shards == 0 || total > FEC_MAX_TOTAL_SHARDS {
            return Err(FecError::InvalidParameters {
                data_shards: shard.data_shards,
                parity_shards: shard.parity_shards,
            });
        }
        if (shard.shard_index as usize) >= total {
            return Err(FecError::InvalidShardIndex {
                index: shard.shard_index,
                total,
            });
        }
        let shard_len = shard.payload.len();
        if shard_len == 0 {
            return Err(FecError::ShardMismatch {
                block_id: shard.block_id,
                reason: "empty shard payload",
            });
        }
        let orig_len = shard.original_len as usize;
        if orig_len > self.max_block_bytes {
            return Err(FecError::BlockTooLarge {
                size: orig_len,
                max: self.max_block_bytes,
            });
        }
        let expected_shard_len = orig_len.div_ceil(shard.data_shards as usize).max(1);
        if shard_len != expected_shard_len {
            return Err(FecError::ShardMismatch {
                block_id: shard.block_id,
                reason: "shard payload length does not match original_len/k",
            });
        }

        if self.completed_ids.contains(&shard.block_id) {
            return Ok(None);
        }
        self.tick = self.tick.saturating_add(1);
        let now_tick = self.tick;

        if !self.blocks.contains_key(&shard.block_id)
            && self.blocks.len() >= self.max_inflight_blocks
            && let Some(&oldest_id) = self
                .blocks
                .iter()
                .min_by_key(|(_, b)| b.last_tick)
                .map(|(id, _)| id)
        {
            self.blocks.remove(&oldest_id);
            self.evicted_incomplete_blocks += 1;
        }

        let entry = self
            .blocks
            .entry(shard.block_id)
            .or_insert_with(|| PendingFecBlock {
                data_shards: shard.data_shards,
                parity_shards: shard.parity_shards,
                original_len: shard.original_len,
                shard_len,
                checksum_prefix: shard.checksum_prefix,
                shards: VecMap::new(),
                last_tick: now_tick,
            });

        if entry.data_shards != shard.data_shards
            || entry.parity_shards != shard.parity_shards
            || entry.original_len != shard.original_len
            || entry.shard_len != shard_len
            || entry.checksum_prefix != shard.checksum_prefix
        {
            return Err(FecError::ShardMismatch {
                block_id: shard.block_id,
                reason: "inconsistent block metadata across shards",
            });
        }

        entry.last_tick = now_tick;
        entry
            .shards
            .entry(shard.shard_index)
            .or_insert(shard.payload);
        if entry.shards.len() < entry.data_shards as usize {
            return Ok(None);
        }

        let completed = self
            .blocks
            .remove(&shard.block_id)
            .expect("pending block present");
        let recovered = reconstruct_fec_block(
            shard.block_id,
            completed.data_shards,
            completed.shard_len,
            completed.original_len as usize,
            completed.checksum_prefix,
            &completed.shards,
        )?;
        self.decoded_blocks += 1;
        let max_done = self.max_inflight_blocks.saturating_mul(4).max(64);
        if self.completed_ids.len() >= max_done {
            self.completed_ids.pop_front();
        }
        self.completed_ids.push_back(shard.block_id);
        Ok(Some(recovered))
    }

    /// Attempt to finalize an in-flight block; fails cleanly with `InsufficientShards` if < `k`.
    pub fn try_finalize(&mut self, block_id: u64, required_k: usize) -> Result<Vec<u8>, FecError> {
        let Some(block) = self.blocks.remove(&block_id) else {
            return Err(FecError::InsufficientShards {
                block_id,
                received: 0,
                required: required_k,
            });
        };
        let received = block.shards.len();
        let required = block.data_shards as usize;
        if received < required {
            return Err(FecError::InsufficientShards {
                block_id,
                received,
                required,
            });
        }
        let recovered = reconstruct_fec_block(
            block_id,
            block.data_shards,
            block.shard_len,
            block.original_len as usize,
            block.checksum_prefix,
            &block.shards,
        )?;
        self.decoded_blocks += 1;
        Ok(recovered)
    }

    /// One-shot decode over received shards for a single block.
    pub fn decode_block(shards: &[FecShard], required_k: usize) -> Result<Vec<u8>, FecError> {
        let Some(first) = shards.first() else {
            return Err(FecError::InsufficientShards {
                block_id: 0,
                received: 0,
                required: required_k,
            });
        };
        let block_id = first.block_id;
        let mut decoder = Self::default();
        for s in shards {
            if let Some(recovered) = decoder.push_shard(s.clone())? {
                return Ok(recovered);
            }
        }
        decoder.try_finalize(block_id, first.data_shards as usize)
    }
}
