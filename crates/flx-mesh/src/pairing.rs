//! One-time pairing URI protocol (`flx://pair?relay=<url>&token=<b64url>&pub=<hex>&exp=<unix>`).
//!
//! Security invariants:
//! - Strict validation of scheme, relay URL (CRLF/whitespace/control rejection), token entropy
//!   (>= 128 bits), 32-byte Ed25519 public key hex, and expiration timestamp.
//! - Server memory (`RelayTokenRegistry`) and `ParsedPairing` store ONLY `SHA-256(routing_token)`
//!   and NEVER retain plaintext routing tokens or write message payloads to disk.

use std::collections::HashMap;
use std::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::identity::{PeerIdentity, compute_pubkey_fingerprint, decode_hex, encode_hex, hex_val};

pub const MIN_PAIRING_TOKEN_BYTES: usize = 16;
pub const DEFAULT_PAIRING_TOKEN_BYTES: usize = 32;
pub const MAX_PAIRING_TOKEN_BYTES: usize = 64;
pub const MAX_PAIRING_TTL_SECS: u64 = 86_400;
const MAX_PAIRING_URI_LEN: usize = 2048;
const MAX_RELAY_URL_LEN: usize = 512;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum PairingError {
    #[error("pairing URI must start with flx://pair?")]
    InvalidScheme,
    #[error("pairing URI exceeds maximum length or contains forbidden characters")]
    MalformedUri,
    #[error("missing required pairing parameter: {0}")]
    MissingParam(&'static str),
    #[error("duplicate pairing parameter: {0}")]
    DuplicateParam(&'static str),
    #[error("invalid relay URL in pairing URI")]
    InvalidRelayUrl,
    #[error("invalid or low-entropy pairing token")]
    InvalidToken,
    #[error("invalid Ed25519 public key hex in pairing URI")]
    InvalidPublicKey,
    #[error("invalid pairing TTL or expiration timestamp")]
    InvalidExpiry,
    #[error("pairing URI expired at {exp} (now={now})")]
    Expired { exp: u64, now: u64 },
    #[error("OS CSPRNG failure")]
    Csprng,
}

/// Output of creating a one-time pairing URI.
/// The URI carries the one-time token for QR/clipboard transfer; all server-side / audit
/// metadata uses only `token_hash` (`SHA-256(raw_token)`).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreatedPairing {
    pub uri: String,
    pub relay_url: String,
    pub pubkey_hex: String,
    pub pubkey_fingerprint: String,
    pub token_hash: [u8; 32],
    pub token_hash_hex: String,
    pub routing_tag: [u8; 8],
    pub routing_tag_hex: String,
    pub expires_at: u64,
    pub ttl_secs: u64,
}

impl fmt::Debug for CreatedPairing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CreatedPairing")
            .field("relay_url", &self.relay_url)
            .field("pubkey_fingerprint", &self.pubkey_fingerprint)
            .field("token_hash_hex", &self.token_hash_hex)
            .field("routing_tag_hex", &self.routing_tag_hex)
            .field("expires_at", &self.expires_at)
            .field("uri", &"<redacted>")
            .finish()
    }
}

/// Validated pairing URI metadata. Plaintext routing token is hashed immediately and discarded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedPairing {
    pub relay_url: String,
    pub pubkey_hex: String,
    pub pubkey_fingerprint: String,
    pub token_hash: [u8; 32],
    pub token_hash_hex: String,
    pub routing_tag: [u8; 8],
    pub routing_tag_hex: String,
    pub expires_at: u64,
}

/// Compute `SHA-256(raw_token)` and its 8-byte routing tag prefix.
pub fn hash_routing_token(raw_token: &[u8]) -> ([u8; 32], [u8; 8]) {
    let digest = Sha256::digest(raw_token);
    let mut hash = [0u8; 32];
    hash.copy_from_slice(&digest);
    let mut tag = [0u8; 8];
    tag.copy_from_slice(&hash[..8]);
    (hash, tag)
}

/// Validate a relay endpoint URL (allowed schemes, non-empty host, zero CRLF/control chars).
pub fn validate_relay_url(raw: &str) -> Result<(), PairingError> {
    if raw.is_empty()
        || raw.len() > MAX_RELAY_URL_LEN
        || raw.bytes().any(|b| b <= 0x20 || b == 0x7F)
    {
        return Err(PairingError::InvalidRelayUrl);
    }
    let Some((scheme, rest)) = raw.split_once("://") else {
        return Err(PairingError::InvalidRelayUrl);
    };
    if !matches!(scheme, "https" | "wss" | "tls" | "tcp" | "ws" | "http") {
        return Err(PairingError::InvalidRelayUrl);
    }
    if rest.is_empty() || rest.contains('#') {
        return Err(PairingError::InvalidRelayUrl);
    }
    let authority = rest.split(['/', '?']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(PairingError::InvalidRelayUrl);
    }
    let host = if let Some(inner) = authority.strip_prefix('[') {
        let Some((v6, after)) = inner.split_once(']') else {
            return Err(PairingError::InvalidRelayUrl);
        };
        if !after.is_empty() {
            let Some(port_s) = after.strip_prefix(':') else {
                return Err(PairingError::InvalidRelayUrl);
            };
            if port_s.parse::<u16>().ok().filter(|&p| p > 0).is_none() {
                return Err(PairingError::InvalidRelayUrl);
            }
        }
        v6
    } else if let Some((h, port_s)) = authority.rsplit_once(':') {
        if port_s.parse::<u16>().ok().filter(|&p| p > 0).is_none() {
            return Err(PairingError::InvalidRelayUrl);
        }
        h
    } else {
        authority
    };
    if host.is_empty() {
        return Err(PairingError::InvalidRelayUrl);
    }
    Ok(())
}

/// Create a one-time `flx://pair?...` URI bound to `relay_url` and `identity`.
pub fn create_pairing_uri(
    relay_url: &str,
    identity: &PeerIdentity,
    ttl_secs: u64,
    now_unix: u64,
) -> Result<CreatedPairing, PairingError> {
    validate_relay_url(relay_url)?;
    if ttl_secs == 0 || ttl_secs > MAX_PAIRING_TTL_SECS {
        return Err(PairingError::InvalidExpiry);
    }
    let expires_at = now_unix
        .checked_add(ttl_secs)
        .ok_or(PairingError::InvalidExpiry)?;

    let mut raw_token = [0u8; DEFAULT_PAIRING_TOKEN_BYTES];
    getrandom::fill(&mut raw_token).map_err(|_| PairingError::Csprng)?;
    let token_b64 = URL_SAFE_NO_PAD.encode(raw_token);
    let (token_hash, routing_tag) = hash_routing_token(&raw_token);
    let token_hash_hex = encode_hex(&token_hash);
    let routing_tag_hex = encode_hex(&routing_tag);

    let encoded_relay = percent_encode_query_value(relay_url);
    let pubkey_hex = identity.pubkey_hex().to_string();
    let uri = format!(
        "flx://pair?relay={encoded_relay}&token={token_b64}&pub={pubkey_hex}&exp={expires_at}"
    );
    Ok(CreatedPairing {
        uri,
        relay_url: relay_url.to_string(),
        pubkey_hex,
        pubkey_fingerprint: identity.pubkey_fingerprint().to_string(),
        token_hash,
        token_hash_hex,
        routing_tag,
        routing_tag_hex,
        expires_at,
        ttl_secs,
    })
}

/// Parse and strictly validate a `flx://pair?...` URI against `now_unix`.
/// Plaintext token is decoded solely to verify entropy and derive `SHA-256(raw_token)`, then dropped.
pub fn parse_pairing_uri(uri: &str, now_unix: u64) -> Result<ParsedPairing, PairingError> {
    if uri.len() > MAX_PAIRING_URI_LEN || uri.bytes().any(|b| b <= 0x20 || b == 0x7F) {
        return Err(PairingError::MalformedUri);
    }
    let query = uri
        .strip_prefix("flx://pair?")
        .ok_or(PairingError::InvalidScheme)?;
    if query.is_empty() || query.contains('#') {
        return Err(PairingError::MalformedUri);
    }

    let mut relay_raw: Option<String> = None;
    let mut token_raw: Option<&str> = None;
    let mut pub_raw: Option<&str> = None;
    let mut exp_raw: Option<&str> = None;

    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            return Err(PairingError::MalformedUri);
        };
        if v.is_empty() {
            return Err(PairingError::MalformedUri);
        }
        match k {
            "relay" => {
                if relay_raw.is_some() {
                    return Err(PairingError::DuplicateParam("relay"));
                }
                relay_raw = Some(percent_decode(v)?);
            }
            "token" => {
                if token_raw.is_some() {
                    return Err(PairingError::DuplicateParam("token"));
                }
                token_raw = Some(v);
            }
            "pub" => {
                if pub_raw.is_some() {
                    return Err(PairingError::DuplicateParam("pub"));
                }
                pub_raw = Some(v);
            }
            "exp" => {
                if exp_raw.is_some() {
                    return Err(PairingError::DuplicateParam("exp"));
                }
                exp_raw = Some(v);
            }
            _ => return Err(PairingError::MalformedUri),
        }
    }

    let relay_url = relay_raw.ok_or(PairingError::MissingParam("relay"))?;
    validate_relay_url(&relay_url)?;

    let token_b64 = token_raw.ok_or(PairingError::MissingParam("token"))?;
    let raw_token = URL_SAFE_NO_PAD
        .decode(token_b64.as_bytes())
        .map_err(|_| PairingError::InvalidToken)?;
    if !(MIN_PAIRING_TOKEN_BYTES..=MAX_PAIRING_TOKEN_BYTES).contains(&raw_token.len()) {
        return Err(PairingError::InvalidToken);
    }
    let (token_hash, routing_tag) = hash_routing_token(&raw_token);

    let pub_hex_in = pub_raw.ok_or(PairingError::MissingParam("pub"))?;
    let pub_bytes = decode_hex(pub_hex_in).ok_or(PairingError::InvalidPublicKey)?;
    if pub_bytes.len() != 32 {
        return Err(PairingError::InvalidPublicKey);
    }
    let pubkey_hex = encode_hex(&pub_bytes);
    let pubkey_fingerprint = compute_pubkey_fingerprint(&pub_bytes);

    let exp_str = exp_raw.ok_or(PairingError::MissingParam("exp"))?;
    let expires_at = exp_str
        .parse::<u64>()
        .map_err(|_| PairingError::InvalidExpiry)?;
    if expires_at <= now_unix {
        return Err(PairingError::Expired {
            exp: expires_at,
            now: now_unix,
        });
    }

    Ok(ParsedPairing {
        relay_url,
        pubkey_hex,
        pubkey_fingerprint,
        token_hash,
        token_hash_hex: encode_hex(&token_hash),
        routing_tag,
        routing_tag_hex: encode_hex(&routing_tag),
        expires_at,
    })
}

/// In-memory zero-plaintext token registry for relay servers.
/// Stores ONLY `SHA-256(routing_token)` hashes and expiry metadata; never persists messages.
#[derive(Debug, Default)]
pub struct RelayTokenRegistry {
    entries: HashMap<[u8; 32], PairingTokenRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairingTokenRecord {
    pub routing_tag: [u8; 8],
    pub pubkey_fingerprint: String,
    pub expires_at: u64,
}

impl RelayTokenRegistry {
    pub fn register(&mut self, parsed: &ParsedPairing) {
        self.entries.insert(
            parsed.token_hash,
            PairingTokenRecord {
                routing_tag: parsed.routing_tag,
                pubkey_fingerprint: parsed.pubkey_fingerprint.clone(),
                expires_at: parsed.expires_at,
            },
        );
    }

    /// Authorize and consume a one-time pairing hash (returns `None` if unknown or expired).
    pub fn consume(&mut self, token_hash: &[u8; 32], now_unix: u64) -> Option<PairingTokenRecord> {
        let rec = self.entries.remove(token_hash)?;
        (rec.expires_at > now_unix).then_some(rec)
    }

    pub fn prune_expired(&mut self, now_unix: u64) -> usize {
        let before = self.entries.len();
        self.entries.retain(|_, r| r.expires_at > now_unix);
        before - self.entries.len()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

fn percent_encode_query_value(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len() + 16);
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

fn percent_decode(input: &str) -> Result<String, PairingError> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err(PairingError::MalformedUri);
            }
            let hi = hex_val(bytes[i + 1]).ok_or(PairingError::MalformedUri)?;
            let lo = hex_val(bytes[i + 2]).ok_or(PairingError::MalformedUri)?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| PairingError::MalformedUri)
}
