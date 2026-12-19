//! Anti-AI-DPI Dynamic Traffic Morphing & TLS 1.3 ApplicationData Record Mimicry (`AntiDpiMorpher`).
//!
//! Defeats ML/AI packet-length classifiers via bounded CSPRNG dynamic padding (`<= 15%` default),
//! randomized multi-fragment splitting, TLS 1.3 record mimicry, and L-007 fail-closed parsing.

use std::collections::BTreeSet;

use crate::shaping::{MAX_SHAPING_BUCKET_BYTES, ShapingError};

pub const MORPH_VERSION: u8 = 1;
pub const MORPH_HEADER_LEN: usize = 6;
pub const MORPH_FLAG_MORE_FRAGMENTS: u8 = 0x01;
const MORPH_VALID_FLAGS: u8 = MORPH_FLAG_MORE_FRAGMENTS;

pub const TLS_APP_DATA_RECORD_HEADER_LEN: usize = 5;
pub const TLS_CONTENT_TYPE_APP_DATA: u8 = 0x17;
pub const TLS_LEGACY_VERSION: [u8; 2] = [0x03, 0x03];
pub const MAX_TLS_RECORD_PAYLOAD: usize = 16_384 + 256;
const TLS_AEAD_OVERHEAD_BYTES: usize = TLS_APP_DATA_RECORD_HEADER_LEN + 16;

pub const DEFAULT_MORPH_MAX_OVERHEAD_BPS: u16 = 1_500;
pub const MAX_MORPH_OVERHEAD_BPS: u16 = 5_000;
pub const MAX_MORPH_FRAGMENTS: usize = 16;
pub const MAX_MORPH_MESSAGE_BYTES: usize = 256 * 1024;
pub const MIN_MORPH_RECORD_PAYLOAD: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AntiDpiMorphConfig {
    pub max_overhead_bps: u16,
    pub max_record_payload: usize,
    pub min_fragment_bytes: usize,
    pub max_fragments: usize,
    pub tls_record_mimicry: bool,
}

impl Default for AntiDpiMorphConfig {
    fn default() -> Self {
        Self {
            max_overhead_bps: DEFAULT_MORPH_MAX_OVERHEAD_BPS,
            max_record_payload: 1_380,
            min_fragment_bytes: 256,
            max_fragments: 3,
            tls_record_mimicry: true,
        }
    }
}

impl AntiDpiMorphConfig {
    pub fn validate(&self) -> Result<(), ShapingError> {
        let max_chunk = self.max_record_payload.saturating_sub(MORPH_HEADER_LEN);
        if self.max_overhead_bps == 0 || self.max_overhead_bps > MAX_MORPH_OVERHEAD_BPS {
            return Err(ShapingError::InvalidMorphConfig("max_overhead_bps"));
        }
        if !(MIN_MORPH_RECORD_PAYLOAD..=MAX_SHAPING_BUCKET_BYTES).contains(&self.max_record_payload)
        {
            return Err(ShapingError::InvalidMorphConfig("max_record_payload"));
        }
        if self.min_fragment_bytes == 0 || self.min_fragment_bytes > max_chunk {
            return Err(ShapingError::InvalidMorphConfig("min_fragment_bytes"));
        }
        if self.max_fragments == 0 || self.max_fragments > MAX_MORPH_FRAGMENTS {
            return Err(ShapingError::InvalidMorphConfig("max_fragments"));
        }
        Ok(())
    }
}

/// Statistical summary of morphed wire-record lengths (proves variance > 0 & bounded overhead).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MorphLengthStats {
    pub samples: usize,
    pub min_len: usize,
    pub max_len: usize,
    pub mean_len: f64,
    pub variance: f64,
    pub distinct_lengths: usize,
    pub avg_overhead_ratio: f64,
}

impl MorphLengthStats {
    pub fn compute(wire_lens: &[usize], total_plaintext_bytes: usize) -> Self {
        if wire_lens.is_empty() {
            return Self::default();
        }
        let mut distinct = BTreeSet::new();
        let (mut min_len, mut max_len, mut total_wire) = (usize::MAX, 0usize, 0usize);
        for &len in wire_lens {
            min_len = min_len.min(len);
            max_len = max_len.max(len);
            total_wire = total_wire.saturating_add(len);
            distinct.insert(len);
        }
        let n = wire_lens.len() as f64;
        let mean_len = total_wire as f64 / n;
        let variance = wire_lens
            .iter()
            .map(|&l| (l as f64 - mean_len).powi(2))
            .sum::<f64>()
            / n;
        let avg_overhead_ratio = if total_plaintext_bytes == 0 {
            0.0
        } else {
            (total_wire as f64 - total_plaintext_bytes as f64) / total_plaintext_bytes as f64
        };
        Self {
            samples: wire_lens.len(),
            min_len,
            max_len,
            mean_len,
            variance,
            distinct_lengths: distinct.len(),
            avg_overhead_ratio,
        }
    }
}

/// Anti-AI-DPI traffic morpher: dynamic CSPRNG padding, random fragmentation & TLS record mimicry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AntiDpiMorpher {
    config: AntiDpiMorphConfig,
}

impl Default for AntiDpiMorpher {
    fn default() -> Self {
        Self::new(AntiDpiMorphConfig::default()).expect("default anti-DPI morph config valid")
    }
}

impl AntiDpiMorpher {
    pub fn new(config: AntiDpiMorphConfig) -> Result<Self, ShapingError> {
        config.validate()?;
        Ok(Self { config })
    }

    pub const fn config(&self) -> &AntiDpiMorphConfig {
        &self.config
    }

    pub const fn max_payload_per_frame(&self) -> usize {
        self.config.max_record_payload - MORPH_HEADER_LEN
    }

    const fn per_record_fixed(&self) -> usize {
        let tls = if self.config.tls_record_mimicry {
            TLS_AEAD_OVERHEAD_BYTES
        } else {
            0
        };
        MORPH_HEADER_LEN + tls
    }

    /// Morph a single payload with bounded dynamic CSPRNG padding.
    pub fn morph_frame(&self, payload: &[u8]) -> Result<Vec<u8>, ShapingError> {
        let max_chunk = self.max_payload_per_frame();
        if payload.len() > max_chunk {
            return Err(ShapingError::PayloadTooLarge {
                payload_len: payload.len(),
                max_payload: max_chunk,
            });
        }
        let budget = self.overhead_budget(payload.len());
        let pad_cap = budget
            .saturating_sub(self.per_record_fixed())
            .min(max_chunk - payload.len());
        let pad_len = self.sample_pad_len(payload.len(), pad_cap)?;
        encode_morphed_frame(payload, pad_len, 0)
    }

    /// Fail-closed unpack of a single non-fragmented morphed frame.
    pub fn unmorph_frame(&self, wire: &[u8]) -> Result<Vec<u8>, ShapingError> {
        let (flags, slice) = parse_morphed_frame(wire)?;
        if flags != 0 {
            return Err(ShapingError::MalformedPacket("unexpected fragment flag"));
        }
        Ok(slice.to_vec())
    }

    /// Morph a message into 1..=`max_fragments` variable-length records with bounded total overhead.
    pub fn morph_fragments(&self, payload: &[u8]) -> Result<Vec<Vec<u8>>, ShapingError> {
        if payload.len() > MAX_MORPH_MESSAGE_BYTES {
            return Err(ShapingError::PayloadTooLarge {
                payload_len: payload.len(),
                max_payload: MAX_MORPH_MESSAGE_BYTES,
            });
        }
        if payload.is_empty() {
            return Ok(vec![self.morph_frame(&[])?]);
        }
        let max_chunk = self.max_payload_per_frame();
        let min_frags = payload.len().div_ceil(max_chunk);
        if min_frags > MAX_MORPH_FRAGMENTS {
            return Err(ShapingError::PayloadTooLarge {
                payload_len: payload.len(),
                max_payload: max_chunk.saturating_mul(MAX_MORPH_FRAGMENTS),
            });
        }
        let budget = self.overhead_budget(payload.len());
        let fixed = self.per_record_fixed();
        let upper = self
            .config
            .max_fragments
            .min((payload.len() / self.config.min_fragment_bytes).max(1))
            .min((budget / fixed).max(1))
            .max(min_frags);
        let n_frags = min_frags + csprng_below(upper - min_frags + 1)?;
        let chunks = split_chunks(payload, n_frags, self.config.min_fragment_bytes, max_chunk)?;

        let mut rem_pad = budget.saturating_sub(n_frags.saturating_mul(fixed));
        let mut frames = Vec::with_capacity(n_frags);
        for (i, chunk) in chunks.iter().enumerate() {
            let left = n_frags - i;
            let room = max_chunk - chunk.len();
            let cap = if left == 1 {
                rem_pad.min(room)
            } else {
                rem_pad
                    .saturating_mul(2)
                    .div_ceil(left)
                    .min(rem_pad)
                    .min(room)
            };
            let pad_len = self.sample_pad_len(chunk.len(), cap)?;
            rem_pad = rem_pad.saturating_sub(pad_len);
            let flags = u8::from(i + 1 < n_frags) * MORPH_FLAG_MORE_FRAGMENTS;
            frames.push(encode_morphed_frame(chunk, pad_len, flags)?);
        }
        Ok(frames)
    }

    /// Fail-closed lossless reassembly of a fragmented morphed message.
    pub fn unmorph_fragments(&self, frames: &[Vec<u8>]) -> Result<Vec<u8>, ShapingError> {
        if frames.is_empty() || frames.len() > MAX_MORPH_FRAGMENTS {
            return Err(ShapingError::MalformedPacket("invalid fragment count"));
        }
        let mut out = Vec::new();
        for (idx, frame) in frames.iter().enumerate() {
            let (flags, chunk) = parse_morphed_frame(frame)?;
            let is_last = idx + 1 == frames.len();
            let has_more = (flags & MORPH_FLAG_MORE_FRAGMENTS) != 0;
            if is_last == has_more {
                return Err(ShapingError::MalformedPacket("invalid fragment boundary"));
            }
            if out.len().saturating_add(chunk.len()) > MAX_MORPH_MESSAGE_BYTES {
                return Err(ShapingError::MalformedPacket(
                    "reassembled message too large",
                ));
            }
            out.extend_from_slice(chunk);
        }
        Ok(out)
    }

    /// Wrap AEAD ciphertext into a TLS 1.3 RFC 8446 ApplicationData record `[0x17, 0x03, 0x03, len]`.
    pub fn wrap_tls_app_data_record(ciphertext: &[u8]) -> Result<Vec<u8>, ShapingError> {
        if ciphertext.is_empty() || ciphertext.len() > MAX_TLS_RECORD_PAYLOAD {
            return Err(ShapingError::MalformedPacket("tls record length bounds"));
        }
        let len_u16 = u16::try_from(ciphertext.len())
            .map_err(|_| ShapingError::MalformedPacket("tls record length overflow"))?;
        let mut out = Vec::with_capacity(TLS_APP_DATA_RECORD_HEADER_LEN + ciphertext.len());
        out.push(TLS_CONTENT_TYPE_APP_DATA);
        out.extend_from_slice(&TLS_LEGACY_VERSION);
        out.extend_from_slice(&len_u16.to_be_bytes());
        out.extend_from_slice(ciphertext);
        Ok(out)
    }

    /// Fail-closed unwrap of a TLS 1.3 ApplicationData wire record.
    pub fn unwrap_tls_app_data_record(record: &[u8]) -> Result<&[u8], ShapingError> {
        if record.len() < TLS_APP_DATA_RECORD_HEADER_LEN
            || record[0] != TLS_CONTENT_TYPE_APP_DATA
            || record[1..3] != TLS_LEGACY_VERSION
        {
            return Err(ShapingError::MalformedPacket("invalid tls record header"));
        }
        let declared = u16::from_be_bytes([record[3], record[4]]) as usize;
        if declared == 0
            || declared > MAX_TLS_RECORD_PAYLOAD
            || TLS_APP_DATA_RECORD_HEADER_LEN.checked_add(declared) != Some(record.len())
        {
            return Err(ShapingError::MalformedPacket("tls record length mismatch"));
        }
        Ok(&record[TLS_APP_DATA_RECORD_HEADER_LEN..])
    }

    fn overhead_budget(&self, payload_len: usize) -> usize {
        payload_len.saturating_mul(self.config.max_overhead_bps as usize) / 10_000
    }

    fn sample_pad_len(&self, payload_len: usize, pad_cap: usize) -> Result<usize, ShapingError> {
        if pad_cap == 0 {
            return Ok(0);
        }
        let raw = csprng_below(pad_cap + 1)?;
        if !self.config.tls_record_mimicry || pad_cap < 16 || csprng_below(2)? == 0 {
            return Ok(raw);
        }
        let snapped = (MORPH_HEADER_LEN + payload_len + raw + 15) & !15;
        Ok(snapped
            .saturating_sub(MORPH_HEADER_LEN + payload_len)
            .min(pad_cap))
    }
}

fn csprng_below(upper: usize) -> Result<usize, ShapingError> {
    if upper <= 1 {
        return Ok(0);
    }
    let mut raw = [0u8; 4];
    getrandom::fill(&mut raw).map_err(|_| ShapingError::RngFailure)?;
    Ok((u32::from_le_bytes(raw) as usize) % upper)
}

fn split_chunks(
    payload: &[u8],
    n_frags: usize,
    min_frag: usize,
    max_chunk: usize,
) -> Result<Vec<&[u8]>, ShapingError> {
    let mut chunks = Vec::with_capacity(n_frags);
    let mut off = 0usize;
    for i in 0..n_frags {
        let (rem, left) = (payload.len() - off, n_frags - i);
        let len = if left == 1 {
            rem
        } else {
            let floor = min_frag.min(rem / left).max(1);
            let lo = rem.saturating_sub((left - 1) * max_chunk).max(floor);
            let hi = rem
                .saturating_sub((left - 1) * floor)
                .min(max_chunk)
                .max(lo);
            lo + csprng_below(hi - lo + 1)?
        };
        chunks.push(&payload[off..off + len]);
        off += len;
    }
    Ok(chunks)
}

fn encode_morphed_frame(
    payload: &[u8],
    pad_len: usize,
    flags: u8,
) -> Result<Vec<u8>, ShapingError> {
    let p_u16 = u16::try_from(payload.len())
        .map_err(|_| ShapingError::MalformedPacket("payload exceeds u16"))?;
    let pad_u16 =
        u16::try_from(pad_len).map_err(|_| ShapingError::MalformedPacket("pad exceeds u16"))?;
    let total = MORPH_HEADER_LEN
        .checked_add(payload.len())
        .and_then(|v| v.checked_add(pad_len))
        .filter(|&v| v <= MAX_SHAPING_BUCKET_BYTES)
        .ok_or(ShapingError::MalformedPacket("morphed frame overflow"))?;
    let mut out = vec![0u8; total];
    out[0] = MORPH_VERSION;
    out[1] = flags;
    out[2..4].copy_from_slice(&p_u16.to_be_bytes());
    out[4..6].copy_from_slice(&pad_u16.to_be_bytes());
    out[MORPH_HEADER_LEN..MORPH_HEADER_LEN + payload.len()].copy_from_slice(payload);
    if pad_len > 0 {
        getrandom::fill(&mut out[MORPH_HEADER_LEN + payload.len()..])
            .map_err(|_| ShapingError::RngFailure)?;
    }
    Ok(out)
}

fn parse_morphed_frame(wire: &[u8]) -> Result<(u8, &[u8]), ShapingError> {
    if wire.len() < MORPH_HEADER_LEN || wire.len() > MAX_SHAPING_BUCKET_BYTES {
        return Err(ShapingError::MalformedPacket("frame length out of bounds"));
    }
    if wire[0] != MORPH_VERSION || (wire[1] & !MORPH_VALID_FLAGS) != 0 {
        return Err(ShapingError::MalformedPacket("invalid version or flags"));
    }
    let payload_len = u16::from_be_bytes([wire[2], wire[3]]) as usize;
    let pad_len = u16::from_be_bytes([wire[4], wire[5]]) as usize;
    let expected = MORPH_HEADER_LEN
        .checked_add(payload_len)
        .and_then(|v| v.checked_add(pad_len));
    if expected != Some(wire.len()) {
        return Err(ShapingError::MalformedPacket("header length mismatch"));
    }
    Ok((
        wire[1],
        &wire[MORPH_HEADER_LEN..MORPH_HEADER_LEN + payload_len],
    ))
}
