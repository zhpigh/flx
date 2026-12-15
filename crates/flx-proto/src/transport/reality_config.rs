//! REALITY parameter validation, TLS ClientHello fingerprint profiles, and X25519/short_id codecs.

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use flx_core::OutboundError;
use serde::{Deserialize, Serialize};
use x25519_dalek::{PublicKey, StaticSecret};

use crate::addr::fill_random;
use crate::transport::RealityParams;

/// Supported TLS ClientHello browser fingerprint profiles (`chrome`/`safari`/`firefox`/`ios`/`random`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TlsFingerprint {
    Chrome,
    Safari,
    Firefox,
    Ios,
    Random,
}

impl TlsFingerprint {
    pub fn parse(raw: &str) -> Result<Self, OutboundError> {
        let norm = raw.trim().to_ascii_lowercase();
        match norm.as_str() {
            "" | "chrome" | "randomized" => Ok(Self::Chrome),
            "safari" => Ok(Self::Safari),
            "firefox" => Ok(Self::Firefox),
            "ios" => Ok(Self::Ios),
            "random" => Ok(Self::Random),
            other => Err(OutboundError::HandshakeFailed(format!(
                "unsupported TLS ClientHello fingerprint '{other}'"
            ))),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Chrome => "chrome",
            Self::Safari => "safari",
            Self::Firefox => "firefox",
            Self::Ios => "ios",
            Self::Random => "random",
        }
    }

    pub const fn wire_id(self) -> u8 {
        match self {
            Self::Chrome => 1,
            Self::Safari => 2,
            Self::Firefox => 3,
            Self::Ios => 4,
            Self::Random => 5,
        }
    }

    pub fn resolve_concrete(self) -> Result<Self, OutboundError> {
        if self != Self::Random {
            return Ok(self);
        }
        let mut b = [0u8; 1];
        fill_random(&mut b)?;
        Ok(match b[0] % 4 {
            0 => Self::Chrome,
            1 => Self::Safari,
            2 => Self::Firefox,
            _ => Self::Ios,
        })
    }

    pub fn profile(self) -> ClientHelloProfile {
        match self {
            Self::Chrome | Self::Random => ClientHelloProfile {
                fingerprint: self,
                grease: true,
                alpn: &["h2", "http/1.1"],
                cipher_suites: &[0x1301, 0x1302, 0x1303, 0xc02f, 0xc02b, 0xcca9, 0xcca8],
            },
            Self::Safari | Self::Ios => ClientHelloProfile {
                fingerprint: self,
                grease: true,
                alpn: &["h2", "http/1.1"],
                cipher_suites: &[0x1301, 0x1302, 0x1303, 0xc02c, 0xc02b, 0xcca9, 0xc030],
            },
            Self::Firefox => ClientHelloProfile {
                fingerprint: self,
                grease: false,
                alpn: &["h2", "http/1.1"],
                cipher_suites: &[0x1301, 0x1303, 0x1302, 0xc02b, 0xc02f, 0xcca9, 0xcca8],
            },
        }
    }
}

/// Browser-specific TLS 1.3 ClientHello fingerprint descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientHelloProfile {
    pub fingerprint: TlsFingerprint,
    pub grease: bool,
    pub alpn: &'static [&'static str],
    pub cipher_suites: &'static [u16],
}

/// Strictly validated REALITY client configuration (fail-closed on bad `pbk`/`sid`/`sni`/`fp`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedRealityConfig {
    pub public_key: [u8; 32],
    pub short_id: [u8; 8],
    pub short_id_len: usize,
    pub server_name: String,
    pub fingerprint: TlsFingerprint,
}

impl ValidatedRealityConfig {
    pub fn from_params(params: &RealityParams) -> Result<Self, OutboundError> {
        let public_key = decode_reality_pubkey(&params.public_key)?;
        let (short_id, short_id_len) = decode_reality_short_id(&params.short_id)?;
        let sni = params.server_name.trim();
        if sni.is_empty()
            || sni.len() > 253
            || sni
                .bytes()
                .any(|b| b <= 0x20 || b == 0x7f || b == b'/' || b == b'\\')
        {
            return Err(OutboundError::HandshakeFailed(
                "invalid REALITY server_name (SNI)".to_string(),
            ));
        }
        let fingerprint = TlsFingerprint::parse(&params.fingerprint)?;
        Ok(Self {
            public_key,
            short_id,
            short_id_len,
            server_name: sni.to_string(),
            fingerprint,
        })
    }
}

/// Generate a fresh X25519 REALITY keypair returning `(private_key, public_key, pbk_base64url)`.
pub fn generate_reality_keypair() -> Result<([u8; 32], [u8; 32], String), OutboundError> {
    let mut priv_bytes = [0u8; 32];
    fill_random(&mut priv_bytes)?;
    let secret = StaticSecret::from(priv_bytes);
    let public = PublicKey::from(&secret).to_bytes();
    Ok((priv_bytes, public, URL_SAFE_NO_PAD.encode(public)))
}

/// Decode a REALITY `pbk` (base64url/base64 -> 32 non-zero bytes).
pub fn decode_reality_pubkey(raw: &str) -> Result<[u8; 32], OutboundError> {
    let cleaned = raw.trim();
    if cleaned.is_empty() {
        return Err(OutboundError::HandshakeFailed(
            "missing REALITY public key (pbk)".to_string(),
        ));
    }
    let decoded = [&URL_SAFE_NO_PAD, &URL_SAFE, &STANDARD_NO_PAD, &STANDARD]
        .iter()
        .find_map(|eng| eng.decode(cleaned).ok())
        .ok_or_else(|| {
            OutboundError::HandshakeFailed("REALITY pbk is not valid base64/base64url".to_string())
        })?;
    if decoded.len() != 32 {
        return Err(OutboundError::HandshakeFailed(format!(
            "REALITY pbk must decode to 32 bytes, got {}",
            decoded.len()
        )));
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&decoded);
    if out.iter().all(|&b| b == 0) {
        return Err(OutboundError::HandshakeFailed(
            "REALITY pbk cannot be all-zero".to_string(),
        ));
    }
    Ok(out)
}

/// Decode a REALITY `sid` (even hex string of 0..=16 hex digits -> 0..=8 bytes, zero-padded to 8B).
pub fn decode_reality_short_id(raw: &str) -> Result<([u8; 8], usize), OutboundError> {
    let hex = raw.trim();
    if hex.len() > 16 || hex.len() % 2 != 0 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(OutboundError::HandshakeFailed(format!(
            "invalid REALITY short_id '{hex}' (expected 0..=16 even hex digits)"
        )));
    }
    let mut out = [0u8; 8];
    let byte_len = hex.len() / 2;
    for i in 0..byte_len {
        out[i] = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).map_err(|_| {
            OutboundError::HandshakeFailed("invalid hex in REALITY sid".to_string())
        })?;
    }
    Ok((out, byte_len))
}
