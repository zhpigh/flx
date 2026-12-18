//! Strict slug/TTL/deadline validators, clamping helpers, and domain-separated `CircleManager`
//! MAC authentication for the Wave 65 `sovereign.stream.v1` 4-lane real-time stream pipe.

use std::fmt;

use flx_core::{GuardrailError, is_valid_identifier_slug};
use flx_mesh::{CircleManager, encode_hex};

use crate::tunnel::guard::contains_control_or_invisible;

use super::types::{MAX_FRAME_MAX_AGE_MS, MAX_STREAM_TTL_SECS, StreamLane};

const STREAM_FRAME_MAC_DOMAIN: &[u8] = b"sovereign.stream.v1:frame\0";

/// Generate a CSPRNG `strm-<16-hex>` stream identifier.
pub fn generate_stream_id() -> String {
    let mut raw = [0u8; 8];
    if getrandom::fill(&mut raw).is_err() {
        panic!("getrandom CSPRNG failed");
    }
    format!("strm-{}", encode_hex(&raw))
}

/// Validate a stream identifier (`4..=128` ASCII alphanumeric, `-`, or `_`).
pub fn validate_stream_id(raw: &str) -> Result<String, GuardrailError> {
    if contains_control_or_invisible(raw) {
        return Err(GuardrailError::invalid_argument(
            "stream_id",
            "stream_id contains forbidden control or invisible characters",
        ));
    }
    let trimmed = raw.trim();
    if !(4..=128).contains(&trimmed.len())
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(GuardrailError::invalid_argument(
            "stream_id",
            "stream_id must be 4..=128 ASCII alphanumeric, '-', or '_' characters",
        ));
    }
    Ok(trimmed.to_string())
}

/// Validate optional `owner_app` tag (`1..=64` safe identifier slug).
pub fn validate_owner_app(raw: &str) -> Result<String, GuardrailError> {
    if contains_control_or_invisible(raw) {
        return Err(GuardrailError::invalid_argument(
            "owner_app",
            "owner_app contains forbidden control or invisible characters",
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 64 || !is_valid_identifier_slug(trimmed) {
        return Err(GuardrailError::invalid_argument(
            "owner_app",
            "owner_app must be a valid identifier slug (1..=64 chars)",
        ));
    }
    Ok(trimmed.to_string())
}

/// Validate optional close `reason` (`1..=128` UTF-8 bytes without control/invisible chars).
pub fn validate_close_reason(raw: &str) -> Result<String, GuardrailError> {
    if contains_control_or_invisible(raw) {
        return Err(GuardrailError::invalid_argument(
            "reason",
            "reason contains forbidden control or invisible characters",
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return Err(GuardrailError::invalid_argument(
            "reason",
            "reason must be 1..=128 bytes",
        ));
    }
    Ok(trimmed.to_string())
}

/// Validate `ttl_secs` (`1..=86_400`).
pub fn validate_stream_ttl(ttl_secs: u64) -> Result<u64, GuardrailError> {
    if ttl_secs == 0 || ttl_secs > MAX_STREAM_TTL_SECS {
        return Err(GuardrailError::invalid_argument(
            "ttl_secs",
            &format!("ttl_secs must be 1..={MAX_STREAM_TTL_SECS}"),
        ));
    }
    Ok(ttl_secs)
}

/// Validate per-frame `max_age_ms` (`1..=60_000`).
pub fn validate_max_age_ms(max_age_ms: u64) -> Result<u64, GuardrailError> {
    if max_age_ms == 0 || max_age_ms > MAX_FRAME_MAX_AGE_MS {
        return Err(GuardrailError::invalid_argument(
            "max_age_ms",
            &format!("max_age_ms must be 1..={MAX_FRAME_MAX_AGE_MS}"),
        ));
    }
    Ok(max_age_ms)
}

/// Clamp a stream session `expires_at_ms` to `now_ms + MAX_STREAM_TTL_SECS * 1000`.
pub const fn clamp_stream_expires_at_ms(raw_expires_at_ms: u64, now_ms: u64) -> u64 {
    let max_allowed = now_ms.saturating_add(MAX_STREAM_TTL_SECS.saturating_mul(1000));
    if raw_expires_at_ms < max_allowed {
        raw_expires_at_ms
    } else {
        max_allowed
    }
}

/// Clamp a frame deadline (`expires_at_ms`) to BOTH `now_ms + MAX_FRAME_MAX_AGE_MS`
/// AND the parent stream's `session_expires_at_ms` (and optional `max_age_cap_ms`).
pub const fn clamp_frame_deadline_ms(
    raw_deadline_ms: u64,
    now_ms: u64,
    session_expires_at_ms: u64,
    max_age_cap_ms: u64,
) -> u64 {
    let capped_age = if max_age_cap_ms < MAX_FRAME_MAX_AGE_MS {
        max_age_cap_ms
    } else {
        MAX_FRAME_MAX_AGE_MS
    };
    let age_ceiling = now_ms.saturating_add(capped_age);
    let upper = if age_ceiling < session_expires_at_ms {
        age_ceiling
    } else {
        session_expires_at_ms
    };
    if raw_deadline_ms < upper {
        raw_deadline_ms
    } else {
        upper
    }
}

/// Borrowed fields bound into a `sovereign.stream.v1` frame circle MAC.
/// Custom `Debug` redacts `payload_b64` so payloads NEVER leak into logs.
#[derive(Clone, Copy)]
pub struct StreamFrameMacFields<'a> {
    pub circle_id: &'a str,
    pub stream_id: &'a str,
    pub sender_peer_id: &'a str,
    pub lane: StreamLane,
    pub seq: u64,
    pub expires_at_ms: u64,
    pub payload_b64: &'a str,
}

impl fmt::Debug for StreamFrameMacFields<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamFrameMacFields")
            .field("circle_id", &self.circle_id)
            .field("stream_id", &self.stream_id)
            .field("sender_peer_id", &self.sender_peer_id)
            .field("lane", &self.lane)
            .field("seq", &self.seq)
            .field("expires_at_ms", &self.expires_at_ms)
            .field("payload_b64", &"[REDACTED]")
            .finish()
    }
}

/// Build the unambiguous domain-separated, length-prefixed/fixed-width MAC input binding
/// `(circle_id, stream_id, sender_peer_id, lane, seq, expires_at_ms, payload_b64)`.
pub fn compute_stream_frame_mac_input(f: &StreamFrameMacFields<'_>) -> Vec<u8> {
    let lane_str = f.lane.as_str();
    let str_fields = [
        f.circle_id,
        f.stream_id,
        f.sender_peer_id,
        lane_str,
        f.payload_b64,
    ];
    let cap = STREAM_FRAME_MAC_DOMAIN.len()
        + str_fields.iter().map(|s| 4 + s.len()).sum::<usize>()
        + 1
        + 8
        + 8;
    let mut out = Vec::with_capacity(cap);
    out.extend_from_slice(STREAM_FRAME_MAC_DOMAIN);
    for s in str_fields {
        out.extend_from_slice(&(s.len() as u32).to_be_bytes());
        out.extend_from_slice(s.as_bytes());
    }
    out.push(f.lane.wire_id());
    out.extend_from_slice(&f.seq.to_be_bytes());
    out.extend_from_slice(&f.expires_at_ms.to_be_bytes());
    out
}

/// Sign a stream frame using `CircleManager`'s isolated circle root key.
pub fn sign_stream_frame_mac(
    circles: &CircleManager,
    fields: &StreamFrameMacFields<'_>,
) -> Result<[u8; 32], GuardrailError> {
    let mac_in = compute_stream_frame_mac_input(fields);
    circles
        .authenticate_circle_frame(fields.circle_id, &mac_in)
        .map_err(|e| GuardrailError::conflict(&e.to_string()))
}

/// Verify a stream frame MAC in constant time against `CircleManager`'s isolated circle root key.
pub fn verify_stream_frame_mac(
    circles: &CircleManager,
    fields: &StreamFrameMacFields<'_>,
    mac: &[u8; 32],
) -> bool {
    let mac_in = compute_stream_frame_mac_input(fields);
    circles.verify_circle_frame(fields.circle_id, &mac_in, mac)
}
