//! Permanent pairing code formatting, short-code derivation (`FLX-XXXX-XXXX`), and parsing.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use crate::identity::{compute_pubkey_fingerprint, decode_hex, encode_hex, hex_val};
use crate::pairing::{
    MAX_PAIRING_TOKEN_BYTES, MIN_PAIRING_TOKEN_BYTES, PairingError, derive_pair_fingerprint,
    derive_relay_credentials, validate_relay_url,
};
use crate::sovereign::types::ParsedPermanentCode;

const SHORT_CODE_ALPHABET: &[u8; 32] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
const MAX_PERM_URI_LEN: usize = 2048;

/// Derive a deterministic, human-readable `FLX-XXXX-XXXX` short code bound to `(pubkey, pair_token)`.
pub fn derive_short_code(pubkey_bytes: &[u8], pair_token: &[u8; 32]) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"flx-permanent-short-code-v1:");
    hasher.update(pubkey_bytes);
    hasher.update(pair_token);
    let digest = hasher.finalize();
    let bytes = digest.as_bytes();
    let mut chars = [b'2'; 8];
    for i in 0..8 {
        chars[i] = SHORT_CODE_ALPHABET[(bytes[i] as usize) % SHORT_CODE_ALPHABET.len()];
    }
    let left = std::str::from_utf8(&chars[..4]).unwrap_or("2222");
    let right = std::str::from_utf8(&chars[4..8]).unwrap_or("2222");
    format!("FLX-{left}-{right}")
}

/// Validate and canonicalize a `FLX-XXXX-XXXX` short code (case-insensitive, rejects lookalike chars).
pub fn normalize_short_code(raw: &str) -> Option<String> {
    let trimmed = raw.trim().to_ascii_uppercase();
    let rest = trimmed.strip_prefix("FLX-")?;
    let (left, right) = rest.split_once('-')?;
    if left.len() != 4 || right.len() != 4 {
        return None;
    }
    if !left
        .bytes()
        .chain(right.bytes())
        .all(|b| SHORT_CODE_ALPHABET.contains(&b))
    {
        return None;
    }
    Some(format!("FLX-{left}-{right}"))
}

/// Format permanent pairing URI (`flx://pair?...&exp=0&perm=1&code=FLX-XXXX-XXXX`) or QR payload.
pub fn format_permanent_uri(
    prefix: &str,
    relay_url: &str,
    pair_token: &[u8; 32],
    pubkey_hex: &str,
    short_code: &str,
) -> String {
    let enc_relay = percent_encode_val(relay_url);
    let tok_b64 = URL_SAFE_NO_PAD.encode(pair_token);
    format!(
        "{prefix}?relay={enc_relay}&token={tok_b64}&pub={pubkey_hex}&exp=0&perm=1&code={short_code}"
    )
}

/// Parse any of the 3 equivalent permanent pairing forms: `FLX-XXXX-XXXX`, `flx://pair?...`, or `flx://pair/qr?...`.
pub fn parse_permanent_code(input: &str) -> Result<ParsedPermanentCode, PairingError> {
    let trimmed = input.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_PERM_URI_LEN
        || trimmed.bytes().any(|b| b <= 0x20 || b == 0x7F)
    {
        return Err(PairingError::MalformedUri);
    }
    if let Some(code) = normalize_short_code(trimmed) {
        return Ok(ParsedPermanentCode::ShortCode(code));
    }
    let (kind, query) = if let Some(q) = trimmed.strip_prefix("flx://pair/qr?") {
        ("qr_payload", q)
    } else if let Some(q) = trimmed.strip_prefix("flx://pair?") {
        ("pair_link", q)
    } else {
        return Err(PairingError::InvalidScheme);
    };
    if query.is_empty() || query.contains('#') {
        return Err(PairingError::MalformedUri);
    }

    let (mut relay_raw, mut token_raw, mut pub_raw, mut exp_raw, mut perm_raw, mut code_raw) =
        (None, None, None, None, None, None);
    for kv in query.split('&') {
        let (k, v) = kv.split_once('=').ok_or(PairingError::MalformedUri)?;
        if v.is_empty() {
            return Err(PairingError::MalformedUri);
        }
        match k {
            "relay" => set_once(&mut relay_raw, percent_decode_val(v)?, "relay")?,
            "token" => set_once(&mut token_raw, v, "token")?,
            "pub" => set_once(&mut pub_raw, v, "pub")?,
            "exp" => set_once(&mut exp_raw, v, "exp")?,
            "perm" => set_once(&mut perm_raw, v, "perm")?,
            "code" => set_once(&mut code_raw, v, "code")?,
            _ => return Err(PairingError::MalformedUri),
        }
    }
    if perm_raw != Some("1") || exp_raw != Some("0") {
        return Err(PairingError::InvalidExpiry);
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
    let pub_bytes = decode_hex(pub_raw.ok_or(PairingError::MissingParam("pub"))?)
        .filter(|b| b.len() == 32)
        .ok_or(PairingError::InvalidPublicKey)?;
    let short_code = match code_raw {
        Some(c) => Some(normalize_short_code(c).ok_or(PairingError::MalformedUri)?),
        None => None,
    };
    let tok_fp = derive_pair_fingerprint(&raw_token);
    let (_, _, routing_tag) = derive_relay_credentials(&raw_token);
    Ok(ParsedPermanentCode::Uri {
        kind,
        relay_url,
        pubkey_hex: encode_hex(&pub_bytes),
        pubkey_fingerprint: compute_pubkey_fingerprint(&pub_bytes),
        raw_token,
        short_code,
        token_fingerprint_hex: encode_hex(&tok_fp),
        routing_tag_hex: encode_hex(&routing_tag),
    })
}

fn set_once<T>(slot: &mut Option<T>, val: T, name: &'static str) -> Result<(), PairingError> {
    if slot.is_some() {
        return Err(PairingError::DuplicateParam(name));
    }
    *slot = Some(val);
    Ok(())
}

fn percent_encode_val(input: &str) -> String {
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

fn percent_decode_val(input: &str) -> Result<String, PairingError> {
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
