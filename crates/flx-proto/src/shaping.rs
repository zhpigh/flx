//! L4 FLX-100 Traffic-Analysis Defense: Bucketed CSPRNG Packet Padding (`PacketShaper`)
//! and Deterministic / Poisson Timing Pacing (`TimingPacer`).
//!
//! Eliminates packet-length distribution fingerprints by padding arbitrary payloads into
//! fixed power-of-2 / safe MTU buckets (`256 / 512 / 1024 / 1400` bytes by default) using
//! CSPRNG padding bytes, with lossless bounds-checked unpacking (L-007).

use std::time::Duration;

use thiserror::Error;

/// Default safe packet-size buckets (bytes): eliminates length-histogram fingerprinting.
pub const DEFAULT_SHAPING_BUCKETS: [usize; 4] = [256, 512, 1024, 1400];
pub const SHAPING_HEADER_LEN: usize = 4;
pub const MAX_SHAPING_BUCKET_BYTES: usize = 16_384;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ShapingError {
    #[error("shaper requires at least one bucket >= {min} and <= {max} bytes", min = SHAPING_HEADER_LEN, max = MAX_SHAPING_BUCKET_BYTES)]
    InvalidBuckets,
    #[error("payload length {payload_len} exceeds single-bucket capacity {max_payload}")]
    PayloadTooLarge {
        payload_len: usize,
        max_payload: usize,
    },
    #[error("CSPRNG failure while generating random padding")]
    RngFailure,
    #[error("malformed shaped packet: {0}")]
    MalformedPacket(&'static str),
    #[error("shaped packet length {0} does not match any configured bucket")]
    UnexpectedBucketSize(usize),
    #[error("invalid anti-DPI morph config: {0}")]
    InvalidMorphConfig(&'static str),
}

pub use crate::shaping_morph::{
    AntiDpiMorphConfig, AntiDpiMorpher, DEFAULT_MORPH_MAX_OVERHEAD_BPS, MAX_MORPH_FRAGMENTS,
    MAX_MORPH_MESSAGE_BYTES, MAX_MORPH_OVERHEAD_BPS, MAX_TLS_RECORD_PAYLOAD,
    MIN_MORPH_RECORD_PAYLOAD, MORPH_FLAG_MORE_FRAGMENTS, MORPH_HEADER_LEN, MORPH_VERSION,
    MorphLengthStats, TLS_APP_DATA_RECORD_HEADER_LEN, TLS_CONTENT_TYPE_APP_DATA,
    TLS_LEGACY_VERSION,
};

/// Bucketed / fixed-length CSPRNG packet shaper & lossless unpacker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PacketShaper {
    buckets: Vec<usize>,
    strict_bucket_check: bool,
}

impl Default for PacketShaper {
    fn default() -> Self {
        Self::new(&DEFAULT_SHAPING_BUCKETS).expect("default shaping buckets valid")
    }
}

impl PacketShaper {
    /// Construct a shaper with custom ascending bucket sizes (deduplicated & sorted).
    pub fn new(raw_buckets: &[usize]) -> Result<Self, ShapingError> {
        let mut buckets: Vec<usize> = raw_buckets
            .iter()
            .copied()
            .filter(|&b| (SHAPING_HEADER_LEN..=MAX_SHAPING_BUCKET_BYTES).contains(&b))
            .collect();
        if buckets.len() != raw_buckets.len() || buckets.is_empty() {
            return Err(ShapingError::InvalidBuckets);
        }
        flx_core::compact_sort(&mut buckets);
        buckets.dedup();
        Ok(Self {
            buckets,
            strict_bucket_check: true,
        })
    }

    /// Construct a shaper with power-of-2 buckets starting from `min_pow2` up to `max_pow2`.
    pub fn power_of_two(min_pow2: usize, max_pow2: usize) -> Result<Self, ShapingError> {
        if !min_pow2.is_power_of_two()
            || !max_pow2.is_power_of_two()
            || min_pow2 < SHAPING_HEADER_LEN
            || max_pow2 > MAX_SHAPING_BUCKET_BYTES
            || min_pow2 > max_pow2
        {
            return Err(ShapingError::InvalidBuckets);
        }
        let mut buckets = Vec::new();
        let mut cur = min_pow2;
        while cur <= max_pow2 {
            buckets.push(cur);
            match cur.checked_mul(2) {
                Some(next) => cur = next,
                None => break,
            }
        }
        Self::new(&buckets)
    }

    pub fn buckets(&self) -> &[usize] {
        &self.buckets
    }

    pub fn max_payload_per_packet(&self) -> usize {
        self.buckets
            .last()
            .copied()
            .unwrap_or(SHAPING_HEADER_LEN)
            .saturating_sub(SHAPING_HEADER_LEN)
    }

    /// Select the smallest configured bucket that fits `SHAPING_HEADER_LEN + payload_len`.
    pub fn select_bucket(&self, payload_len: usize) -> Result<usize, ShapingError> {
        let max_payload = self.max_payload_per_packet();
        let Some(needed) = payload_len.checked_add(SHAPING_HEADER_LEN) else {
            return Err(ShapingError::PayloadTooLarge {
                payload_len,
                max_payload,
            });
        };
        self.buckets
            .iter()
            .copied()
            .find(|&b| b >= needed)
            .ok_or(ShapingError::PayloadTooLarge {
                payload_len,
                max_payload,
            })
    }

    /// Pad `payload` into its target bucket with CSPRNG random bytes.
    /// Wire layout: `[payload_len: u16 BE][padding_len: u16 BE][payload][csprng_padding]`.
    pub fn shape(&self, payload: &[u8]) -> Result<Vec<u8>, ShapingError> {
        let bucket = self.select_bucket(payload.len())?;
        let pad_len = bucket - SHAPING_HEADER_LEN - payload.len();
        let payload_u16 =
            u16::try_from(payload.len()).map_err(|_| ShapingError::PayloadTooLarge {
                payload_len: payload.len(),
                max_payload: self.max_payload_per_packet(),
            })?;
        let pad_u16 = u16::try_from(pad_len).map_err(|_| ShapingError::InvalidBuckets)?;

        let mut out = vec![0u8; bucket];
        out[0..2].copy_from_slice(&payload_u16.to_be_bytes());
        out[2..4].copy_from_slice(&pad_u16.to_be_bytes());
        out[4..4 + payload.len()].copy_from_slice(payload);
        if pad_len > 0 {
            getrandom::fill(&mut out[4 + payload.len()..]).map_err(|_| ShapingError::RngFailure)?;
        }
        Ok(out)
    }

    /// Losslessly unpack a shaped packet with strict L-007 bounds checks.
    pub fn unshape(&self, wire: &[u8]) -> Result<Vec<u8>, ShapingError> {
        if wire.len() < SHAPING_HEADER_LEN || wire.len() > MAX_SHAPING_BUCKET_BYTES {
            return Err(ShapingError::MalformedPacket("length out of bounds"));
        }
        if self.strict_bucket_check && !self.buckets.contains(&wire.len()) {
            return Err(ShapingError::UnexpectedBucketSize(wire.len()));
        }
        let payload_len = u16::from_be_bytes([wire[0], wire[1]]) as usize;
        let pad_len = u16::from_be_bytes([wire[2], wire[3]]) as usize;
        let expected_total = SHAPING_HEADER_LEN
            .checked_add(payload_len)
            .and_then(|v| v.checked_add(pad_len))
            .ok_or(ShapingError::MalformedPacket("length arithmetic overflow"))?;
        if expected_total != wire.len() {
            return Err(ShapingError::MalformedPacket(
                "header length mismatch with wire packet",
            ));
        }
        Ok(wire[SHAPING_HEADER_LEN..SHAPING_HEADER_LEN + payload_len].to_vec())
    }

    /// Split an arbitrarily large plaintext into one or more bucket-shaped frames.
    pub fn shape_chunked(&self, payload: &[u8]) -> Result<Vec<Vec<u8>>, ShapingError> {
        if payload.is_empty() {
            return Ok(vec![self.shape(&[])?]);
        }
        let max_chunk = self.max_payload_per_packet();
        if max_chunk == 0 {
            return Err(ShapingError::InvalidBuckets);
        }
        let mut frames = Vec::with_capacity(payload.len().div_ceil(max_chunk));
        for chunk in payload.chunks(max_chunk) {
            frames.push(self.shape(chunk)?);
        }
        Ok(frames)
    }

    /// Losslessly reassemble an arbitrary payload from bucket-shaped frames.
    pub fn unshape_chunked(&self, frames: &[Vec<u8>]) -> Result<Vec<u8>, ShapingError> {
        let mut out = Vec::new();
        for frame in frames {
            let chunk = self.unshape(frame)?;
            out.extend_from_slice(&chunk);
        }
        Ok(out)
    }
}

/// Inter-packet timing strategy to neutralize burst-cadence traffic analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PacingMode {
    /// Constant deterministic inter-packet interval.
    Deterministic { interval_ms: u64 },
    /// Bounded Poisson process (exponential inter-arrival with mean `mean_interval_ms`).
    Poisson {
        mean_interval_ms: u64,
        min_interval_ms: u64,
        max_interval_ms: u64,
    },
}

/// Traffic timing interval calculator supporting deterministic and Poisson pacing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimingPacer {
    mode: PacingMode,
}

impl TimingPacer {
    pub const fn deterministic(interval_ms: u64) -> Self {
        Self {
            mode: PacingMode::Deterministic { interval_ms },
        }
    }

    pub fn poisson(mean_interval_ms: u64, min_interval_ms: u64, max_interval_ms: u64) -> Self {
        let lo = min_interval_ms.min(max_interval_ms);
        let hi = max_interval_ms.max(min_interval_ms);
        let mean = mean_interval_ms.max(1);
        Self {
            mode: PacingMode::Poisson {
                mean_interval_ms: mean,
                min_interval_ms: lo,
                max_interval_ms: hi,
            },
        }
    }

    pub const fn mode(&self) -> PacingMode {
        self.mode
    }

    /// Compute the next inter-packet delay from a caller-supplied uniform sample `u01 in (0, 1)`.
    pub fn delay_from_uniform(&self, u01: f64) -> Duration {
        match self.mode {
            PacingMode::Deterministic { interval_ms } => Duration::from_millis(interval_ms),
            PacingMode::Poisson {
                mean_interval_ms,
                min_interval_ms,
                max_interval_ms,
            } => {
                let u = u01.clamp(1e-9, 1.0 - 1e-9);
                let raw_ms = -(mean_interval_ms as f64) * (1.0 - u).ln();
                let clamped = raw_ms
                    .round()
                    .clamp(min_interval_ms as f64, max_interval_ms as f64)
                    as u64;
                Duration::from_millis(clamped)
            }
        }
    }

    /// Sample the next inter-packet delay using OS CSPRNG (`getrandom`).
    pub fn next_delay(&self) -> Result<Duration, ShapingError> {
        match self.mode {
            PacingMode::Deterministic { interval_ms } => Ok(Duration::from_millis(interval_ms)),
            PacingMode::Poisson { .. } => {
                let mut raw = [0u8; 8];
                getrandom::fill(&mut raw).map_err(|_| ShapingError::RngFailure)?;
                let bits = u64::from_le_bytes(raw) >> 11;
                let u01 = (bits as f64 + 0.5) / ((1u64 << 53) as f64);
                Ok(self.delay_from_uniform(u01))
            }
        }
    }
}
