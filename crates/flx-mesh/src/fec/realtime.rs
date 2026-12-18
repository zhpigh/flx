//! Pure-Rust zero-`unsafe` systematic GF(256) Cauchy FEC codec for `RealtimeAv`
//! `datagram_hybrid` streams (video frames & weak-network real-time media).
//!
//! - Auto-selects `(data_shards k, parity_shards m)` from `fec_redundancy_bps` (`0..=5000`).
//! - Hard OOM caps: `1 <= k <= 16`, `0 <= m <= 8`, `1 <= shard_len <= 65_536`.
//! - Systematic zero-copy data path: original `k` data shards are emitted untouched;
//!   `m == 0` is a zero-allocation, zero-overhead passthrough.
//! - Recovers any `<= m` lost shards (including bursts of consecutive data-shard losses)
//!   via GF(256) Gauss-Jordan elimination without TCP retransmission.

use serde::Serialize;
use thiserror::Error;

use super::gf256::{cauchy_coeff, invert_gf256_matrix, mul_add_slice};

/// Minimum allowed systematic data shards (`k`).
pub const REALTIME_FEC_MIN_DATA_SHARDS: usize = 1;
/// Hard OOM upper cap for systematic data shards (`k`).
pub const REALTIME_FEC_MAX_DATA_SHARDS: usize = 16;
/// Hard OOM upper cap for Cauchy parity shards (`m`).
pub const REALTIME_FEC_MAX_PARITY_SHARDS: usize = 8;
/// Hard OOM upper cap for a single shard payload (`64 KiB`).
pub const REALTIME_FEC_MAX_SHARD_BYTES: usize = 65_536;
/// Maximum allowed `fec_redundancy_bps` (`5_000` == 50.00%).
pub const REALTIME_FEC_MAX_REDUNDANCY_BPS: u16 = 5_000;
/// Default data shard group width when auto-selecting `(k, m)` from `fec_redundancy_bps`.
pub const REALTIME_FEC_DEFAULT_DATA_SHARDS: usize = 10;

/// Fail-closed validation & decode errors for `RealtimeFecCodec`.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum RealtimeFecError {
    #[error("fec_redundancy_bps {bps} exceeds maximum {max}")]
    RedundancyOutOfRange { bps: u16, max: u16 },
    #[error("invalid realtime FEC parameters k={data_shards} (1..=16), m={parity_shards} (0..=8)")]
    InvalidParameters {
        data_shards: usize,
        parity_shards: usize,
    },
    #[error("data shard count {actual} does not match configured k={expected}")]
    DataShardCountMismatch { expected: usize, actual: usize },
    #[error("shard payload must be non-empty (index {index})")]
    EmptyShard { index: usize },
    #[error("shard payload length {len} exceeds maximum {max} bytes")]
    ShardTooLarge { len: usize, max: usize },
    #[error("shard {index} length {actual} does not match group shard length {expected}")]
    ShardLengthMismatch {
        index: usize,
        expected: usize,
        actual: usize,
    },
    #[error("shard index {index} out of bounds for k+m={total}")]
    InvalidShardIndex { index: usize, total: usize },
    #[error("duplicate shard index {index} rejected")]
    DuplicateShardIndex { index: usize },
    #[error("insufficient shards for recovery: received {received}, required {required}")]
    InsufficientShards { received: usize, required: usize },
    #[error("GF(256) decoding submatrix is singular")]
    SingularMatrix,
    #[error("malformed realtime FEC wire datagram: {0}")]
    MalformedDatagram(&'static str),
}

/// Validated `(k, m)` FEC profile for `RealtimeAv` datagram groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RealtimeFecProfile {
    pub data_shards: usize,
    pub parity_shards: usize,
    pub redundancy_bps: u16,
}

impl RealtimeFecProfile {
    /// Validate `(data_shards, parity_shards)` bounds (`1..=16`, `0..=8`).
    pub fn validate(self) -> Result<(), RealtimeFecError> {
        if !(REALTIME_FEC_MIN_DATA_SHARDS..=REALTIME_FEC_MAX_DATA_SHARDS)
            .contains(&self.data_shards)
            || self.parity_shards > REALTIME_FEC_MAX_PARITY_SHARDS
        {
            return Err(RealtimeFecError::InvalidParameters {
                data_shards: self.data_shards,
                parity_shards: self.parity_shards,
            });
        }
        Ok(())
    }

    /// Construct an explicit `(k, m)` profile, enforcing `1 <= k <= 16` and `0 <= m <= 8`.
    pub fn new(data_shards: usize, parity_shards: usize) -> Result<Self, RealtimeFecError> {
        let mut profile = Self {
            data_shards,
            parity_shards,
            redundancy_bps: 0,
        };
        profile.validate()?;
        profile.redundancy_bps = ((parity_shards * 10_000) / data_shards)
            .min(REALTIME_FEC_MAX_REDUNDANCY_BPS as usize) as u16;
        Ok(profile)
    }

    /// Select `(k, m)` for caller-chosen `data_shards` (`1..=16`) and `fec_redundancy_bps`
    /// (`0..=5000`). Uses ceiling integer rounding (`m = ceil(k * bps / 10_000)`), guaranteeing
    /// `m == 0` when `bps == 0` and `1 <= m <= 8` whenever `bps > 0`.
    pub fn from_redundancy_bps(
        data_shards: usize,
        fec_redundancy_bps: u16,
    ) -> Result<Self, RealtimeFecError> {
        if fec_redundancy_bps > REALTIME_FEC_MAX_REDUNDANCY_BPS {
            return Err(RealtimeFecError::RedundancyOutOfRange {
                bps: fec_redundancy_bps,
                max: REALTIME_FEC_MAX_REDUNDANCY_BPS,
            });
        }
        if !(REALTIME_FEC_MIN_DATA_SHARDS..=REALTIME_FEC_MAX_DATA_SHARDS).contains(&data_shards) {
            return Err(RealtimeFecError::InvalidParameters {
                data_shards,
                parity_shards: 0,
            });
        }
        let parity_shards = if fec_redundancy_bps == 0 {
            0
        } else {
            let scaled = data_shards
                .saturating_mul(fec_redundancy_bps as usize)
                .saturating_add(9_999)
                / 10_000;
            scaled.clamp(1, REALTIME_FEC_MAX_PARITY_SHARDS)
        };
        Ok(Self {
            data_shards,
            parity_shards,
            redundancy_bps: fec_redundancy_bps,
        })
    }

    /// Auto-select `(k, m)` using the standard `RealtimeAv` group width (`k = 10`) from
    /// `fec_redundancy_bps` (`0..=5000`).
    pub fn auto_from_redundancy_bps(fec_redundancy_bps: u16) -> Result<Self, RealtimeFecError> {
        Self::from_redundancy_bps(REALTIME_FEC_DEFAULT_DATA_SHARDS, fec_redundancy_bps)
    }

    pub const fn total_shards(self) -> usize {
        self.data_shards.saturating_add(self.parity_shards)
    }

    pub const fn is_passthrough(self) -> bool {
        self.parity_shards == 0
    }
}

/// Systematic GF(256) Cauchy FEC encoder/decoder for `RealtimeAv` `datagram_hybrid` streams.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RealtimeFecCodec {
    profile: RealtimeFecProfile,
}

impl RealtimeFecCodec {
    pub const fn new(profile: RealtimeFecProfile) -> Self {
        Self { profile }
    }

    pub fn with_shards(data_shards: usize, parity_shards: usize) -> Result<Self, RealtimeFecError> {
        Ok(Self::new(RealtimeFecProfile::new(
            data_shards,
            parity_shards,
        )?))
    }

    pub fn from_redundancy_bps(
        data_shards: usize,
        fec_redundancy_bps: u16,
    ) -> Result<Self, RealtimeFecError> {
        Ok(Self::new(RealtimeFecProfile::from_redundancy_bps(
            data_shards,
            fec_redundancy_bps,
        )?))
    }

    pub fn auto_from_redundancy_bps(fec_redundancy_bps: u16) -> Result<Self, RealtimeFecError> {
        Ok(Self::new(RealtimeFecProfile::auto_from_redundancy_bps(
            fec_redundancy_bps,
        )?))
    }

    pub const fn profile(&self) -> RealtimeFecProfile {
        self.profile
    }

    /// Generate `m` Cauchy GF(256) parity shards from `k` equal-length systematic data shards.
    ///
    /// - Original `data_shards` are read by slice reference (zero-copy, emitted untouched).
    /// - When `m == 0`, returns `Ok(Vec::new())` with zero heap allocation after input validation.
    pub fn encode_parity(&self, data_shards: &[&[u8]]) -> Result<Vec<Vec<u8>>, RealtimeFecError> {
        self.profile.validate()?;
        let k = self.profile.data_shards;
        let m = self.profile.parity_shards;
        if data_shards.len() != k {
            return Err(RealtimeFecError::DataShardCountMismatch {
                expected: k,
                actual: data_shards.len(),
            });
        }
        let shard_len = validate_equal_shard_lengths(data_shards)?;
        if m == 0 {
            return Ok(Vec::new());
        }

        let k_u8 = k as u8;
        let mut parity_shards = Vec::with_capacity(m);
        for p in 0..m {
            let row = (k + p) as u8;
            let mut parity = vec![0u8; shard_len];
            for (c, &src) in data_shards.iter().enumerate() {
                let coeff = cauchy_coeff(k_u8, row, c as u8);
                mul_add_slice(&mut parity, src, coeff);
            }
            parity_shards.push(parity);
        }
        Ok(parity_shards)
    }

    /// Reconstruct all `k` systematic data shards from any `>= k` distinct valid shards
    /// `(shard_index, shard_bytes)`.
    pub fn decode_shards(
        &self,
        received: &[(usize, &[u8])],
    ) -> Result<Vec<Vec<u8>>, RealtimeFecError> {
        self.profile.validate()?;
        let k = self.profile.data_shards;
        let total = self.profile.total_shards();
        let mut seen = [false; REALTIME_FEC_MAX_DATA_SHARDS + REALTIME_FEC_MAX_PARITY_SHARDS];
        let mut expected_len: Option<usize> = None;
        let mut data_slots: [Option<&[u8]>; REALTIME_FEC_MAX_DATA_SHARDS] =
            [None; REALTIME_FEC_MAX_DATA_SHARDS];
        let mut parity_slots: Vec<(usize, &[u8])> = Vec::with_capacity(self.profile.parity_shards);

        for &(idx, bytes) in received {
            if idx >= total {
                return Err(RealtimeFecError::InvalidShardIndex { index: idx, total });
            }
            if seen[idx] {
                return Err(RealtimeFecError::DuplicateShardIndex { index: idx });
            }
            seen[idx] = true;
            validate_shard_len(idx, bytes.len())?;
            match expected_len {
                None => expected_len = Some(bytes.len()),
                Some(len) if bytes.len() != len => {
                    return Err(RealtimeFecError::ShardLengthMismatch {
                        index: idx,
                        expected: len,
                        actual: bytes.len(),
                    });
                }
                Some(_) => {}
            }
            if idx < k {
                data_slots[idx] = Some(bytes);
            } else {
                parity_slots.push((idx, bytes));
            }
        }

        if received.len() < k {
            return Err(RealtimeFecError::InsufficientShards {
                received: received.len(),
                required: k,
            });
        }
        let shard_len = expected_len.ok_or(RealtimeFecError::InsufficientShards {
            received: 0,
            required: k,
        })?;

        let missing_count = data_slots.iter().take(k).filter(|s| s.is_none()).count();
        if missing_count == 0 {
            return Ok(data_slots
                .iter()
                .take(k)
                .map(|s| s.expect("all k data shards present").to_vec())
                .collect());
        }

        let mut selected: Vec<(usize, &[u8])> = Vec::with_capacity(k);
        for (idx, slot) in data_slots.iter().take(k).enumerate() {
            if let Some(bytes) = slot {
                selected.push((idx, *bytes));
            }
        }
        for &(idx, bytes) in parity_slots.iter().take(k - selected.len()) {
            selected.push((idx, bytes));
        }

        let k_u8 = k as u8;
        let mut matrix = vec![vec![0u8; k]; k];
        for (r, &(shard_idx, _)) in selected.iter().enumerate() {
            for (c, cell) in matrix[r].iter_mut().enumerate() {
                *cell = cauchy_coeff(k_u8, shard_idx as u8, c as u8);
            }
        }
        let inv = invert_gf256_matrix(matrix).map_err(|_| RealtimeFecError::SingularMatrix)?;

        let mut recovered = Vec::with_capacity(k);
        for (row, slot) in data_slots.iter().take(k).enumerate() {
            if let Some(existing) = slot {
                recovered.push(existing.to_vec());
            } else {
                let mut buf = vec![0u8; shard_len];
                for (col, &coeff) in inv[row].iter().enumerate() {
                    mul_add_slice(&mut buf, selected[col].1, coeff);
                }
                recovered.push(buf);
            }
        }
        Ok(recovered)
    }
}

pub(super) fn validate_shard_len(index: usize, len: usize) -> Result<(), RealtimeFecError> {
    if len == 0 {
        return Err(RealtimeFecError::EmptyShard { index });
    }
    if len > REALTIME_FEC_MAX_SHARD_BYTES {
        return Err(RealtimeFecError::ShardTooLarge {
            len,
            max: REALTIME_FEC_MAX_SHARD_BYTES,
        });
    }
    Ok(())
}

fn validate_equal_shard_lengths(shards: &[&[u8]]) -> Result<usize, RealtimeFecError> {
    let first_len = shards[0].len();
    validate_shard_len(0, first_len)?;
    for (idx, shard) in shards.iter().enumerate().skip(1) {
        validate_shard_len(idx, shard.len())?;
        if shard.len() != first_len {
            return Err(RealtimeFecError::ShardLengthMismatch {
                index: idx,
                expected: first_len,
                actual: shard.len(),
            });
        }
    }
    Ok(first_len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redundancy_bps_selection_and_hard_caps() {
        let p0 = RealtimeFecProfile::auto_from_redundancy_bps(0).unwrap();
        assert_eq!((p0.data_shards, p0.parity_shards), (10, 0));
        assert!(p0.is_passthrough());

        let p20 = RealtimeFecProfile::auto_from_redundancy_bps(2_000).unwrap();
        assert_eq!((p20.data_shards, p20.parity_shards), (10, 2));

        let p50 = RealtimeFecProfile::from_redundancy_bps(16, 5_000).unwrap();
        assert_eq!((p50.data_shards, p50.parity_shards), (16, 8));

        assert!(matches!(
            RealtimeFecProfile::auto_from_redundancy_bps(5_001),
            Err(RealtimeFecError::RedundancyOutOfRange { .. })
        ));
        assert!(matches!(
            RealtimeFecProfile::new(0, 1),
            Err(RealtimeFecError::InvalidParameters { .. })
        ));
        assert!(matches!(
            RealtimeFecProfile::new(17, 1),
            Err(RealtimeFecError::InvalidParameters { .. })
        ));
        assert!(matches!(
            RealtimeFecProfile::new(8, 9),
            Err(RealtimeFecError::InvalidParameters { .. })
        ));
    }

    #[test]
    fn passthrough_zero_parity_and_boundary_errors() {
        let codec = RealtimeFecCodec::from_redundancy_bps(4, 0).unwrap();
        let shards = [b"aaaa".as_slice(), b"bbbb", b"cccc", b"dddd"];
        assert!(codec.encode_parity(&shards).unwrap().is_empty());

        let oversized = vec![0xABu8; REALTIME_FEC_MAX_SHARD_BYTES + 1];
        let bad_inputs = [
            oversized.as_slice(),
            oversized.as_slice(),
            oversized.as_slice(),
            oversized.as_slice(),
        ];
        assert!(matches!(
            codec.encode_parity(&bad_inputs),
            Err(RealtimeFecError::ShardTooLarge { .. })
        ));
    }
}
