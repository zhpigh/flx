//! Strict validation, zero-dependency RFC 4648 base64 codec, and redacted opaque ciphertext
//! wrapper for the Wave 59 `sovereign.sync.v1` P2P encrypted sync payload pipe.
//!
//! `flx` NEVER decrypts, parses, or logs business plaintext; every payload is treated strictly
//! as opaque base64-encoded ciphertext bounded to `MAX_SYNC_PAYLOAD_BYTES` (512 KiB decoded).

use std::fmt;

use flx_core::{GuardrailError, is_valid_identifier_slug, is_valid_peer_id};
use flx_mesh::validate_circle_slug;
use serde::Serialize;

use crate::tunnel::guard::contains_control_or_invisible;

/// Authoritative transport envelope schema identifier.
pub const SCHEMA_SOVEREIGN_SYNC_V1: &str = "sovereign.sync.v1";
/// Maximum distinct `(circle_id, topic)` namespaces tracked concurrently.
pub const MAX_TOPICS: usize = 64;
/// Maximum topic slug length in ASCII bytes (`1..=64`).
pub const MAX_TOPIC_LEN: usize = 64;
/// Maximum decoded opaque ciphertext size per envelope (512 KiB).
pub const MAX_SYNC_PAYLOAD_BYTES: usize = 512 * 1024;
/// Maximum canonical standard base64 string length for `MAX_SYNC_PAYLOAD_BYTES`.
pub const MAX_SYNC_B64_LEN: usize = MAX_SYNC_PAYLOAD_BYTES.div_ceil(3) * 4;
/// Default envelope TTL in seconds (1 hour).
pub const DEFAULT_SYNC_TTL_SECS: u64 = 3600;
/// Hard upper bound on envelope TTL in seconds (24 hours).
pub const MAX_SYNC_TTL_SECS: u64 = 86_400;
/// Default page size for `sync.recv`.
pub const DEFAULT_RECV_LIMIT: usize = 32;
/// Maximum page size for `sync.recv`.
pub const MAX_RECV_LIMIT: usize = 128;
/// Bounded per-topic pending queue depth (outbox and inbox independently) to prevent OOM.
pub const MAX_PENDING_PER_TOPIC: usize = 512;
/// Bounded per-topic `msg_id` deduplication cache capacity.
pub const MAX_DEDUP_IDS_PER_TOPIC: usize = 2048;
/// Maximum `msg_ids` accepted in a single `sync.ack` request.
pub const MAX_ACK_MSG_IDS: usize = 128;

const B64_ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const MAC_DOMAIN_PREFIX: &[u8] = b"sovereign.sync.v1:envelope\0";

/// Opaque validated base64 ciphertext whose `Debug` output NEVER prints payload contents.
#[derive(Clone, PartialEq, Eq)]
pub struct OpaqueCiphertext {
    b64: String,
    decoded_len: usize,
}

impl OpaqueCiphertext {
    /// Validate a base64 string strictly (RFC 4648 standard alphabet, canonical padding,
    /// `1..=512 KiB` decoded) and wrap it without inspecting or interpreting the decoded bytes.
    pub fn new_verified(raw: &str) -> Result<Self, GuardrailError> {
        if contains_control_or_invisible(raw) {
            return Err(GuardrailError::invalid_argument(
                "ciphertext_b64",
                "ciphertext_b64 contains forbidden control or invisible characters",
            ));
        }
        let trimmed = raw.trim();
        let decoded = decode_strict_base64(trimmed)?;
        Ok(Self {
            b64: trimmed.to_string(),
            decoded_len: decoded.len(),
        })
    }

    /// Encode raw opaque ciphertext bytes (`1..=512 KiB`) to canonical RFC 4648 base64.
    pub fn from_raw_bytes(bytes: &[u8]) -> Result<Self, GuardrailError> {
        if bytes.is_empty() || bytes.len() > MAX_SYNC_PAYLOAD_BYTES {
            return Err(GuardrailError::invalid_argument(
                "ciphertext_b64",
                &format!("ciphertext bytes must be 1..={MAX_SYNC_PAYLOAD_BYTES}"),
            ));
        }
        Ok(Self {
            b64: encode_standard_base64(bytes),
            decoded_len: bytes.len(),
        })
    }

    /// Access the verified canonical base64 representation (never log this value).
    pub fn as_b64_str(&self) -> &str {
        &self.b64
    }

    /// Exact decoded byte length of the opaque ciphertext.
    pub const fn decoded_len(&self) -> usize {
        self.decoded_len
    }

    /// Decode back into opaque bytes (for transport framing/MAC only, never business parsing).
    pub fn decode_bytes(&self) -> Result<Vec<u8>, GuardrailError> {
        decode_strict_base64(&self.b64)
    }
}

impl fmt::Debug for OpaqueCiphertext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "OpaqueCiphertext([REDACTED; {}B])", self.decoded_len)
    }
}

impl Serialize for OpaqueCiphertext {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.b64)
    }
}

/// Target peer specification parsed from `target_peer_id` (`"*"` broadcast vs single peer).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetPeer {
    BroadcastOnline,
    Single(String),
}

/// Validate a strict lowercase sync topic slug (`a-z0-9._-`, length `1..=64`, no `..`,
/// starts/ends with ASCII lowercase alphanumeric).
pub fn validate_topic_slug(raw: &str) -> Result<String, GuardrailError> {
    let bad = |msg: &str| GuardrailError::invalid_argument("topic", msg);
    if contains_control_or_invisible(raw) {
        return Err(bad(
            "topic contains forbidden control or invisible characters",
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_TOPIC_LEN {
        return Err(bad("topic length must be 1..=64"));
    }
    if trimmed.contains("..") {
        return Err(bad("topic must not contain '..'"));
    }
    let bytes = trimmed.as_bytes();
    let is_alnum_lower = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    if !is_alnum_lower(bytes[0]) || !is_alnum_lower(bytes[bytes.len() - 1]) {
        return Err(bad("topic must start and end with a-z or 0-9"));
    }
    if !bytes
        .iter()
        .all(|&b| is_alnum_lower(b) || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(bad("topic may only contain a-z, 0-9, '.', '_', '-'"));
    }
    Ok(trimmed.to_string())
}

/// Validate an optional/explicit `circle_id` slug.
pub fn validate_circle_id(raw: &str) -> Result<String, GuardrailError> {
    if contains_control_or_invisible(raw) {
        return Err(GuardrailError::invalid_argument(
            "circle_id",
            "circle_id contains forbidden control or invisible characters",
        ));
    }
    let trimmed = raw.trim();
    validate_circle_slug(trimmed).map_err(|msg| GuardrailError::invalid_argument("circle_id", msg))
}

/// Validate a client idempotency `msg_id` slug (`1..=128`).
pub fn validate_msg_id(raw: &str) -> Result<String, GuardrailError> {
    if contains_control_or_invisible(raw) {
        return Err(GuardrailError::invalid_argument(
            "msg_id",
            "msg_id contains forbidden control or invisible characters",
        ));
    }
    let trimmed = raw.trim();
    if !is_valid_identifier_slug(trimmed) {
        return Err(GuardrailError::invalid_argument(
            "msg_id",
            "msg_id must be a valid identifier slug (1..=128 chars)",
        ));
    }
    Ok(trimmed.to_string())
}

/// Validate a single peer ID under `field`.
pub fn validate_peer_id(raw: &str, field: &str) -> Result<String, GuardrailError> {
    if contains_control_or_invisible(raw) {
        return Err(GuardrailError::invalid_argument(
            field,
            "peer_id contains forbidden control or invisible characters",
        ));
    }
    let trimmed = raw.trim();
    if !is_valid_peer_id(trimmed) {
        return Err(GuardrailError::invalid_argument(
            field,
            "invalid peer identifier",
        ));
    }
    Ok(trimmed.to_string())
}

/// Validate `target_peer_id` (`"*"` broadcast to online circle peers or a single peer ID).
pub fn validate_target_peer(raw: &str) -> Result<TargetPeer, GuardrailError> {
    if contains_control_or_invisible(raw) {
        return Err(GuardrailError::invalid_argument(
            "target_peer_id",
            "target_peer_id contains forbidden control or invisible characters",
        ));
    }
    let trimmed = raw.trim();
    if trimmed == "*" {
        return Ok(TargetPeer::BroadcastOnline);
    }
    validate_peer_id(trimmed, "target_peer_id").map(TargetPeer::Single)
}

/// Validate `ttl_sec` (`1..=86_400`).
pub fn validate_ttl_sec(ttl_sec: u64) -> Result<u64, GuardrailError> {
    if ttl_sec == 0 || ttl_sec > MAX_SYNC_TTL_SECS {
        return Err(GuardrailError::invalid_argument(
            "ttl_sec",
            &format!("ttl_sec must be 1..={MAX_SYNC_TTL_SECS}"),
        ));
    }
    Ok(ttl_sec)
}

/// Borrowed fields bound into a `sovereign.sync.v1` circle MAC.
/// Custom `Debug` redacts `ciphertext_b64` so payloads never leak into logs.
#[derive(Clone, Copy)]
pub struct EnvelopeMacFields<'a> {
    pub circle_id: &'a str,
    pub topic: &'a str,
    pub sender_peer_id: &'a str,
    pub msg_id: &'a str,
    pub epoch: u64,
    pub wire_seq: Option<u64>,
    pub expires_at_ms: u64,
    pub ciphertext_b64: &'a str,
}

impl fmt::Debug for EnvelopeMacFields<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EnvelopeMacFields")
            .field("circle_id", &self.circle_id)
            .field("topic", &self.topic)
            .field("sender_peer_id", &self.sender_peer_id)
            .field("msg_id", &self.msg_id)
            .field("epoch", &self.epoch)
            .field("wire_seq", &self.wire_seq)
            .field("expires_at_ms", &self.expires_at_ms)
            .field("ciphertext_b64", &"[REDACTED]")
            .finish()
    }
}

/// Build the unambiguous domain-separated, length-prefixed MAC input authenticated by
/// `CircleManager` root keys, binding circle, topic, sender, msg_id, ciphertext, epoch,
/// optional wire sequence, and expiry timestamp.
pub fn compute_envelope_mac_input(fields: &EnvelopeMacFields<'_>) -> Vec<u8> {
    let cap = MAC_DOMAIN_PREFIX.len()
        + 4 * 5
        + 8
        + 9
        + 8
        + fields.circle_id.len()
        + fields.topic.len()
        + fields.sender_peer_id.len()
        + fields.msg_id.len()
        + fields.ciphertext_b64.len();
    let mut out = Vec::with_capacity(cap);
    out.extend_from_slice(MAC_DOMAIN_PREFIX);
    for field in [
        fields.circle_id,
        fields.topic,
        fields.sender_peer_id,
        fields.msg_id,
        fields.ciphertext_b64,
    ] {
        out.extend_from_slice(&(field.len() as u32).to_be_bytes());
        out.extend_from_slice(field.as_bytes());
    }
    out.extend_from_slice(&fields.epoch.to_be_bytes());
    match fields.wire_seq {
        Some(w) => {
            out.push(1);
            out.extend_from_slice(&w.to_be_bytes());
        }
        None => {
            out.push(0);
            out.extend_from_slice(&0u64.to_be_bytes());
        }
    }
    out.extend_from_slice(&fields.expires_at_ms.to_be_bytes());
    out
}

/// Strict zero-dependency RFC 4648 standard base64 decoder enforcing canonical padding
/// and `1..=MAX_SYNC_PAYLOAD_BYTES` decoded output.
pub fn decode_strict_base64(input: &str) -> Result<Vec<u8>, GuardrailError> {
    let bad = |msg: &str| GuardrailError::invalid_argument("ciphertext_b64", msg);
    let bytes = input.as_bytes();
    if bytes.is_empty() {
        return Err(bad("ciphertext_b64 cannot be empty"));
    }
    if bytes.len() > MAX_SYNC_B64_LEN {
        return Err(bad(&format!(
            "ciphertext_b64 exceeds {MAX_SYNC_PAYLOAD_BYTES} byte decoded limit"
        )));
    }
    if bytes.len() % 4 != 0 {
        return Err(bad("ciphertext_b64 length must be a multiple of 4"));
    }
    let mut out = Vec::with_capacity((bytes.len() / 4) * 3);
    let chunks = bytes.chunks_exact(4);
    let total_chunks = chunks.len();
    for (idx, chunk) in chunks.enumerate() {
        let is_last = idx + 1 == total_chunks;
        let a = b64_val(chunk[0]).ok_or_else(|| bad("invalid base64 character"))?;
        let b = b64_val(chunk[1]).ok_or_else(|| bad("invalid base64 character"))?;
        match (chunk[2], chunk[3]) {
            (b'=', b'=') => {
                if !is_last {
                    return Err(bad("unexpected base64 padding before end"));
                }
                if (b & 0x0f) != 0 {
                    return Err(bad("non-canonical trailing base64 bits"));
                }
                out.push((a << 2) | (b >> 4));
            }
            (c2, b'=') => {
                if !is_last {
                    return Err(bad("unexpected base64 padding before end"));
                }
                let c = b64_val(c2).ok_or_else(|| bad("invalid base64 character"))?;
                if (c & 0x03) != 0 {
                    return Err(bad("non-canonical trailing base64 bits"));
                }
                out.push((a << 2) | (b >> 4));
                out.push((b << 4) | (c >> 2));
            }
            (b'=', _) => return Err(bad("malformed base64 padding")),
            (c2, c3) => {
                let c = b64_val(c2).ok_or_else(|| bad("invalid base64 character"))?;
                let d = b64_val(c3).ok_or_else(|| bad("invalid base64 character"))?;
                out.push((a << 2) | (b >> 4));
                out.push((b << 4) | (c >> 2));
                out.push((c << 6) | d);
            }
        }
    }
    if out.is_empty() || out.len() > MAX_SYNC_PAYLOAD_BYTES {
        return Err(bad(&format!(
            "decoded ciphertext must be 1..={MAX_SYNC_PAYLOAD_BYTES} bytes"
        )));
    }
    Ok(out)
}

/// Zero-dependency RFC 4648 standard base64 encoder with canonical `=` padding.
pub fn encode_standard_base64(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = if chunk.len() > 1 { chunk[1] } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] } else { 0 };
        out.push(B64_ALPHABET[(b0 >> 2) as usize] as char);
        out.push(B64_ALPHABET[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_ALPHABET[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_ALPHABET[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[inline]
const fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}
