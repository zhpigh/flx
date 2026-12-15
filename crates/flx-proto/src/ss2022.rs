use std::collections::{HashMap, VecDeque};
use std::io::{Error, ErrorKind};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
use flx_core::OutboundProtocol;
use flx_core::outbound::{BoxFuture, BoxedStream, TcpTransport};
use flx_core::{Outbound, OutboundError, TargetAddr, Transport};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::addr::{encode_socks5_addr, fill_random};
use crate::aead::{
    AEAD_TAG_LEN, AeadChunkStream, AeadCipher, MAX_CHUNK_PAYLOAD, increment_nonce_le,
};

pub use crate::ss2022_server::{Ss2022Server, Ss2022ServerStats};

pub(crate) const SS2022_TYPE_CLIENT: u8 = 0x00;
pub(crate) const SS2022_TYPE_SERVER: u8 = 0x01;
pub const SS2022_MAX_VAR_HDR_LEN: usize = MAX_CHUNK_PAYLOAD;
pub const SS2022_REPLAY_WINDOW_SECS: u64 = 30;
const SS2022_CONTEXT: &str = "shadowsocks 2022 session subkey";
const REPLAY_WINDOW_SECS: u64 = SS2022_REPLAY_WINDOW_SECS;

/// Supported SS2022 ciphers (`2022-blake3-aes-128-gcm`, `2022-blake3-aes-256-gcm`,
/// `2022-blake3-chacha20-poly1305`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ss2022Cipher {
    Blake3Aes128Gcm,
    Blake3Aes256Gcm,
    Blake3ChaCha20Poly1305,
}

impl Ss2022Cipher {
    pub const fn key_len(self) -> usize {
        match self {
            Self::Blake3Aes128Gcm => 16,
            Self::Blake3Aes256Gcm | Self::Blake3ChaCha20Poly1305 => 32,
        }
    }

    pub const fn as_aead(self) -> AeadCipher {
        match self {
            Self::Blake3Aes128Gcm => AeadCipher::Aes128Gcm,
            Self::Blake3Aes256Gcm => AeadCipher::Aes256Gcm,
            Self::Blake3ChaCha20Poly1305 => AeadCipher::ChaCha20Poly1305,
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "2022-blake3-aes-128-gcm" => Some(Self::Blake3Aes128Gcm),
            "2022-blake3-aes-256-gcm" => Some(Self::Blake3Aes256Gcm),
            "2022-blake3-chacha20-poly1305" | "2022-blake3-chacha20-ietf-poly1305" => {
                Some(Self::Blake3ChaCha20Poly1305)
            }
            _ => None,
        }
    }
}

/// Decode and strictly validate a base64-encoded Shadowsocks-2022 PSK (fail-closed).
pub fn decode_ss2022_psk(raw: &str, expected_len: usize) -> Result<Vec<u8>, OutboundError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(OutboundError::HandshakeFailed(
            "missing SS2022 base64 PSK".to_string(),
        ));
    }
    let decoded = STANDARD
        .decode(trimmed)
        .or_else(|_| STANDARD_NO_PAD.decode(trimmed))
        .map_err(|_| OutboundError::HandshakeFailed("invalid SS2022 base64 PSK".to_string()))?;
    if decoded.len() != expected_len {
        return Err(OutboundError::HandshakeFailed(format!(
            "SS2022 PSK length mismatch: expected {expected_len}, got {}",
            decoded.len()
        )));
    }
    Ok(decoded)
}

/// Derive an SS2022 session subkey using `blake3::derive_key`.
pub fn derive_ss2022_subkey(psk: &[u8], salt: &[u8], key_len: usize) -> Vec<u8> {
    let mut input = Vec::with_capacity(psk.len() + salt.len());
    input.extend_from_slice(psk);
    input.extend_from_slice(salt);
    let derived = blake3::derive_key(SS2022_CONTEXT, &input);
    derived[..key_len].to_vec()
}

/// Replay-protection salt deduplication cache with bounded capacity and timestamp expiry.
#[derive(Debug, Default)]
pub struct SaltReplayCache {
    seen: HashMap<Vec<u8>, u64>,
    order: VecDeque<(Vec<u8>, u64)>,
    max_entries: usize,
}

impl SaltReplayCache {
    pub fn new(max_entries: usize) -> Self {
        Self {
            seen: HashMap::new(),
            order: VecDeque::new(),
            max_entries: max_entries.max(64),
        }
    }

    /// Returns `Ok(())` if the salt is fresh and timestamp is within `±30s`, or rejects replay.
    pub fn check_and_insert(
        &mut self,
        salt: &[u8],
        timestamp: u64,
        now_secs: u64,
    ) -> Result<(), Error> {
        let diff = now_secs.abs_diff(timestamp);
        if diff > REPLAY_WINDOW_SECS {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                format!("SS2022 timestamp outside replay window (drift={diff}s)"),
            ));
        }
        // Evict expired salts or enforce strict <= max_entries cap before inserting
        while let Some((_, ts)) = self.order.front() {
            if now_secs.saturating_sub(*ts) > REPLAY_WINDOW_SECS * 2
                || self.order.len() >= self.max_entries
            {
                if let Some((old_salt, _)) = self.order.pop_front() {
                    self.seen.remove(&old_salt);
                }
            } else {
                break;
            }
        }
        if self.seen.contains_key(salt) {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                "SS2022 replayed salt rejected",
            ));
        }
        let owned = salt.to_vec();
        self.seen.insert(owned.clone(), now_secs);
        self.order.push_back((owned, now_secs));
        Ok(())
    }
}

/// Shadowsocks 2022 (`2022-blake3-aes-128-gcm` / `2022-blake3-aes-256-gcm`) outbound.
#[derive(Debug)]
pub struct Ss2022Outbound {
    name: String,
    server: TargetAddr,
    cipher: Ss2022Cipher,
    psk: Vec<u8>,
    transport: Arc<dyn Transport>,
}

impl Ss2022Outbound {
    pub fn new(
        name: impl Into<String>,
        server: TargetAddr,
        cipher: Ss2022Cipher,
        psk: Vec<u8>,
    ) -> Result<Self, OutboundError> {
        Self::with_transport(name, server, cipher, psk, Arc::new(TcpTransport))
    }

    pub fn with_transport(
        name: impl Into<String>,
        server: TargetAddr,
        cipher: Ss2022Cipher,
        psk: Vec<u8>,
        transport: Arc<dyn Transport>,
    ) -> Result<Self, OutboundError> {
        if psk.len() != cipher.key_len() {
            return Err(OutboundError::HandshakeFailed(format!(
                "SS2022 PSK length mismatch: expected {}, got {}",
                cipher.key_len(),
                psk.len()
            )));
        }
        Ok(Self {
            name: name.into(),
            server,
            cipher,
            psk,
            transport,
        })
    }
}

impl Outbound for Ss2022Outbound {
    fn name(&self) -> &str {
        &self.name
    }

    fn protocol(&self) -> OutboundProtocol {
        OutboundProtocol::Shadowsocks2022
    }

    fn connect<'a>(
        &'a self,
        target: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            let mut stream = self.transport.dial(&self.server).await?;
            let key_len = self.cipher.key_len();
            let aead = self.cipher.as_aead();

            let mut req_salt = vec![0u8; key_len];
            fill_random(&mut req_salt)?;
            let req_subkey = derive_ss2022_subkey(&self.psk, &req_salt, key_len);

            // Variable header: [SOCKS5 addr | padding_len(u16 be) | padding]
            let mut var_hdr = Vec::with_capacity(64);
            encode_socks5_addr(target, &mut var_hdr)?;
            let pad_len = 8u16;
            var_hdr.extend_from_slice(&pad_len.to_be_bytes());
            let mut padding = [0u8; 8];
            fill_random(&mut padding)?;
            var_hdr.extend_from_slice(&padding);

            // Fixed header: [type=0x00 | timestamp(u64 be) | var_hdr_len(u16 be)]
            let mut fixed_hdr = Vec::with_capacity(11 + AEAD_TAG_LEN);
            fixed_hdr.push(SS2022_TYPE_CLIENT);
            fixed_hdr.extend_from_slice(&unix_now_secs().to_be_bytes());
            fixed_hdr.extend_from_slice(&(var_hdr.len() as u16).to_be_bytes());

            let mut enc_nonce = [0u8; 12];
            aead.seal_in_place(&req_subkey, enc_nonce, &mut fixed_hdr)?;
            increment_nonce_le(&mut enc_nonce)?;
            aead.seal_in_place(&req_subkey, enc_nonce, &mut var_hdr)?;
            increment_nonce_le(&mut enc_nonce)?;

            let mut wire = Vec::with_capacity(req_salt.len() + fixed_hdr.len() + var_hdr.len());
            wire.extend_from_slice(&req_salt);
            wire.extend_from_slice(&fixed_hdr);
            wire.extend_from_slice(&var_hdr);
            stream.write_all(&wire).await?;
            stream.flush().await?;

            // Read response salt + encrypted fixed response header
            let mut resp_salt = vec![0u8; key_len];
            stream.read_exact(&mut resp_salt).await?;
            let resp_subkey = derive_ss2022_subkey(&self.psk, &resp_salt, key_len);

            // Fixed response header plaintext = 1 (type) + 8 (ts) + key_len (echoed req_salt) + 2 (init_len)
            let resp_hdr_plain_len = 1 + 8 + key_len + 2;
            let mut resp_hdr = vec![0u8; resp_hdr_plain_len + AEAD_TAG_LEN];
            stream.read_exact(&mut resp_hdr).await?;
            let mut dec_nonce = [0u8; 12];
            let plain = aead.open_in_place(&resp_subkey, dec_nonce, &mut resp_hdr)?;
            increment_nonce_le(&mut dec_nonce)?;

            if plain[0] != SS2022_TYPE_SERVER {
                return Err(OutboundError::HandshakeFailed(
                    "invalid SS2022 server header type".to_string(),
                ));
            }
            let ts = u64::from_be_bytes(plain[1..9].try_into().unwrap());
            if unix_now_secs().abs_diff(ts) > REPLAY_WINDOW_SECS {
                return Err(OutboundError::HandshakeFailed(
                    "SS2022 server timestamp out of window".to_string(),
                ));
            }
            if &plain[9..9 + key_len] != req_salt.as_slice() {
                return Err(OutboundError::HandshakeFailed(
                    "SS2022 response request-salt mismatch".to_string(),
                ));
            }
            let init_len = u16::from_be_bytes([plain[9 + key_len], plain[10 + key_len]]) as usize;
            if init_len > MAX_CHUNK_PAYLOAD {
                return Err(OutboundError::HandshakeFailed(format!(
                    "SS2022 response init_len {init_len} exceeds cap {MAX_CHUNK_PAYLOAD}"
                )));
            }
            let initial_plain = if init_len > 0 {
                let mut enc_init = vec![0u8; init_len + AEAD_TAG_LEN];
                stream.read_exact(&mut enc_init).await?;
                let dec_init = aead.open_in_place(&resp_subkey, dec_nonce, &mut enc_init)?;
                increment_nonce_le(&mut dec_nonce)?;
                dec_init.to_vec()
            } else {
                Vec::new()
            };

            let aead_stream = AeadChunkStream::new(
                stream,
                aead,
                &req_subkey,
                &resp_subkey,
                enc_nonce,
                dec_nonce,
                initial_plain,
            )?;
            Ok(Box::new(aead_stream) as BoxedStream)
        })
    }
}

pub(crate) fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
