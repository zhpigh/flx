//! Full VMess AEAD client outbound (`VmessOutbound`) composable over any `Transport`
//! (TCP, TLS, REALITY, WS, HTTPUpgrade, gRPC, XHTTP).

use std::io::{Error, ErrorKind};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use flx_core::outbound::{BoxFuture, BoxedStream, TcpTransport};
use flx_core::{Outbound, OutboundError, OutboundProtocol, TargetAddr, Transport};
use ring::aead::{AES_128_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use zeroize::Zeroize;

use crate::addr::fill_random;
use crate::aead::{AeadChunkStream, AeadCipher};
use crate::vmess::{VmessRequestHeader, seal_vmess_aead_request, vmess_kdf};
pub use crate::vmess_server::{VmessServer, VmessServerStats, handle_vmess_stream};

pub(crate) const KDF_SALT_RESP_LEN_KEY: &[u8] = b"AEAD Resp Header Len Key";
pub(crate) const KDF_SALT_RESP_LEN_IV: &[u8] = b"AEAD Resp Header Len IV";
pub(crate) const KDF_SALT_RESP_KEY: &[u8] = b"AEAD Resp Header Key";
pub(crate) const KDF_SALT_RESP_IV: &[u8] = b"AEAD Resp Header IV";

/// Supported VMess AEAD body cipher suites.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VmessSecurity {
    Aes128Gcm = 0x03,
    ChaCha20Poly1305 = 0x04,
}

impl VmessSecurity {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "chacha20-poly1305" | "chacha20_poly1305" => Self::ChaCha20Poly1305,
            _ => Self::Aes128Gcm,
        }
    }

    pub fn from_wire(code: u8) -> Self {
        if code == 0x04 {
            Self::ChaCha20Poly1305
        } else {
            Self::Aes128Gcm
        }
    }

    pub(crate) fn aead_cipher(self) -> AeadCipher {
        match self {
            Self::Aes128Gcm => AeadCipher::Aes128Gcm,
            Self::ChaCha20Poly1305 => AeadCipher::ChaCha20Poly1305,
        }
    }
}

pub(crate) fn sha256_16(input: &[u8]) -> [u8; 16] {
    let d = Sha256::digest(input);
    let mut out = [0u8; 16];
    out.copy_from_slice(&d[..16]);
    out
}

pub(crate) fn derive_body_key(base_key: &[u8; 16], sec: VmessSecurity) -> Vec<u8> {
    match sec {
        VmessSecurity::Aes128Gcm => base_key.to_vec(),
        VmessSecurity::ChaCha20Poly1305 => {
            let mut k = Vec::with_capacity(32);
            let h1 = md5::Md5::digest(base_key);
            let h2 = md5::Md5::digest(h1);
            k.extend_from_slice(&h1);
            k.extend_from_slice(&h2);
            k
        }
    }
}

pub(crate) fn seal_resp_header(
    resp_key: &[u8; 16],
    resp_iv: &[u8; 16],
    auth_v: u8,
) -> Result<Vec<u8>, Error> {
    let plain = [auth_v, 0x00, 0x00, 0x00];
    let len_k = vmess_kdf(resp_key, &[KDF_SALT_RESP_LEN_KEY]);
    let len_iv = vmess_kdf(resp_iv, &[KDF_SALT_RESP_LEN_IV]);
    let mut enc_len = (plain.len() as u16).to_be_bytes().to_vec();
    aes128_seal(&len_k[..16], &len_iv[..12], &mut enc_len)?;

    let hdr_k = vmess_kdf(resp_key, &[KDF_SALT_RESP_KEY]);
    let hdr_iv = vmess_kdf(resp_iv, &[KDF_SALT_RESP_IV]);
    let mut enc_hdr = plain.to_vec();
    aes128_seal(&hdr_k[..16], &hdr_iv[..12], &mut enc_hdr)?;

    let mut out = Vec::with_capacity(enc_len.len() + enc_hdr.len());
    out.extend_from_slice(&enc_len);
    out.extend_from_slice(&enc_hdr);
    Ok(out)
}

async fn read_and_verify_resp_header<S: AsyncRead + Unpin>(
    stream: &mut S,
    resp_key: &[u8; 16],
    resp_iv: &[u8; 16],
    expected_auth_v: u8,
) -> Result<(), Error> {
    let mut enc_len = [0u8; 18];
    stream.read_exact(&mut enc_len).await?;
    let len_k = vmess_kdf(resp_key, &[KDF_SALT_RESP_LEN_KEY]);
    let len_iv = vmess_kdf(resp_iv, &[KDF_SALT_RESP_LEN_IV]);
    let len_plain = aes128_open(&len_k[..16], &len_iv[..12], &mut enc_len)?;
    let hdr_len = u16::from_be_bytes([len_plain[0], len_plain[1]]) as usize;
    if !(4..=256).contains(&hdr_len) {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "invalid VMess response header len",
        ));
    }
    let mut enc_hdr = vec![0u8; hdr_len + 16];
    stream.read_exact(&mut enc_hdr).await?;
    let hdr_k = vmess_kdf(resp_key, &[KDF_SALT_RESP_KEY]);
    let hdr_iv = vmess_kdf(resp_iv, &[KDF_SALT_RESP_IV]);
    let plain = aes128_open(&hdr_k[..16], &hdr_iv[..12], &mut enc_hdr)?;
    if plain[0] != expected_auth_v {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "VMess response auth_v mismatch",
        ));
    }
    Ok(())
}

fn aes128_seal(key: &[u8], iv: &[u8], buf: &mut Vec<u8>) -> Result<(), Error> {
    let k = LessSafeKey::new(
        UnboundKey::new(&AES_128_GCM, key).map_err(|_| Error::other("invalid aes128 key"))?,
    );
    let nonce: [u8; 12] = iv.try_into().map_err(|_| Error::other("invalid iv len"))?;
    k.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::empty(), buf)
        .map_err(|_| Error::other("vmess resp seal failed"))
}

fn aes128_open<'a>(key: &[u8], iv: &[u8], buf: &'a mut [u8]) -> Result<&'a [u8], Error> {
    let k = LessSafeKey::new(
        UnboundKey::new(&AES_128_GCM, key).map_err(|_| Error::other("invalid aes128 key"))?,
    );
    let nonce: [u8; 12] = iv.try_into().map_err(|_| Error::other("invalid iv len"))?;
    k.open_in_place(Nonce::assume_unique_for_key(nonce), Aad::empty(), buf)
        .map(|s| &*s)
        .map_err(|_| Error::new(ErrorKind::PermissionDenied, "vmess resp open failed"))
}

pub(crate) fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Real VMess AEAD outbound composable over any `Transport` (TCP, TLS, REALITY, WS, HTTPUpgrade, gRPC, XHTTP).
#[derive(Debug)]
pub struct VmessOutbound {
    name: String,
    server: TargetAddr,
    uuid: [u8; 16],
    security: VmessSecurity,
    transport: Arc<dyn Transport>,
}

impl VmessOutbound {
    pub fn over_tcp(name: impl Into<String>, server: TargetAddr, uuid: [u8; 16]) -> Self {
        Self::with_transport(
            name,
            server,
            uuid,
            VmessSecurity::Aes128Gcm,
            Arc::new(TcpTransport),
        )
    }

    pub fn with_transport(
        name: impl Into<String>,
        server: TargetAddr,
        uuid: [u8; 16],
        security: VmessSecurity,
        transport: Arc<dyn Transport>,
    ) -> Self {
        Self {
            name: name.into(),
            server,
            uuid,
            security,
            transport,
        }
    }
}

impl Outbound for VmessOutbound {
    fn name(&self) -> &str {
        &self.name
    }

    fn protocol(&self) -> OutboundProtocol {
        OutboundProtocol::Vmess
    }

    fn connect<'a>(
        &'a self,
        target: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            let mut body_iv = [0u8; 16];
            let mut body_key = [0u8; 16];
            let mut auth_v_raw = [0u8; 1];
            fill_random(&mut body_iv)?;
            fill_random(&mut body_key)?;
            fill_random(&mut auth_v_raw)?;

            let hdr = VmessRequestHeader {
                body_iv,
                body_key,
                resp_auth_v: auth_v_raw[0],
                options: 0x01,
                security: self.security as u8,
                command: 0x01,
                target: target.clone(),
            };
            let wire_req = seal_vmess_aead_request(&self.uuid, now_unix_secs(), &hdr)?;

            let mut stream = self.transport.dial(&self.server).await?;
            stream.write_all(&wire_req).await?;
            stream.flush().await?;

            let mut resp_key = sha256_16(&body_key);
            let mut resp_iv = sha256_16(&body_iv);
            read_and_verify_resp_header(&mut stream, &resp_key, &resp_iv, hdr.resp_auth_v)
                .await
                .map_err(|e| OutboundError::HandshakeFailed(e.to_string()))?;

            let mut enc_key = derive_body_key(&body_key, self.security);
            let mut dec_key = derive_body_key(&resp_key, self.security);
            let aead = AeadChunkStream::new(
                stream,
                self.security.aead_cipher(),
                &enc_key,
                &dec_key,
                [0u8; 12],
                [0u8; 12],
                Vec::new(),
            )
            .map_err(OutboundError::Io)?;
            body_iv.zeroize();
            body_key.zeroize();
            resp_key.zeroize();
            resp_iv.zeroize();
            enc_key.zeroize();
            dec_key.zeroize();
            Ok(Box::new(aead) as BoxedStream)
        })
    }
}
