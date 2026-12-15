//! VLESS-REALITY cryptographic Session ID authentication and orthogonal `RealityTransport`.

use std::io::{Error, ErrorKind};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use constant_time_eq::constant_time_eq_32;
use flx_core::outbound::{BoxFuture, BoxedStream, TcpTransport};
use flx_core::{OutboundError, TargetAddr, Transport};
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::hkdf::{HKDF_SHA256, KeyType, Salt};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroize;

use crate::addr::fill_random;
use crate::aead::{AeadChunkStream, AeadCipher};
use crate::transport::RealityParams;
pub use crate::transport::reality_config::{
    ClientHelloProfile, TlsFingerprint, ValidatedRealityConfig, decode_reality_pubkey,
    decode_reality_short_id, generate_reality_keypair,
};
pub use crate::transport::reality_server::{
    RealityAcceptedMeta, RealityServerConfig, RealityServerStats, accept_reality_server,
};

pub(crate) const REALITY_HELLO_MAGIC_CLIENT: [u8; 3] = [0x16, 0x03, 0x01];
pub(crate) const REALITY_HELLO_MAGIC_SERVER: [u8; 3] = [0x16, 0x03, 0x03];
const REALITY_PROTO_VERSION: [u8; 3] = [1, 8, 0];

struct HkdfLen(usize);
impl KeyType for HkdfLen {
    fn len(&self) -> usize {
        self.0
    }
}

pub(crate) fn hkdf_derive_32(
    salt: &[u8],
    ikm: &[u8],
    info: &[u8],
) -> Result<[u8; 32], OutboundError> {
    let prk = Salt::new(HKDF_SHA256, salt).extract(ikm);
    let infos = [info];
    let okm = prk
        .expand(&infos, HkdfLen(32))
        .map_err(|_| OutboundError::HandshakeFailed("REALITY HKDF expand failed".to_string()))?;
    let mut out = [0u8; 32];
    okm.fill(&mut out)
        .map_err(|_| OutboundError::HandshakeFailed("REALITY HKDF fill failed".to_string()))?;
    Ok(out)
}

/// Construct the 32-byte REALITY authenticated Session ID via X25519 + HKDF-SHA256 + AES-256-GCM.
pub fn build_reality_session_id(
    shared_secret: &[u8; 32],
    client_random: &[u8; 32],
    timestamp: u32,
    short_id: &[u8; 8],
    aad: &[u8],
) -> Result<[u8; 32], OutboundError> {
    let mut auth_key = hkdf_derive_32(&client_random[..20], shared_secret, b"REALITY")?;
    let key = LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, &auth_key)
            .map_err(|_| OutboundError::HandshakeFailed("REALITY AES-256-GCM key error".into()))?,
    );
    auth_key.zeroize();
    let nonce_bytes: [u8; 12] = client_random[20..32]
        .try_into()
        .map_err(|_| OutboundError::HandshakeFailed("REALITY nonce slice".into()))?;
    let mut buf = Vec::with_capacity(32);
    buf.extend_from_slice(&REALITY_PROTO_VERSION);
    buf.push(0x00);
    buf.extend_from_slice(&timestamp.to_be_bytes());
    buf.extend_from_slice(short_id);
    key.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce_bytes),
        Aad::from(aad),
        &mut buf,
    )
    .map_err(|_| OutboundError::HandshakeFailed("REALITY SessionID seal failed".into()))?;
    let mut sid = [0u8; 32];
    sid.copy_from_slice(&buf);
    Ok(sid)
}

/// Open and verify a 32-byte REALITY authenticated Session ID, returning `(version, timestamp, short_id_8b)`.
pub fn open_reality_session_id(
    shared_secret: &[u8; 32],
    client_random: &[u8; 32],
    session_id: &[u8; 32],
    aad: &[u8],
) -> Result<([u8; 3], u32, [u8; 8]), Error> {
    let mut auth_key = hkdf_derive_32(&client_random[..20], shared_secret, b"REALITY")
        .map_err(|e| Error::new(ErrorKind::PermissionDenied, e.to_string()))?;
    let key = LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, &auth_key)
            .map_err(|_| Error::new(ErrorKind::PermissionDenied, "REALITY key error"))?,
    );
    auth_key.zeroize();
    let nonce_bytes: [u8; 12] = client_random[20..32]
        .try_into()
        .map_err(|_| Error::new(ErrorKind::InvalidData, "REALITY nonce"))?;
    let mut buf = *session_id;
    let plain = key
        .open_in_place(
            Nonce::assume_unique_for_key(nonce_bytes),
            Aad::from(aad),
            &mut buf,
        )
        .map_err(|_| Error::new(ErrorKind::PermissionDenied, "REALITY SessionID auth failed"))?;
    if plain.len() != 16 {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "invalid REALITY SessionID plaintext length",
        ));
    }
    let ver = [plain[0], plain[1], plain[2]];
    let ts = u32::from_be_bytes([plain[4], plain[5], plain[6], plain[7]]);
    let mut sid = [0u8; 8];
    sid.copy_from_slice(&plain[8..16]);
    Ok((ver, ts, sid))
}

pub(crate) type RealitySessionKeys = ([u8; 32], [u8; 32], [u8; 32]);

pub(crate) fn derive_reality_session_keys(
    shared: &[u8; 32],
    client_random: &[u8; 32],
    server_random: &[u8; 32],
    session_id: &[u8; 32],
) -> Result<RealitySessionKeys, OutboundError> {
    let mut ctx = Vec::with_capacity(64);
    ctx.extend_from_slice(client_random);
    ctx.extend_from_slice(server_random);
    let srv_info = [b"REALITY-SRV".as_slice(), &ctx].concat();
    let c2s_info = [b"REALITY-C2S".as_slice(), &ctx].concat();
    let s2c_info = [b"REALITY-S2C".as_slice(), &ctx].concat();
    Ok((
        hkdf_derive_32(session_id, shared, &srv_info)?,
        hkdf_derive_32(session_id, shared, &c2s_info)?,
        hkdf_derive_32(session_id, shared, &s2c_info)?,
    ))
}

pub(crate) fn now_unix_u32() -> u32 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs().min(u64::from(u32::MAX)) as u32)
        .unwrap_or(0)
}

/// Orthogonal VLESS-REALITY transport composable over TCP/`TlsFragment` and under WS/HTTPUpgrade/gRPC/XHTTP.
#[derive(Debug, Clone)]
pub struct RealityTransport {
    inner: Arc<dyn Transport>,
    params: RealityParams,
}

impl RealityTransport {
    pub fn over_tcp(params: RealityParams) -> Self {
        Self::new(Arc::new(TcpTransport), params)
    }

    pub fn new(inner: Arc<dyn Transport>, params: RealityParams) -> Self {
        Self { inner, params }
    }

    pub fn validate(&self) -> Result<ValidatedRealityConfig, OutboundError> {
        ValidatedRealityConfig::from_params(&self.params)
    }
}

impl Transport for RealityTransport {
    fn dial<'a>(
        &'a self,
        addr: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            let cfg = self.validate()?;
            let fp = cfg.fingerprint.resolve_concrete()?;
            let mut client_random = [0u8; 32];
            fill_random(&mut client_random)?;
            let mut eph_priv_raw = [0u8; 32];
            fill_random(&mut eph_priv_raw)?;
            let eph_secret = StaticSecret::from(eph_priv_raw);
            eph_priv_raw.zeroize();
            let eph_pub = PublicKey::from(&eph_secret).to_bytes();
            let mut shared = eph_secret
                .diffie_hellman(&PublicKey::from(cfg.public_key))
                .to_bytes();
            let sni_bytes = cfg.server_name.as_bytes();
            let aad = [
                &[fp.wire_id(), sni_bytes.len() as u8][..],
                sni_bytes,
                &eph_pub,
            ]
            .concat();
            let session_id = build_reality_session_id(
                &shared,
                &client_random,
                now_unix_u32(),
                &cfg.short_id,
                &aad,
            )?;

            let body_len = 2 + sni_bytes.len() + 96;
            let mut hello = Vec::with_capacity(5 + body_len);
            hello.extend_from_slice(&REALITY_HELLO_MAGIC_CLIENT);
            hello.extend_from_slice(&(body_len as u16).to_be_bytes());
            hello.push(fp.wire_id());
            hello.push(sni_bytes.len() as u8);
            hello.extend_from_slice(sni_bytes);
            hello.extend_from_slice(&client_random);
            hello.extend_from_slice(&eph_pub);
            hello.extend_from_slice(&session_id);

            let mut stream = self.inner.dial(addr).await?;
            stream.write_all(&hello).await?;
            stream.flush().await?;

            let mut hdr = [0u8; 5];
            stream.read_exact(&mut hdr).await.map_err(|_| {
                OutboundError::HandshakeFailed("REALITY server closed connection".to_string())
            })?;
            if hdr[..3] != REALITY_HELLO_MAGIC_SERVER || u16::from_be_bytes([hdr[3], hdr[4]]) != 64
            {
                shared.zeroize();
                return Err(OutboundError::HandshakeFailed(
                    "invalid REALITY ServerHello".to_string(),
                ));
            }
            let mut srv_body = [0u8; 64];
            stream.read_exact(&mut srv_body).await?;
            let server_random: [u8; 32] = srv_body[..32].try_into().unwrap();
            let server_verify: [u8; 32] = srv_body[32..64].try_into().unwrap();
            let (expected_verify, mut c2s_key, mut s2c_key) =
                derive_reality_session_keys(&shared, &client_random, &server_random, &session_id)?;
            shared.zeroize();
            if !constant_time_eq_32(&expected_verify, &server_verify) {
                c2s_key.zeroize();
                s2c_key.zeroize();
                return Err(OutboundError::HandshakeFailed(
                    "REALITY server identity verification failed".to_string(),
                ));
            }
            let enc = AeadChunkStream::new(
                stream,
                AeadCipher::ChaCha20Poly1305,
                &c2s_key,
                &s2c_key,
                [0u8; 12],
                [0u8; 12],
                Vec::new(),
            )
            .map_err(OutboundError::Io)?;
            c2s_key.zeroize();
            s2c_key.zeroize();
            Ok(Box::new(enc) as BoxedStream)
        })
    }
}
