//! Compact authenticated binary wire codec & deterministic 6-digit SAS for LAN nearby discovery.

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};

use crate::identity::{compute_pubkey_fingerprint, decode_hex};
use crate::transfer::path_guard::is_forbidden_bidi_or_format;

/// Compact wire magic prefix (`FLXN1`).
pub const NEARBY_BEACON_MAGIC: &[u8] = b"FLXN1";
/// Maximum accepted UDP beacon datagram size in bytes.
pub const MAX_NEARBY_BEACON_BYTES: usize = 384;
const NEARBY_BEACON_KEY_DOMAIN: &[u8] = b"flx-lan-nearby-beacon-v1:";
const NEARBY_SAS_DOMAIN: &[u8] = b"flx-pair-sas-v1:";
const NEARBY_AAD: &[u8] = b"flx-nearby-v1";
const NONCE_LEN: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NearbyError {
    InvalidPublicKey,
    InvalidBeacon(String),
    Io(String),
}

impl fmt::Display for NearbyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPublicKey => f.write_str("invalid public key hex"),
            Self::InvalidBeacon(s) | Self::Io(s) => f.write_str(s),
        }
    }
}

impl std::error::Error for NearbyError {}

/// Local identity metadata advertised in LAN nearby discovery beacons (zero secrets).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalNearbyIdentity {
    pub node_id: String,
    pub device_name: String,
    pub os_type: String,
    pub pubkey_hex: String,
    pub pubkey_fingerprint: String,
    pub listen_port: u16,
}

pub(crate) struct DecodedBeacon {
    pub ident: LocalNearbyIdentity,
    pub reply_wanted: bool,
}

/// Deterministic symmetric 6-digit SAS code (`NNN NNN`) derived from two public keys.
pub fn derive_sas_code(pub_a: &[u8], pub_b: &[u8]) -> String {
    let (lo, hi) = if pub_a <= pub_b {
        (pub_a, pub_b)
    } else {
        (pub_b, pub_a)
    };
    let mut hasher = blake3::Hasher::new();
    hasher.update(NEARBY_SAS_DOMAIN);
    hasher.update(&(lo.len() as u32).to_be_bytes());
    hasher.update(lo);
    hasher.update(&(hi.len() as u32).to_be_bytes());
    hasher.update(hi);
    let b = *hasher.finalize().as_bytes();
    let mut num = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) % 1_000_000;
    let mut out = [b' '; 7];
    for idx in [6usize, 5, 4, 2, 1, 0] {
        out[idx] = b'0' + (num % 10) as u8;
        num /= 10;
    }
    String::from_utf8(out.to_vec()).unwrap_or_default()
}

/// Derive a deterministic 6-digit SAS code from two 32-byte hex-encoded pubkeys.
pub fn derive_sas_code_hex(pub_a_hex: &str, pub_b_hex: &str) -> Result<String, NearbyError> {
    let a = decode_hex(pub_a_hex.trim())
        .filter(|v| v.len() == 32)
        .ok_or(NearbyError::InvalidPublicKey)?;
    let b = decode_hex(pub_b_hex.trim())
        .filter(|v| v.len() == 32)
        .ok_or(NearbyError::InvalidPublicKey)?;
    Ok(derive_sas_code(&a, &b))
}

/// Canonical OS identifier for the current compile target.
pub const fn current_nearby_os_type() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "ios") {
        "ios"
    } else if cfg!(target_os = "android") {
        "android"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "linux"
    }
}

fn beacon_aead_key() -> LessSafeKey {
    let key_bytes = blake3::hash(NEARBY_BEACON_KEY_DOMAIN);
    let unbound = UnboundKey::new(&CHACHA20_POLY1305, key_bytes.as_bytes())
        .expect("32-byte ChaCha20-Poly1305 key");
    LessSafeKey::new(unbound)
}

fn push_str(buf: &mut Vec<u8>, s: &str, max_chars: usize) {
    let truncated: String = s.chars().take(max_chars).collect();
    let bytes = truncated.as_bytes();
    let len = bytes.len().min(u8::MAX as usize);
    buf.push(len as u8);
    buf.extend_from_slice(&bytes[..len]);
}

fn read_str(src: &[u8], pos: &mut usize, max_len: usize) -> Result<String, NearbyError> {
    let len = *src
        .get(*pos)
        .ok_or_else(|| NearbyError::InvalidBeacon("eof".into()))? as usize;
    *pos += 1;
    let end = *pos + len;
    let slice = src
        .get(*pos..end)
        .ok_or_else(|| NearbyError::InvalidBeacon("eof".into()))?;
    *pos = end;
    let s = std::str::from_utf8(slice).map_err(|_| NearbyError::InvalidBeacon("utf8".into()))?;
    if s.is_empty()
        || s.len() > max_len
        || s.chars()
            .any(|c| c.is_control() || is_forbidden_bidi_or_format(c))
    {
        return Err(NearbyError::InvalidBeacon("bad label".into()));
    }
    Ok(s.to_string())
}

/// Encrypt and authenticate a compact binary LAN discovery beacon (`<= MAX_NEARBY_BEACON_BYTES`).
pub fn seal_nearby_beacon(
    ident: &LocalNearbyIdentity,
    reply_wanted: bool,
) -> Result<Vec<u8>, NearbyError> {
    let pub_bytes = decode_hex(&ident.pubkey_hex)
        .filter(|b| b.len() == 32)
        .ok_or(NearbyError::InvalidPublicKey)?;
    let mut buf = Vec::with_capacity(160);
    push_str(&mut buf, &ident.node_id, 96);
    push_str(&mut buf, &ident.device_name, 48);
    push_str(&mut buf, &ident.os_type, 16);
    buf.extend_from_slice(&pub_bytes);
    buf.extend_from_slice(&ident.listen_port.to_be_bytes());
    buf.push(u8::from(reply_wanted));
    buf.extend_from_slice(&now_unix_ms().to_be_bytes());

    let mut nonce_bytes = [0u8; NONCE_LEN];
    getrandom::fill(&mut nonce_bytes).map_err(|_| NearbyError::InvalidBeacon("csprng".into()))?;
    beacon_aead_key()
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce_bytes),
            Aad::from(NEARBY_AAD),
            &mut buf,
        )
        .map_err(|_| NearbyError::InvalidBeacon("aead".into()))?;

    let mut out = Vec::with_capacity(NEARBY_BEACON_MAGIC.len() + NONCE_LEN + buf.len());
    out.extend_from_slice(NEARBY_BEACON_MAGIC);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&buf);
    if out.len() > MAX_NEARBY_BEACON_BYTES {
        return Err(NearbyError::InvalidBeacon("oversize".into()));
    }
    Ok(out)
}

pub(crate) fn open_nearby_beacon(datagram: &[u8]) -> Result<DecodedBeacon, NearbyError> {
    let header_len = NEARBY_BEACON_MAGIC.len() + NONCE_LEN;
    if datagram.len() <= header_len
        || datagram.len() > MAX_NEARBY_BEACON_BYTES
        || !datagram.starts_with(NEARBY_BEACON_MAGIC)
    {
        return Err(NearbyError::InvalidBeacon("header".into()));
    }
    let mut nonce_bytes = [0u8; NONCE_LEN];
    nonce_bytes.copy_from_slice(&datagram[NEARBY_BEACON_MAGIC.len()..header_len]);
    let mut ct = datagram[header_len..].to_vec();
    let pt = beacon_aead_key()
        .open_in_place(
            Nonce::assume_unique_for_key(nonce_bytes),
            Aad::from(NEARBY_AAD),
            &mut ct,
        )
        .map_err(|_| NearbyError::InvalidBeacon("auth".into()))?;

    let mut pos = 0usize;
    let node_id = read_str(pt, &mut pos, 96)?;
    let device_name = read_str(pt, &mut pos, 64)?;
    let os_type = read_str(pt, &mut pos, 24)?;
    let pub_slice = pt
        .get(pos..pos + 32)
        .ok_or_else(|| NearbyError::InvalidBeacon("pub".into()))?;
    pos += 32;
    let port_slice = pt
        .get(pos..pos + 2)
        .ok_or_else(|| NearbyError::InvalidBeacon("port".into()))?;
    pos += 2;
    let reply_wanted = *pt
        .get(pos)
        .ok_or_else(|| NearbyError::InvalidBeacon("flags".into()))?
        != 0;
    let listen_port = u16::from_be_bytes([port_slice[0], port_slice[1]]);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut hex_bytes = Vec::with_capacity(64);
    for &b in pub_slice {
        hex_bytes.push(HEX[(b >> 4) as usize]);
        hex_bytes.push(HEX[(b & 0x0f) as usize]);
    }
    let pubkey_hex = String::from_utf8(hex_bytes).unwrap_or_default();
    let pubkey_fingerprint = compute_pubkey_fingerprint(pub_slice);
    Ok(DecodedBeacon {
        ident: LocalNearbyIdentity {
            node_id,
            device_name,
            os_type,
            pubkey_hex,
            pubkey_fingerprint,
            listen_port,
        },
        reply_wanted,
    })
}

pub(crate) fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
