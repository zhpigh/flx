//! Server-side REALITY handshake verification & acceptor (`accept_reality_server`).

use std::fmt;
use std::io::{Error, ErrorKind};
use std::sync::atomic::{AtomicU64, Ordering};

use flx_core::OutboundError;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroize;

use crate::addr::fill_random;
use crate::aead::{AeadChunkStream, AeadCipher};
use crate::transport::reality::{
    REALITY_HELLO_MAGIC_CLIENT, REALITY_HELLO_MAGIC_SERVER, decode_reality_short_id,
    derive_reality_session_keys, now_unix_u32, open_reality_session_id,
};

const REALITY_MAX_HELLO_LEN: usize = 512;

/// Server-side REALITY handshake verification config (redacts private key in `Debug`).
#[derive(Clone)]
pub struct RealityServerConfig {
    private_key: [u8; 32],
    pub allowed_short_ids: Vec<[u8; 8]>,
    pub allowed_server_names: Vec<String>,
    pub max_time_diff_secs: u32,
}

impl fmt::Debug for RealityServerConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RealityServerConfig")
            .field("private_key", &"[REDACTED]")
            .field("allowed_short_ids_count", &self.allowed_short_ids.len())
            .field("allowed_server_names", &self.allowed_server_names)
            .field("max_time_diff_secs", &self.max_time_diff_secs)
            .finish()
    }
}

impl Drop for RealityServerConfig {
    fn drop(&mut self) {
        self.private_key.zeroize();
    }
}

impl RealityServerConfig {
    pub fn new(
        private_key: [u8; 32],
        allowed_short_ids_hex: &[&str],
        allowed_server_names: Vec<String>,
    ) -> Result<Self, OutboundError> {
        let mut sids = Vec::with_capacity(allowed_short_ids_hex.len());
        for raw in allowed_short_ids_hex {
            let (sid, _) = decode_reality_short_id(raw)?;
            sids.push(sid);
        }
        Ok(Self {
            private_key,
            allowed_short_ids: sids,
            allowed_server_names,
            max_time_diff_secs: 120,
        })
    }
}

#[derive(Debug, Default)]
pub struct RealityServerStats {
    pub connections: AtomicU64,
    pub auth_ok: AtomicU64,
    pub auth_failed: AtomicU64,
}

/// Verified metadata returned when `accept_reality_server` authenticates a REALITY client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RealityAcceptedMeta {
    pub sni: String,
    pub fingerprint_wire_id: u8,
    pub short_id: [u8; 8],
}

/// Server-side REALITY acceptor: verifies X25519 + HKDF + AES-256-GCM SessionID, `short_id`,
/// `sni`, and timestamp window fail-closed, returning `(AeadChunkStream<S>, RealityAcceptedMeta)`.
pub async fn accept_reality_server<S>(
    mut stream: S,
    cfg: &RealityServerConfig,
    stats: Option<&RealityServerStats>,
) -> Result<(AeadChunkStream<S>, RealityAcceptedMeta), Error>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    if let Some(st) = stats {
        st.connections.fetch_add(1, Ordering::Relaxed);
    }
    let fail = |msg: &'static str| {
        if let Some(st) = stats {
            st.auth_failed.fetch_add(1, Ordering::Relaxed);
        }
        Error::new(ErrorKind::PermissionDenied, msg)
    };

    let mut hdr = [0u8; 5];
    stream.read_exact(&mut hdr).await?;
    if hdr[..3] != REALITY_HELLO_MAGIC_CLIENT {
        return Err(fail("invalid REALITY ClientHello magic"));
    }
    let body_len = u16::from_be_bytes([hdr[3], hdr[4]]) as usize;
    if !(98..=REALITY_MAX_HELLO_LEN).contains(&body_len) {
        return Err(fail("invalid REALITY ClientHello length"));
    }
    let mut body = vec![0u8; body_len];
    stream.read_exact(&mut body).await?;
    let fp_id = body[0];
    let sni_len = body[1] as usize;
    if body_len != 2 + sni_len + 96 {
        return Err(fail("malformed REALITY ClientHello body"));
    }
    let sni = String::from_utf8(body[2..2 + sni_len].to_vec())
        .map_err(|_| fail("invalid utf-8 REALITY SNI"))?;
    let tail = &body[2 + sni_len..];
    let client_random: [u8; 32] = tail[0..32].try_into().unwrap();
    let eph_pub: [u8; 32] = tail[32..64].try_into().unwrap();
    let session_id: [u8; 32] = tail[64..96].try_into().unwrap();

    if !cfg.allowed_server_names.is_empty() && !cfg.allowed_server_names.iter().any(|s| s == &sni) {
        return Err(fail("REALITY SNI not in allowlist"));
    }

    let secret = StaticSecret::from(cfg.private_key);
    let mut shared = secret.diffie_hellman(&PublicKey::from(eph_pub)).to_bytes();
    let aad = [&[fp_id, sni_len as u8][..], sni.as_bytes(), &eph_pub].concat();
    let (_ver, ts, sid) = match open_reality_session_id(&shared, &client_random, &session_id, &aad)
    {
        Ok(v) => v,
        Err(_) => {
            shared.zeroize();
            return Err(fail("REALITY SessionID AEAD auth failed"));
        }
    };
    let now = now_unix_u32();
    if now.abs_diff(ts) > cfg.max_time_diff_secs {
        shared.zeroize();
        return Err(fail("REALITY timestamp outside allowed window"));
    }
    let sid_ok = cfg
        .allowed_short_ids
        .iter()
        .any(|allowed| constant_time_eq::constant_time_eq(allowed, &sid));
    if !sid_ok {
        shared.zeroize();
        return Err(fail("REALITY short_id rejected"));
    }

    let mut server_random = [0u8; 32];
    fill_random(&mut server_random)?;
    let (server_verify, mut c2s_key, mut s2c_key) =
        derive_reality_session_keys(&shared, &client_random, &server_random, &session_id)
            .map_err(|e| Error::other(e.to_string()))?;
    shared.zeroize();

    let mut resp = Vec::with_capacity(69);
    resp.extend_from_slice(&REALITY_HELLO_MAGIC_SERVER);
    resp.extend_from_slice(&64u16.to_be_bytes());
    resp.extend_from_slice(&server_random);
    resp.extend_from_slice(&server_verify);
    stream.write_all(&resp).await?;
    stream.flush().await?;

    if let Some(st) = stats {
        st.auth_ok.fetch_add(1, Ordering::Relaxed);
    }
    let enc = AeadChunkStream::new(
        stream,
        AeadCipher::ChaCha20Poly1305,
        &s2c_key,
        &c2s_key,
        [0u8; 12],
        [0u8; 12],
        Vec::new(),
    )?;
    c2s_key.zeroize();
    s2c_key.zeroize();
    Ok((
        enc,
        RealityAcceptedMeta {
            sni,
            fingerprint_wire_id: fp_id,
            short_id: sid,
        },
    ))
}
