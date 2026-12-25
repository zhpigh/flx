//! One-time pairing URI protocol (`flx://pair?relay=<url>&token=<b64url>&pub=<hex>&exp=<unix>`).
//!
//! Domain-separated authentication (eliminates Pass-the-Hash hijacking):
//! - Display/audit fingerprint: `SHA-256("flx-pair-fingerprint:" || raw_token)` (safe to log/inspect)
//! - Client wire credential:    `SHA-256("flx-relay-wire-auth:" || raw_token)` (sent in handshake/header only)
//! - Server RAM verifier:       `SHA-256("flx-relay-verifier:" || wire_auth)` (stored & compared by relay)
//! - Routing tag:               `server_verifier[..8]`
//!
//! Neither `token_fingerprint` nor `server_verifier` can authenticate a relay session.

use flx_core::VecMap;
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
/// Safe display/audit fields use domain-separated `token_fingerprint` (cannot authenticate sessions).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreatedPairing {
    pub uri: String,
    pub relay_url: String,
    pub pubkey_hex: String,
    pub pubkey_fingerprint: String,
    pub token_fingerprint: [u8; 32],
    pub token_fingerprint_hex: String,
    #[serde(skip)]
    pub server_verifier: [u8; 32],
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
            .field("token_fingerprint_hex", &self.token_fingerprint_hex)
            .field("routing_tag_hex", &self.routing_tag_hex)
            .field("expires_at", &self.expires_at)
            .field("uri", &"<redacted>")
            .finish()
    }
}

/// Validated pairing URI metadata. Plaintext token is domain-hashed and discarded immediately.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedPairing {
    pub relay_url: String,
    pub pubkey_hex: String,
    pub pubkey_fingerprint: String,
    pub token_fingerprint: [u8; 32],
    pub token_fingerprint_hex: String,
    #[serde(skip)]
    pub server_verifier: [u8; 32],
    pub routing_tag: [u8; 8],
    pub routing_tag_hex: String,
    pub expires_at: u64,
}

/// Compute domain-separated SHA-256 hash.
fn domain_sha256(prefix: &[u8], data: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(prefix);
    h.update(data);
    h.finalize().into()
}

pub fn derive_pair_fingerprint(raw_token: &[u8]) -> [u8; 32] {
    domain_sha256(b"flx-pair-fingerprint:", raw_token)
}
pub fn derive_wire_auth(raw_token: &[u8]) -> [u8; 32] {
    domain_sha256(b"flx-relay-wire-auth:", raw_token)
}
pub fn derive_server_verifier(wire_auth: &[u8; 32]) -> [u8; 32] {
    domain_sha256(b"flx-relay-verifier:", wire_auth)
}
pub fn derive_routing_tag(server_verifier: &[u8; 32]) -> [u8; 8] {
    let mut tag = [0u8; 8];
    tag.copy_from_slice(&server_verifier[..8]);
    tag
}
pub fn derive_group_wire_auth(group_secret: &[u8]) -> [u8; 32] {
    domain_sha256(b"flx-relay-group-auth:", group_secret)
}
pub fn derive_group_verifier(group_wire_auth: &[u8; 32]) -> [u8; 32] {
    domain_sha256(b"flx-relay-group-verifier:", group_wire_auth)
}
pub fn derive_relay_credentials(raw_token: &[u8]) -> ([u8; 32], [u8; 32], [u8; 8]) {
    let wire_auth = derive_wire_auth(raw_token);
    let server_verifier = derive_server_verifier(&wire_auth);
    (
        wire_auth,
        server_verifier,
        derive_routing_tag(&server_verifier),
    )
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
    if !matches!(
        scheme,
        "https" | "wss" | "tls" | "tcp" | "ws" | "http" | "mqtts"
    ) || rest.is_empty()
        || rest.contains('#')
    {
        return Err(PairingError::InvalidRelayUrl);
    }
    let authority = rest.split(['/', '?']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return Err(PairingError::InvalidRelayUrl);
    }
    let host = if let Some(inner) = authority.strip_prefix('[') {
        let (v6, after) = inner.split_once(']').ok_or(PairingError::InvalidRelayUrl)?;
        if !after.is_empty() {
            let port_s = after
                .strip_prefix(':')
                .ok_or(PairingError::InvalidRelayUrl)?;
            validate_port(port_s)?;
        }
        v6
    } else if let Some((h, port_s)) = authority.rsplit_once(':') {
        validate_port(port_s)?;
        h
    } else {
        authority
    };
    if host.is_empty() {
        return Err(PairingError::InvalidRelayUrl);
    }
    Ok(())
}

fn validate_port(port_s: &str) -> Result<(), PairingError> {
    if port_s.parse::<u16>().ok().filter(|&p| p > 0).is_none() {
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
    let token_fingerprint = derive_pair_fingerprint(&raw_token);
    let (_, server_verifier, routing_tag) = derive_relay_credentials(&raw_token);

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
        token_fingerprint,
        token_fingerprint_hex: encode_hex(&token_fingerprint),
        server_verifier,
        routing_tag,
        routing_tag_hex: encode_hex(&routing_tag),
        expires_at,
        ttl_secs,
    })
}

/// Parse and strictly validate a `flx://pair?...` URI against `now_unix`.
/// Plaintext token is domain-hashed into display fingerprint & server verifier, then discarded.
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

    let (mut relay_raw, mut token_raw, mut pub_raw, mut exp_raw) = (None, None, None, None);
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').ok_or(PairingError::MalformedUri)?;
        if v.is_empty() {
            return Err(PairingError::MalformedUri);
        }
        match k {
            "relay" => set_once(&mut relay_raw, percent_decode(v)?, "relay")?,
            "token" => set_once(&mut token_raw, v, "token")?,
            "pub" => set_once(&mut pub_raw, v, "pub")?,
            "exp" => set_once(&mut exp_raw, v, "exp")?,
            _ => return Err(PairingError::MalformedUri),
        }
    }

    let relay_url = relay_raw.ok_or(PairingError::MissingParam("relay"))?;
    validate_relay_url(&relay_url)?;
    let raw_token = URL_SAFE_NO_PAD
        .decode(
            token_raw
                .ok_or(PairingError::MissingParam("token"))?
                .as_bytes(),
        )
        .map_err(|_| PairingError::InvalidToken)?;
    if !(MIN_PAIRING_TOKEN_BYTES..=MAX_PAIRING_TOKEN_BYTES).contains(&raw_token.len()) {
        return Err(PairingError::InvalidToken);
    }
    let token_fingerprint = derive_pair_fingerprint(&raw_token);
    let (_, server_verifier, routing_tag) = derive_relay_credentials(&raw_token);
    let pub_bytes = decode_hex(pub_raw.ok_or(PairingError::MissingParam("pub"))?)
        .filter(|b| b.len() == 32)
        .ok_or(PairingError::InvalidPublicKey)?;
    let expires_at = exp_raw
        .ok_or(PairingError::MissingParam("exp"))?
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
        pubkey_hex: encode_hex(&pub_bytes),
        pubkey_fingerprint: compute_pubkey_fingerprint(&pub_bytes),
        token_fingerprint,
        token_fingerprint_hex: encode_hex(&token_fingerprint),
        server_verifier,
        routing_tag,
        routing_tag_hex: encode_hex(&routing_tag),
        expires_at,
    })
}

fn set_once<T>(slot: &mut Option<T>, val: T, name: &'static str) -> Result<(), PairingError> {
    if slot.is_some() {
        return Err(PairingError::DuplicateParam(name));
    }
    *slot = Some(val);
    Ok(())
}

/// In-memory zero-plaintext token registry for relay servers.
/// Keys entries ONLY by `server_verifier = SHA-256("flx-relay-verifier:" || wire_auth)`.
#[derive(Debug, Default)]
pub struct RelayTokenRegistry {
    entries: VecMap<[u8; 32], PairingTokenRecord>,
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
            parsed.server_verifier,
            PairingTokenRecord {
                routing_tag: parsed.routing_tag,
                pubkey_fingerprint: parsed.pubkey_fingerprint.clone(),
                expires_at: parsed.expires_at,
            },
        );
    }

    /// Verify a client-presented `wire_auth` by hashing to `server_verifier` and consuming once.
    pub fn consume_wire_auth(
        &mut self,
        wire_auth: &[u8; 32],
        now_unix: u64,
    ) -> Option<PairingTokenRecord> {
        let verifier = derive_server_verifier(wire_auth);
        let rec = self.entries.remove(&verifier)?;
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
