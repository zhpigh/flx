//! RSI #21 strict raw-byte JSON duplicate-key validator & identifier slug guard.
//!
//! Delegates RFC 8259 recursive duplicate-key validation (including Unicode escape equivalents
//! such as `"ok"` vs `"\u006fk"`) directly to `sovereign_proto::validate_no_duplicate_keys`
//! while preserving `flx`'s `MAX_STRICT_JSON_DEPTH = 64` anti-DoS depth ceiling.

use serde::de::DeserializeOwned;

pub use sovereign_proto::validate_no_duplicate_keys;

/// Hard recursion depth limit matching `serde_strict.rs` to prevent stack exhaustion.
pub const MAX_STRICT_JSON_DEPTH: usize = 64;

/// Maximum allowed byte length for control-plane identifier slugs (`lease_id`, `proxy_id`,
/// `transfer_id`, `peer_id`, `request_id`, `tx_id`).
pub const MAX_IDENTIFIER_SLUG_LEN: usize = 128;

/// Strict identifier slug validator run BEFORE any session/transfer/lease/peer table lookup.
///
/// Rejects empty strings, leading/trailing whitespace, control characters, path separators,
/// traversal (`..`), and oversized strings.
pub fn is_valid_identifier_slug(raw: &str) -> bool {
    if raw.is_empty() || raw.trim() != raw || raw.len() > MAX_IDENTIFIER_SLUG_LEN {
        return false;
    }
    if raw == "." || raw == ".." || raw.contains("..") {
        return false;
    }
    raw.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':' | b'@'))
}

/// Strict validator for mesh peer identifiers (`flx://peer/<slug>` or plain `<slug>`).
pub fn is_valid_peer_id(raw: &str) -> bool {
    if raw.is_empty() || raw.trim() != raw {
        return false;
    }
    match raw.strip_prefix("flx://peer/") {
        Some(rest) => is_valid_identifier_slug(rest),
        None => is_valid_identifier_slug(raw),
    }
}

/// Enforce `MAX_STRICT_JSON_DEPTH` on raw JSON tokens (ignoring brackets inside quoted strings).
fn check_json_depth(text: &str) -> Result<(), serde_json::Error> {
    let bytes = text.as_bytes();
    let (mut depth, mut in_str, mut escaped) = (0usize, false, false);
    for &b in bytes {
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' | b'[' => {
                depth += 1;
                if depth > MAX_STRICT_JSON_DEPTH {
                    return Err(serde::de::Error::custom(
                        "JSON nesting depth limit exceeded",
                    ));
                }
            }
            b'}' | b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    Ok(())
}

/// Stream-validate raw JSON text via `sovereign_proto::validate_no_duplicate_keys`, recursively
/// rejecting duplicate object keys at every nesting level plus trailing non-whitespace tokens.
pub fn validate_strict_json_str(text: &str) -> Result<(), serde_json::Error> {
    check_json_depth(text)?;
    validate_no_duplicate_keys(text).map_err(serde::de::Error::custom)
}

/// Validate raw UTF-8 JSON bytes for duplicate keys before any typed or dynamic deserialization.
pub fn validate_strict_json_bytes(raw: &[u8]) -> Result<(), serde_json::Error> {
    let text = std::str::from_utf8(raw).map_err(serde::de::Error::custom)?;
    validate_strict_json_str(text)
}

/// Parse JSON text strictly: recursively rejects duplicate keys before deserializing `T`.
pub fn parse_strict_json_str<T: DeserializeOwned>(text: &str) -> Result<T, serde_json::Error> {
    validate_strict_json_str(text)?;
    serde_json::from_str(text)
}

/// Parse UTF-8 JSON bytes strictly: recursively rejects duplicate keys before deserializing `T`.
pub fn parse_strict_json_bytes<T: DeserializeOwned>(raw: &[u8]) -> Result<T, serde_json::Error> {
    let text = std::str::from_utf8(raw).map_err(serde::de::Error::custom)?;
    parse_strict_json_str(text)
}
