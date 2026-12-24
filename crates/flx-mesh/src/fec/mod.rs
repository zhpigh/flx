//! Pure-Rust zero-dependency, zero-`unsafe` GF(256) systematic Cauchy FEC module.
//!
//! Provides:
//! - [`FecBlockEncoder`] / [`FecBlockDecoder`] for L5 block-level erasure coding
//! - [`RealtimeFecCodec`] / [`RealtimeFecProfile`] / [`RealtimeFecDatagram`] for `RealtimeAv`
//!   `datagram_hybrid` zero-copy systematic streaming with automatic `(k, m)` selection from
//!   `fec_redundancy_bps` (`0..=5000`).

mod block;
mod gf256;
mod realtime;
mod realtime_wire;

pub use block::{
    DEFAULT_FEC_DATA_SHARDS, DEFAULT_FEC_MAX_BLOCK_BYTES, DEFAULT_FEC_MAX_INFLIGHT_BLOCKS,
    DEFAULT_FEC_PARITY_SHARDS, FEC_MAX_TOTAL_SHARDS, FecBlockDecoder, FecBlockEncoder,
    FecDecoderStats, FecError, FecShard,
};
pub use gf256::{gf_inv, gf_mul};
pub use realtime::{
    REALTIME_FEC_DEFAULT_DATA_SHARDS, REALTIME_FEC_MAX_DATA_SHARDS, REALTIME_FEC_MAX_PARITY_SHARDS,
    REALTIME_FEC_MAX_REDUNDANCY_BPS, REALTIME_FEC_MAX_SHARD_BYTES, REALTIME_FEC_MIN_DATA_SHARDS,
    RealtimeFecCodec, RealtimeFecError, RealtimeFecProfile,
};
pub use realtime_wire::{REALTIME_FEC_WIRE_MAGIC, RealtimeFecDatagram};
