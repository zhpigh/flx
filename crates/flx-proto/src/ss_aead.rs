//! Shadowsocks AEAD (`aes-256-gcm`, `aes-128-gcm`, `chacha20-ietf-poly1305`) data-plane module.
//!
//! Re-exports the Apache-2.0 clean-room `EVP_BytesToKey` + `HKDF-SHA1("ss-subkey")` + chunked
//! AEAD stream client/server adapters backed by `ring::aead` (zero GPL dependencies).

pub use crate::aead::{
    AEAD_TAG_LEN, AeadChunkStream, AeadCipher, MAX_CHUNK_PAYLOAD, evp_bytes_to_key,
    hkdf_sha1_subkey, increment_nonce_le,
};
pub use crate::ss::{
    ShadowsocksOutbound as ShadowsocksAeadOutbound, ShadowsocksServer as ShadowsocksAeadServer,
    ShadowsocksServerStats,
};

/// Parse and strictly validate a Shadowsocks AEAD cipher name (rejects weak/legacy stream ciphers).
pub fn parse_ss_aead_cipher(raw: &str) -> Option<AeadCipher> {
    AeadCipher::parse_ss(raw)
}
