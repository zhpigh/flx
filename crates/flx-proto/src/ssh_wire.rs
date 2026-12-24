//! Pure-Rust SSH-2.0 wire encoding, RFC 4253/5647 `aes256-gcm@openssh.com` transport framing,
//! RFC 4253 §7.2 SHA-256 key derivation, and `ssh-ed25519` host-key verification.
//!
//! Zero external SSH crates; zero GPL; uses only existing workspace `ring` + `sha2` + `getrandom`.

use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use flx_core::OutboundError;
use ring::aead::{self, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::signature::{ED25519, UnparsedPublicKey};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use zeroize::Zeroizing;

pub const SSH_CLIENT_BANNER: &str = "SSH-2.0-flx_1.0";
pub const MAX_SSH_PACKET_BYTES: usize = 256 * 1024;

// SSH-2.0 message numbers (RFC 4253 / 4252 / 4254 / 8731)
pub const SSH_MSG_DISCONNECT: u8 = 1;
pub const SSH_MSG_IGNORE: u8 = 2;
pub const SSH_MSG_DEBUG: u8 = 4;
pub const SSH_MSG_SERVICE_REQUEST: u8 = 5;
pub const SSH_MSG_SERVICE_ACCEPT: u8 = 6;
pub const SSH_MSG_KEXINIT: u8 = 20;
pub const SSH_MSG_NEWKEYS: u8 = 21;
pub const SSH_MSG_KEX_ECDH_INIT: u8 = 30;
pub const SSH_MSG_KEX_ECDH_REPLY: u8 = 31;
pub const SSH_MSG_USERAUTH_REQUEST: u8 = 50;
pub const SSH_MSG_USERAUTH_FAILURE: u8 = 51;
pub const SSH_MSG_USERAUTH_SUCCESS: u8 = 52;
pub const SSH_MSG_GLOBAL_REQUEST: u8 = 80;
pub const SSH_MSG_REQUEST_FAILURE: u8 = 82;
pub const SSH_MSG_CHANNEL_OPEN: u8 = 90;
pub const SSH_MSG_CHANNEL_OPEN_CONFIRMATION: u8 = 91;
pub const SSH_MSG_CHANNEL_OPEN_FAILURE: u8 = 92;
pub const SSH_MSG_CHANNEL_WINDOW_ADJUST: u8 = 93;
pub const SSH_MSG_CHANNEL_DATA: u8 = 94;
pub const SSH_MSG_CHANNEL_EOF: u8 = 96;
pub const SSH_MSG_CHANNEL_CLOSE: u8 = 97;

pub fn put_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_be_bytes());
}

pub fn put_bytes(buf: &mut Vec<u8>, data: &[u8]) {
    put_u32(buf, data.len() as u32);
    buf.extend_from_slice(data);
}

pub fn put_str(buf: &mut Vec<u8>, s: &str) {
    put_bytes(buf, s.as_bytes());
}

/// Encode an unsigned big-endian integer as an RFC 4251 `mpint` (strips leading zeros,
/// prepends `0x00` if high bit is set).
pub fn put_mpint(buf: &mut Vec<u8>, raw_be: &[u8]) {
    let first_nz = raw_be.iter().position(|&b| b != 0);
    let Some(idx) = first_nz else {
        put_u32(buf, 0);
        return;
    };
    let slice = &raw_be[idx..];
    if slice[0] & 0x80 != 0 {
        put_u32(buf, (slice.len() + 1) as u32);
        buf.push(0);
        buf.extend_from_slice(slice);
    } else {
        put_bytes(buf, slice);
    }
}

#[derive(Debug)]
pub struct WireReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> WireReader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    pub fn read_u8(&mut self) -> Result<u8, OutboundError> {
        let b = *self
            .buf
            .get(self.pos)
            .ok_or_else(|| OutboundError::HandshakeFailed("truncated ssh u8".into()))?;
        self.pos += 1;
        Ok(b)
    }

    pub fn read_u32(&mut self) -> Result<u32, OutboundError> {
        if self.pos + 4 > self.buf.len() {
            return Err(OutboundError::HandshakeFailed("truncated ssh u32".into()));
        }
        let v = u32::from_be_bytes(self.buf[self.pos..self.pos + 4].try_into().unwrap());
        self.pos += 4;
        Ok(v)
    }

    pub fn read_bytes(&mut self) -> Result<&'a [u8], OutboundError> {
        let len = self.read_u32()? as usize;
        if self.pos.saturating_add(len) > self.buf.len() {
            return Err(OutboundError::HandshakeFailed(
                "truncated ssh byte string".into(),
            ));
        }
        let s = &self.buf[self.pos..self.pos + len];
        self.pos += len;
        Ok(s)
    }
}

/// Exchange SSH-2.0 banners (writes `local_banner`, reads peer `SSH-2.0-...` line).
pub async fn exchange_banners<S>(
    stream: &mut S,
    local_banner: &str,
) -> Result<String, OutboundError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let line = format!("{local_banner}\r\n");
    stream.write_all(line.as_bytes()).await?;
    stream.flush().await?;

    for _ in 0..16 {
        let mut raw = Vec::with_capacity(64);
        let mut byte = [0u8; 1];
        loop {
            stream.read_exact(&mut byte).await?;
            if byte[0] == b'\n' {
                break;
            }
            raw.push(byte[0]);
            if raw.len() > 255 {
                return Err(OutboundError::HandshakeFailed(
                    "SSH banner line exceeds 255 bytes".into(),
                ));
            }
        }
        if raw.last() == Some(&b'\r') {
            raw.pop();
        }
        let s = String::from_utf8(raw)
            .map_err(|_| OutboundError::HandshakeFailed("non-UTF8 SSH banner".into()))?;
        if s.starts_with("SSH-2.0-") {
            return Ok(s);
        }
    }
    Err(OutboundError::HandshakeFailed(
        "peer did not send SSH-2.0 banner".into(),
    ))
}

/// Build an RFC 4253 `SSH_MSG_KEXINIT` payload advertising `curve25519-sha256` + `aes256-gcm@openssh.com`.
pub fn build_kexinit_payload() -> Result<Vec<u8>, OutboundError> {
    let mut cookie = [0u8; 16];
    getrandom::fill(&mut cookie)
        .map_err(|_| OutboundError::HandshakeFailed("csprng kexinit cookie failed".into()))?;
    let mut p = Vec::with_capacity(256);
    p.push(SSH_MSG_KEXINIT);
    p.extend_from_slice(&cookie);
    put_str(&mut p, "curve25519-sha256");
    put_str(&mut p, "ssh-ed25519");
    put_str(&mut p, "aes256-gcm@openssh.com");
    put_str(&mut p, "aes256-gcm@openssh.com");
    put_str(&mut p, "none");
    put_str(&mut p, "none");
    put_str(&mut p, "none");
    put_str(&mut p, "none");
    put_str(&mut p, "");
    put_str(&mut p, "");
    p.push(0); // first_kex_packet_follows = false
    put_u32(&mut p, 0);
    Ok(p)
}

/// Compute RFC 8731 `curve25519-sha256` exchange hash `H`.
#[allow(clippy::too_many_arguments)]
pub fn compute_curve25519_exchange_hash(
    client_banner: &str,
    server_banner: &str,
    client_kexinit: &[u8],
    server_kexinit: &[u8],
    host_key_blob: &[u8],
    client_ephemeral_pub: &[u8; 32],
    server_ephemeral_pub: &[u8; 32],
    shared_secret: &[u8; 32],
) -> [u8; 32] {
    let mut buf = Vec::with_capacity(512);
    put_str(&mut buf, client_banner);
    put_str(&mut buf, server_banner);
    put_bytes(&mut buf, client_kexinit);
    put_bytes(&mut buf, server_kexinit);
    put_bytes(&mut buf, host_key_blob);
    put_bytes(&mut buf, client_ephemeral_pub);
    put_bytes(&mut buf, server_ephemeral_pub);
    put_mpint(&mut buf, shared_secret);
    let digest = Sha256::digest(&buf);
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

/// Derive an SSH session key/IV of length `out_len` (`12` or `32`) via RFC 4253 §7.2 (`SHA-256`).
pub fn derive_ssh_key(
    shared_secret: &[u8; 32],
    exchange_hash: &[u8; 32],
    letter: u8,
    session_id: &[u8; 32],
    out_len: usize,
) -> Zeroizing<Vec<u8>> {
    let mut k_mpint = Vec::with_capacity(37);
    put_mpint(&mut k_mpint, shared_secret);

    let mut h1 = Sha256::new();
    h1.update(&k_mpint);
    h1.update(exchange_hash);
    h1.update([letter]);
    h1.update(session_id);
    let mut out = Zeroizing::new(h1.finalize().to_vec());
    while out.len() < out_len {
        let mut hn = Sha256::new();
        hn.update(&k_mpint);
        hn.update(exchange_hash);
        hn.update(&out);
        out.extend_from_slice(&hn.finalize());
    }
    out.truncate(out_len);
    out
}

/// Verify an `ssh-ed25519` host key blob, optional SHA-256 fingerprint pin, and exchange-hash signature.
pub fn verify_ed25519_host_key_and_sig(
    host_key_blob: &[u8],
    sig_blob: &[u8],
    exchange_hash: &[u8; 32],
    expected_fp: Option<&str>,
) -> Result<(), OutboundError> {
    if let Some(pin) = expected_fp.map(str::trim).filter(|s| !s.is_empty()) {
        let digest = Sha256::digest(host_key_blob);
        let actual_b64 = format!("SHA256:{}", STANDARD_NO_PAD.encode(digest));
        let actual_hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        let pin_clean = pin.replace(':', "");
        if !actual_b64.eq_ignore_ascii_case(pin) && !actual_hex.eq_ignore_ascii_case(&pin_clean) {
            return Err(OutboundError::HandshakeFailed(
                "SSH host key SHA-256 fingerprint mismatch".into(),
            ));
        }
    }
    let mut kr = WireReader::new(host_key_blob);
    let key_alg = kr.read_bytes()?;
    if key_alg != b"ssh-ed25519" {
        return Err(OutboundError::HandshakeFailed(
            "unsupported SSH host key algorithm (expected ssh-ed25519)".into(),
        ));
    }
    let pubkey_raw = kr.read_bytes()?;
    if pubkey_raw.len() != 32 {
        return Err(OutboundError::HandshakeFailed(
            "invalid ssh-ed25519 public key length".into(),
        ));
    }
    let mut sr = WireReader::new(sig_blob);
    let sig_alg = sr.read_bytes()?;
    if sig_alg != b"ssh-ed25519" {
        return Err(OutboundError::HandshakeFailed(
            "mismatched SSH signature algorithm".into(),
        ));
    }
    let sig_raw = sr.read_bytes()?;
    UnparsedPublicKey::new(&ED25519, pubkey_raw)
        .verify(exchange_hash, sig_raw)
        .map_err(|_| OutboundError::HandshakeFailed("invalid SSH host key signature".into()))
}

/// Stateful `aes256-gcm@openssh.com` cipher direction (IV counter increments by 1 per packet).
pub struct SshGcmCipher {
    key: LessSafeKey,
    iv: [u8; 12],
}

impl std::fmt::Debug for SshGcmCipher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SshGcmCipher(aes256-gcm@openssh.com)")
    }
}

impl SshGcmCipher {
    pub fn new(key_bytes: &[u8], iv_bytes: &[u8]) -> Result<Self, OutboundError> {
        let unbound = UnboundKey::new(&aead::AES_256_GCM, key_bytes)
            .map_err(|_| OutboundError::HandshakeFailed("invalid SSH AES-256-GCM key".into()))?;
        let iv: [u8; 12] = iv_bytes
            .try_into()
            .map_err(|_| OutboundError::HandshakeFailed("invalid SSH AES-256-GCM IV".into()))?;
        Ok(Self {
            key: LessSafeKey::new(unbound),
            iv,
        })
    }

    fn next_nonce(&mut self) -> Nonce {
        let nonce = Nonce::assume_unique_for_key(self.iv);
        let ctr = u64::from_be_bytes(self.iv[4..12].try_into().unwrap()).wrapping_add(1);
        self.iv[4..12].copy_from_slice(&ctr.to_be_bytes());
        nonce
    }
}

/// Write a single SSH binary packet (plaintext before NEWKEYS, `aes256-gcm@openssh.com` after).
pub async fn write_ssh_packet<W: AsyncWrite + Unpin>(
    writer: &mut W,
    payload: &[u8],
    cipher: &mut Option<SshGcmCipher>,
) -> Result<(), OutboundError> {
    if payload.len() > MAX_SSH_PACKET_BYTES {
        return Err(OutboundError::HandshakeFailed(
            "SSH outbound packet exceeds cap".into(),
        ));
    }
    let align = if cipher.is_some() { 16usize } else { 8usize };
    let unpadded = if cipher.is_some() {
        1 + payload.len()
    } else {
        5 + payload.len()
    };
    let mut pad_len = align - (unpadded % align);
    if pad_len < 4 {
        pad_len += align;
    }
    let pkt_len = (1 + payload.len() + pad_len) as u32;
    let len_bytes = pkt_len.to_be_bytes();

    let mut body = Vec::with_capacity(pkt_len as usize + 16);
    body.push(pad_len as u8);
    body.extend_from_slice(payload);
    let pad_start = body.len();
    body.resize(pad_start + pad_len, 0);
    let _ = getrandom::fill(&mut body[pad_start..]);

    if let Some(gcm) = cipher.as_mut() {
        let nonce = gcm.next_nonce();
        gcm.key
            .seal_in_place_append_tag(nonce, Aad::from(&len_bytes), &mut body)
            .map_err(|_| OutboundError::HandshakeFailed("SSH GCM seal failed".into()))?;
    }
    writer.write_all(&len_bytes).await?;
    writer.write_all(&body).await?;
    writer.flush().await?;
    Ok(())
}

/// Read a single SSH binary packet (plaintext before NEWKEYS, `aes256-gcm@openssh.com` after).
pub async fn read_ssh_packet<R: AsyncRead + Unpin>(
    reader: &mut R,
    cipher: &mut Option<SshGcmCipher>,
) -> Result<Vec<u8>, OutboundError> {
    let mut len_bytes = [0u8; 4];
    reader.read_exact(&mut len_bytes).await?;
    let pkt_len = u32::from_be_bytes(len_bytes) as usize;
    if !(2..=MAX_SSH_PACKET_BYTES).contains(&pkt_len) {
        return Err(OutboundError::HandshakeFailed(
            "invalid SSH packet length".into(),
        ));
    }
    let tag_len = if cipher.is_some() { 16 } else { 0 };
    let mut buf = vec![0u8; pkt_len + tag_len];
    reader.read_exact(&mut buf).await?;

    let plain: &[u8] = if let Some(gcm) = cipher.as_mut() {
        let nonce = gcm.next_nonce();
        gcm.key
            .open_in_place(nonce, Aad::from(&len_bytes), &mut buf)
            .map_err(|_| OutboundError::HandshakeFailed("SSH GCM authentication failed".into()))?
    } else {
        &buf
    };
    let pad_len = plain[0] as usize;
    if 1 + pad_len > plain.len() {
        return Err(OutboundError::HandshakeFailed(
            "invalid SSH padding length".into(),
        ));
    }
    Ok(plain[1..plain.len() - pad_len].to_vec())
}
