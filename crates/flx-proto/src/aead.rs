use std::io::{Error, ErrorKind};

use md5::{Digest, Md5};
use ring::aead::{self, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::hkdf;

pub use crate::aead_stream::AeadChunkStream;

pub const AEAD_TAG_LEN: usize = 16;
pub const MAX_CHUNK_PAYLOAD: usize = 0x3FFF;

/// Supported AEAD algorithms across Shadowsocks, SS2022, and VMess.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AeadCipher {
    Aes128Gcm,
    Aes256Gcm,
    ChaCha20Poly1305,
}

impl AeadCipher {
    pub const fn key_len(self) -> usize {
        match self {
            Self::Aes128Gcm => 16,
            Self::Aes256Gcm | Self::ChaCha20Poly1305 => 32,
        }
    }

    pub const fn salt_len(self) -> usize {
        self.key_len()
    }

    pub fn ring_alg(self) -> &'static aead::Algorithm {
        match self {
            Self::Aes128Gcm => &aead::AES_128_GCM,
            Self::Aes256Gcm => &aead::AES_256_GCM,
            Self::ChaCha20Poly1305 => &aead::CHACHA20_POLY1305,
        }
    }

    pub fn parse_ss(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "aes-128-gcm" => Some(Self::Aes128Gcm),
            "aes-256-gcm" => Some(Self::Aes256Gcm),
            "chacha20-ietf-poly1305" | "chacha20-poly1305" => Some(Self::ChaCha20Poly1305),
            _ => None,
        }
    }

    pub fn seal_in_place(
        &self,
        key_bytes: &[u8],
        nonce: [u8; 12],
        buf: &mut Vec<u8>,
    ) -> Result<(), Error> {
        let unbound = UnboundKey::new(self.ring_alg(), key_bytes)
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "invalid AEAD key length"))?;
        let key = LessSafeKey::new(unbound);
        key.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::empty(), buf)
            .map_err(|_| Error::other("AEAD seal failed"))
    }

    pub fn open_in_place<'a>(
        &self,
        key_bytes: &[u8],
        nonce: [u8; 12],
        buf: &'a mut [u8],
    ) -> Result<&'a [u8], Error> {
        let unbound = UnboundKey::new(self.ring_alg(), key_bytes)
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "invalid AEAD key length"))?;
        let key = LessSafeKey::new(unbound);
        key.open_in_place(Nonce::assume_unique_for_key(nonce), Aad::empty(), buf)
            .map(|slice| &*slice)
            .map_err(|_| Error::new(ErrorKind::InvalidData, "AEAD authentication failed"))
    }
}

/// Increment a 96-bit little-endian AEAD nonce counter.
/// Fails closed with `InvalidData` on 96-bit overflow rather than wrapping back to zero (P1-2).
pub fn increment_nonce_le(nonce: &mut [u8; 12]) -> Result<(), Error> {
    for b in nonce.iter_mut() {
        let (next, overflow) = b.overflowing_add(1);
        *b = next;
        if !overflow {
            return Ok(());
        }
    }
    *nonce = [0xFF; 12];
    Err(Error::new(
        ErrorKind::InvalidData,
        "AEAD 96-bit nonce counter exhausted (refusing wraparound)",
    ))
}

/// Legacy OpenSSL `EVP_BytesToKey` (MD5) password-to-key derivation for Shadowsocks AEAD.
pub fn evp_bytes_to_key(password: &[u8], key_len: usize) -> Vec<u8> {
    let mut key = Vec::with_capacity(key_len + 16);
    let mut prev: Vec<u8> = Vec::new();
    while key.len() < key_len {
        let mut hasher = Md5::new();
        hasher.update(&prev);
        hasher.update(password);
        let digest = hasher.finalize();
        prev = digest.to_vec();
        key.extend_from_slice(&prev);
    }
    key.truncate(key_len);
    key
}

/// HKDF-SHA1 session subkey derivation (`info = b"ss-subkey"`) for Shadowsocks AEAD.
pub fn hkdf_sha1_subkey(master_key: &[u8], salt: &[u8], key_len: usize) -> Result<Vec<u8>, Error> {
    struct Len(usize);
    impl hkdf::KeyType for Len {
        fn len(&self) -> usize {
            self.0
        }
    }
    let s = hkdf::Salt::new(hkdf::HKDF_SHA1_FOR_LEGACY_USE_ONLY, salt);
    let prk = s.extract(master_key);
    let okm = prk
        .expand(&[b"ss-subkey"], Len(key_len))
        .map_err(|_| Error::other("hkdf expand failed"))?;
    let mut out = vec![0u8; key_len];
    okm.fill(&mut out)
        .map_err(|_| Error::other("hkdf fill failed"))?;
    Ok(out)
}
