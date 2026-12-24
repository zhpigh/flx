//! Strict field validators, domain-separated `CircleManager` MAC builders, SHA-256 helpers,
//! and compact missing-range summarizer for the Wave 63 `sovereign.transfer.v1` pipe.

use flx_core::GuardrailError;
use flx_mesh::{ChunkBitmap, CircleManager, decode_hex, encode_hex, is_forbidden_bidi_or_format};
use sha2::{Digest, Sha256};

use crate::sync_pipe::decode_strict_base64;
use crate::tunnel::guard::contains_control_or_invisible;

use super::types::{
    MAX_CHUNKS_PER_TRANSFER, MAX_PIPE_CHUNK_BYTES, MAX_TRANSFER_FILE_BYTES, MAX_TRANSFER_TTL_SECS,
    MIN_PIPE_CHUNK_BYTES, MissingChunkRange,
};

const OFFER_MAC_DOMAIN: &[u8] = b"sovereign.transfer.v1:offer\0";
const CHUNK_MAC_DOMAIN: &[u8] = b"sovereign.transfer.v1:chunk\0";

const WINDOWS_RESERVED_BASENAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Compute lowercase 64-hex SHA-256 digest of a byte slice.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    encode_hex(&hasher.finalize())
}

/// Strictly validate a 64-char lowercase hexadecimal SHA-256 string.
pub fn validate_sha256_hex(raw: &str, field: &str) -> Result<String, GuardrailError> {
    if contains_control_or_invisible(raw) {
        return Err(GuardrailError::invalid_argument(
            field,
            "contains forbidden control or invisible characters",
        ));
    }
    let trimmed = raw.trim();
    if trimmed.len() != 64
        || !trimmed
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(GuardrailError::invalid_argument(
            field,
            "must be 64 lowercase hexadecimal characters",
        ));
    }
    Ok(trimmed.to_string())
}

/// Strictly validate a 64-char lowercase hexadecimal 32-byte MAC string.
pub fn decode_mac_hex(raw: &str, field: &str) -> Result<[u8; 32], GuardrailError> {
    let hex_s = validate_sha256_hex(raw, field)?;
    let bytes = decode_hex(&hex_s)
        .ok_or_else(|| GuardrailError::invalid_argument(field, "invalid hex MAC"))?;
    let arr: [u8; 32] = bytes
        .try_into()
        .map_err(|_| GuardrailError::invalid_argument(field, "MAC must be 32 bytes"))?;
    Ok(arr)
}

/// Validate a transfer session identifier safe for both RPC lookup and `.flx-part.<id>.<pid>`.
pub fn validate_transfer_id_slug(raw: &str) -> Result<String, GuardrailError> {
    if contains_control_or_invisible(raw) {
        return Err(GuardrailError::invalid_argument(
            "transfer_id",
            "transfer_id contains forbidden control or invisible characters",
        ));
    }
    let trimmed = raw.trim();
    if !(4..=128).contains(&trimmed.len())
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(GuardrailError::invalid_argument(
            "transfer_id",
            "transfer_id must be 4..=128 ASCII alphanumeric, '-', or '_' characters",
        ));
    }
    Ok(trimmed.to_string())
}

/// Strictly validate a single safe remote `file_name` basename.
///
/// Rejects empty strings, `.`, `..`, `/`, `\`, NUL/control/BiDi/invisible chars, colons,
/// shell/Windows special chars, trailing dots/whitespace, internal `.flx-part.` prefix, and
/// Windows reserved device names (`CON`, `NUL`, `COM1`..`COM9`, `LPT1`..`LPT9`, etc.).
pub fn validate_safe_basename(raw: &str) -> Result<String, GuardrailError> {
    let bad = |msg: &str| GuardrailError::invalid_argument("file_name", msg);
    if raw.is_empty() || raw.len() > 255 {
        return Err(bad("file_name must be 1..=255 UTF-8 bytes"));
    }
    if raw.trim() != raw || raw.ends_with('.') {
        return Err(bad(
            "file_name must not have leading/trailing whitespace or trailing dot",
        ));
    }
    if raw == "." || raw == ".." || raw.contains("..") {
        return Err(bad("file_name must not contain '.' or '..' traversal"));
    }
    if raw.contains('/') || raw.contains('\\') {
        return Err(bad(
            "file_name must be a single basename without separators",
        ));
    }
    if raw
        .get(..".flx-part.".len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(".flx-part."))
    {
        return Err(bad("file_name must not use reserved .flx-part. prefix"));
    }
    for ch in raw.chars() {
        if ch == '\0'
            || ch.is_control()
            || is_forbidden_bidi_or_format(ch)
            || matches!(ch, ':' | '"' | '*' | '?' | '<' | '>' | '|')
        {
            return Err(bad("file_name contains forbidden character"));
        }
    }
    if contains_control_or_invisible(raw) {
        return Err(bad("file_name contains forbidden invisible character"));
    }
    let stem = raw.split('.').next().unwrap_or(raw).to_ascii_uppercase();
    if WINDOWS_RESERVED_BASENAMES.contains(&stem.as_str()) {
        return Err(bad("file_name uses a Windows reserved device name"));
    }
    Ok(raw.to_string())
}

/// Validate `total_bytes`, `chunk_size`, and derive bounded `total_chunks`.
pub fn validate_transfer_geometry(
    total_bytes: u64,
    chunk_size: u32,
) -> Result<u32, GuardrailError> {
    if total_bytes == 0 || total_bytes > MAX_TRANSFER_FILE_BYTES {
        return Err(GuardrailError::invalid_argument(
            "total_bytes",
            &format!("total_bytes must be 1..={MAX_TRANSFER_FILE_BYTES}"),
        ));
    }
    if !(MIN_PIPE_CHUNK_BYTES..=MAX_PIPE_CHUNK_BYTES).contains(&chunk_size) {
        return Err(GuardrailError::invalid_argument(
            "chunk_size",
            &format!("chunk_size must be {MIN_PIPE_CHUNK_BYTES}..={MAX_PIPE_CHUNK_BYTES}"),
        ));
    }
    let chunks_u64 = total_bytes.div_ceil(chunk_size as u64);
    if chunks_u64 == 0 || chunks_u64 > MAX_CHUNKS_PER_TRANSFER as u64 {
        return Err(GuardrailError::invalid_argument(
            "chunk_size",
            &format!("derived chunk count {chunks_u64} exceeds cap {MAX_CHUNKS_PER_TRANSFER}"),
        ));
    }
    Ok(chunks_u64 as u32)
}

/// Validate `ttl_secs` (`1..=MAX_TRANSFER_TTL_SECS`).
pub fn validate_transfer_ttl(ttl_secs: u64) -> Result<u64, GuardrailError> {
    if ttl_secs == 0 || ttl_secs > MAX_TRANSFER_TTL_SECS {
        return Err(GuardrailError::invalid_argument(
            "ttl_secs",
            &format!("ttl_secs must be 1..={MAX_TRANSFER_TTL_SECS}"),
        ));
    }
    Ok(ttl_secs)
}

/// Clamp any inbound/requested `expires_at_ms` to `now_ms + MAX_TRANSFER_TTL_SECS * 1000`.
pub const fn clamp_expires_at_ms(raw_expires_at_ms: u64, now_ms: u64) -> u64 {
    let max_allowed = now_ms.saturating_add(MAX_TRANSFER_TTL_SECS.saturating_mul(1000));
    if raw_expires_at_ms < max_allowed {
        raw_expires_at_ms
    } else {
        max_allowed
    }
}

/// Decode a strict RFC 4648 base64 chunk payload (`1..=MAX_PIPE_CHUNK_BYTES` bytes).
pub fn decode_chunk_b64(raw: &str) -> Result<Vec<u8>, GuardrailError> {
    if contains_control_or_invisible(raw) {
        return Err(GuardrailError::invalid_argument(
            "data_b64",
            "data_b64 contains forbidden control or invisible characters",
        ));
    }
    let decoded = decode_strict_base64(raw.trim()).map_err(|_| {
        GuardrailError::invalid_argument(
            "data_b64",
            &format!("invalid base64 or exceeds {MAX_PIPE_CHUNK_BYTES} bytes"),
        )
    })?;
    if decoded.len() > MAX_PIPE_CHUNK_BYTES as usize {
        return Err(GuardrailError::invalid_argument(
            "data_b64",
            &format!("decoded chunk exceeds {MAX_PIPE_CHUNK_BYTES} bytes"),
        ));
    }
    Ok(decoded)
}

/// Compress missing bits in `ChunkBitmap` into inclusive contiguous ranges `[start, end]`.
pub fn compute_missing_ranges(bitmap: &ChunkBitmap) -> Vec<MissingChunkRange> {
    let mut ranges = Vec::new();
    let total = bitmap.chunk_count();
    let mut start: Option<u32> = None;
    for idx in 0..total {
        if !bitmap.is_set(idx) {
            if start.is_none() {
                start = Some(idx);
            }
        } else if let Some(s) = start.take() {
            ranges.push(MissingChunkRange {
                start: s,
                end: idx - 1,
            });
        }
    }
    if let Some(s) = start {
        ranges.push(MissingChunkRange {
            start: s,
            end: total - 1,
        });
    }
    ranges
}

/// Borrowed fields bound into a `sovereign.transfer.v1` offer MAC.
#[derive(Debug, Clone, Copy)]
pub struct OfferMacFields<'a> {
    pub circle_id: &'a str,
    pub transfer_id: &'a str,
    pub sender_peer_id: &'a str,
    pub peer_id: &'a str,
    pub file_name: &'a str,
    pub file_sha256: &'a str,
    pub total_bytes: u64,
    pub chunk_size: u32,
    pub total_chunks: u32,
    pub expires_at_ms: u64,
}

/// Build unambiguous domain-separated, length-prefixed offer MAC input.
pub fn compute_offer_mac_input(f: &OfferMacFields<'_>) -> Vec<u8> {
    let str_fields = [
        f.circle_id,
        f.transfer_id,
        f.sender_peer_id,
        f.peer_id,
        f.file_name,
        f.file_sha256,
    ];
    let cap = OFFER_MAC_DOMAIN.len()
        + str_fields.iter().map(|s| 4 + s.len()).sum::<usize>()
        + 8
        + 4
        + 4
        + 8;
    let mut out = Vec::with_capacity(cap);
    out.extend_from_slice(OFFER_MAC_DOMAIN);
    for s in str_fields {
        out.extend_from_slice(&(s.len() as u32).to_be_bytes());
        out.extend_from_slice(s.as_bytes());
    }
    out.extend_from_slice(&f.total_bytes.to_be_bytes());
    out.extend_from_slice(&f.chunk_size.to_be_bytes());
    out.extend_from_slice(&f.total_chunks.to_be_bytes());
    out.extend_from_slice(&f.expires_at_ms.to_be_bytes());
    out
}

/// Borrowed fields bound into a `sovereign.transfer.v1` chunk MAC.
#[derive(Debug, Clone, Copy)]
pub struct ChunkMacFields<'a> {
    pub circle_id: &'a str,
    pub transfer_id: &'a str,
    pub sender_peer_id: &'a str,
    pub chunk_index: u32,
    pub offset: u64,
    pub len: u32,
    pub chunk_sha256: &'a str,
    pub expires_at_ms: u64,
}

/// Build unambiguous domain-separated, fixed-length/length-prefixed chunk MAC input.
pub fn compute_chunk_mac_input(f: &ChunkMacFields<'_>) -> Vec<u8> {
    let str_fields = [f.circle_id, f.transfer_id, f.sender_peer_id, f.chunk_sha256];
    let cap = CHUNK_MAC_DOMAIN.len()
        + str_fields.iter().map(|s| 4 + s.len()).sum::<usize>()
        + 4
        + 8
        + 4
        + 8;
    let mut out = Vec::with_capacity(cap);
    out.extend_from_slice(CHUNK_MAC_DOMAIN);
    for s in str_fields {
        out.extend_from_slice(&(s.len() as u32).to_be_bytes());
        out.extend_from_slice(s.as_bytes());
    }
    out.extend_from_slice(&f.chunk_index.to_be_bytes());
    out.extend_from_slice(&f.offset.to_be_bytes());
    out.extend_from_slice(&f.len.to_be_bytes());
    out.extend_from_slice(&f.expires_at_ms.to_be_bytes());
    out
}

/// Sign a chunk frame using `CircleManager`'s isolated circle root key.
pub fn sign_chunk_mac(
    circles: &CircleManager,
    fields: &ChunkMacFields<'_>,
) -> Result<[u8; 32], GuardrailError> {
    let mac_in = compute_chunk_mac_input(fields);
    circles
        .authenticate_circle_frame(fields.circle_id, &mac_in)
        .map_err(|e| GuardrailError::conflict(&e.to_string()))
}

/// Sign an offer frame using `CircleManager`'s isolated circle root key.
pub fn sign_offer_mac(
    circles: &CircleManager,
    fields: &OfferMacFields<'_>,
) -> Result<[u8; 32], GuardrailError> {
    let mac_in = compute_offer_mac_input(fields);
    circles
        .authenticate_circle_frame(fields.circle_id, &mac_in)
        .map_err(|e| GuardrailError::conflict(&e.to_string()))
}
