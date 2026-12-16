//! RSI #21 strict raw-byte JSON duplicate-key validator & identifier slug guard.
//!
//! Defeats JSON duplicate-key smuggling (`{"a": 1, "a": 2}`, nested objects, and objects
//! inside arrays) directly on raw UTF-8 byte slices BEFORE any `serde_json::Value` or DTO
//! deserialization can silently drop earlier keys.

use std::collections::BTreeSet;
use std::fmt;

use serde::de::{
    self, DeserializeOwned, DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor,
};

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

struct StrictNoDupSeed(usize);

impl<'de> DeserializeSeed<'de> for StrictNoDupSeed {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<(), D::Error> {
        struct StrictNoDupVisitor(usize);

        impl<'de> Visitor<'de> for StrictNoDupVisitor {
            type Value = ();

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("valid JSON with no duplicate object keys at any depth")
            }

            fn visit_bool<E: de::Error>(self, _: bool) -> Result<(), E> {
                Ok(())
            }

            fn visit_i64<E: de::Error>(self, _: i64) -> Result<(), E> {
                Ok(())
            }

            fn visit_u64<E: de::Error>(self, _: u64) -> Result<(), E> {
                Ok(())
            }

            fn visit_f64<E: de::Error>(self, _: f64) -> Result<(), E> {
                Ok(())
            }

            fn visit_str<E: de::Error>(self, _: &str) -> Result<(), E> {
                Ok(())
            }

            fn visit_string<E: de::Error>(self, _: String) -> Result<(), E> {
                Ok(())
            }

            fn visit_none<E: de::Error>(self) -> Result<(), E> {
                Ok(())
            }

            fn visit_unit<E: de::Error>(self) -> Result<(), E> {
                Ok(())
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
                if self.0 >= MAX_STRICT_JSON_DEPTH {
                    return Err(de::Error::custom("JSON nesting depth limit exceeded"));
                }
                while seq
                    .next_element_seed(StrictNoDupSeed(self.0 + 1))?
                    .is_some()
                {}
                Ok(())
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
                if self.0 >= MAX_STRICT_JSON_DEPTH {
                    return Err(de::Error::custom("JSON nesting depth limit exceeded"));
                }
                let mut seen = BTreeSet::new();
                while let Some(key) = map.next_key::<String>()? {
                    if !seen.insert(key.clone()) {
                        return Err(de::Error::custom(format!("duplicate JSON key `{key}`")));
                    }
                    map.next_value_seed(StrictNoDupSeed(self.0 + 1))?;
                }
                Ok(())
            }
        }

        deserializer.deserialize_any(StrictNoDupVisitor(self.0))
    }
}

/// Stream-validate raw JSON text, recursively rejecting duplicate object keys at every nesting
/// level (including nested objects and objects inside arrays) plus trailing non-whitespace tokens.
pub fn validate_strict_json_str(text: &str) -> Result<(), serde_json::Error> {
    let mut de = serde_json::Deserializer::from_str(text);
    StrictNoDupSeed(0).deserialize(&mut de)?;
    de.end()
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
