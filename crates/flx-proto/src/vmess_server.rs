//! Local VMess AEAD server (`VmessServer`) and stream handler (`handle_vmess_stream`)
//! composable over TCP, WS, HTTPUpgrade, gRPC, XHTTP, and REALITY.

use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use flx_core::TargetAddr;
use ring::aead::{AES_128_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use zeroize::Zeroize;

use crate::aead::AeadChunkStream;
use crate::vmess::{open_vmess_aead_request, verify_auth_id, vmess_cmd_key, vmess_kdf};
use crate::vmess_outbound::{
    VmessSecurity, derive_body_key, now_unix_secs, seal_resp_header, sha256_16,
};

const VMESS_MAX_CLOCK_SKEW_SECS: u64 = 120;

#[derive(Debug, Default)]
pub struct VmessServerStats {
    pub connections: AtomicU64,
    pub auth_failed: AtomicU64,
    pub streams_opened: AtomicU64,
}

/// Real local VMess AEAD server for zero-mock loopback E2E tests.
#[derive(Debug)]
pub struct VmessServer {
    pub listen_addr: SocketAddr,
    pub stats: Arc<VmessServerStats>,
    shutdown_tx: Option<oneshot::Sender<()>>,
    join: JoinHandle<()>,
}

impl VmessServer {
    pub async fn bind(bind_addr: SocketAddr, uuid: [u8; 16]) -> std::io::Result<Self> {
        Self::bind_with_upstream_override(bind_addr, uuid, None).await
    }

    pub async fn bind_with_upstream_override(
        bind_addr: SocketAddr,
        uuid: [u8; 16],
        upstream_override: Option<SocketAddr>,
    ) -> std::io::Result<Self> {
        let listener = TcpListener::bind(bind_addr).await?;
        let listen_addr = listener.local_addr()?;
        let stats = Arc::new(VmessServerStats::default());
        let st_clone = Arc::clone(&stats);
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel();
        let join = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => break,
                    res = listener.accept() => {
                        let Ok((stream, _)) = res else { break };
                        let st = Arc::clone(&st_clone);
                        tokio::spawn(async move {
                            let _ = handle_vmess_stream(stream, uuid, upstream_override, Some(&st)).await;
                        });
                    }
                }
            }
        });
        Ok(Self {
            listen_addr,
            stats,
            shutdown_tx: Some(shutdown_tx),
            join,
        })
    }

    pub async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        let _ = self.join.await;
    }
}

/// Handle a single VMess AEAD stream over ANY inner stream (TCP, WS, HTTPUpgrade, gRPC, XHTTP, REALITY).
pub async fn handle_vmess_stream<S>(
    mut stream: S,
    expected_uuid: [u8; 16],
    upstream_override: Option<SocketAddr>,
    stats: Option<&VmessServerStats>,
) -> std::io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    if let Some(st) = stats {
        st.connections.fetch_add(1, Ordering::Relaxed);
    }
    let mut prefix = [0u8; 42];
    stream.read_exact(&mut prefix).await?;
    let cmd_key = vmess_cmd_key(&expected_uuid);
    let auth_id: [u8; 16] = prefix[0..16].try_into().unwrap();
    if verify_auth_id(&cmd_key, &auth_id).is_err() {
        if let Some(st) = stats {
            st.auth_failed.fetch_add(1, Ordering::Relaxed);
        }
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "VMess UUID auth failed",
        ));
    }
    let conn_nonce: [u8; 8] = prefix[34..42].try_into().unwrap();
    let len_k = vmess_kdf(
        &cmd_key,
        &[b"VMess Header AEAD Key_Length", &auth_id, &conn_nonce],
    );
    let len_iv = vmess_kdf(
        &cmd_key,
        &[b"VMess Header AEAD Nonce_Length", &auth_id, &conn_nonce],
    );
    let mut enc_len = prefix[16..34].to_vec();
    let plain_len = match aes128_open_aad(&len_k[..16], &len_iv[..12], &auth_id, &mut enc_len) {
        Ok(b) => b,
        Err(e) => {
            if let Some(st) = stats {
                st.auth_failed.fetch_add(1, Ordering::Relaxed);
            }
            return Err(e);
        }
    };
    let hdr_len = u16::from_be_bytes([plain_len[0], plain_len[1]]) as usize;
    if !(42..=2048).contains(&hdr_len) {
        if let Some(st) = stats {
            st.auth_failed.fetch_add(1, Ordering::Relaxed);
        }
        return Err(Error::new(ErrorKind::InvalidData, "invalid VMess hdr len"));
    }
    let mut full = Vec::with_capacity(42 + hdr_len + 16);
    full.extend_from_slice(&prefix);
    full.resize(42 + hdr_len + 16, 0);
    stream.read_exact(&mut full[42..]).await?;

    let (ts, req) = match open_vmess_aead_request(&expected_uuid, &full) {
        Ok(v) => v,
        Err(e) => {
            if let Some(st) = stats {
                st.auth_failed.fetch_add(1, Ordering::Relaxed);
            }
            return Err(e);
        }
    };
    if now_unix_secs().abs_diff(ts) > VMESS_MAX_CLOCK_SKEW_SECS {
        if let Some(st) = stats {
            st.auth_failed.fetch_add(1, Ordering::Relaxed);
        }
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "VMess timestamp outside replay window",
        ));
    }

    let mut upstream = match upstream_override {
        Some(sa) => TcpStream::connect(sa).await?,
        None => match req.target {
            TargetAddr::Socket(sa) => TcpStream::connect(sa).await?,
            TargetAddr::Domain(h, p) => TcpStream::connect((h.as_str(), p)).await?,
        },
    };
    let resp_key = sha256_16(&req.body_key);
    let resp_iv = sha256_16(&req.body_iv);
    let resp_hdr = seal_resp_header(&resp_key, &resp_iv, req.resp_auth_v)?;
    stream.write_all(&resp_hdr).await?;
    stream.flush().await?;

    let sec = VmessSecurity::from_wire(req.security);
    let mut enc_key = derive_body_key(&resp_key, sec);
    let mut dec_key = derive_body_key(&req.body_key, sec);
    let mut aead = AeadChunkStream::new(
        stream,
        sec.aead_cipher(),
        &enc_key,
        &dec_key,
        [0u8; 12],
        [0u8; 12],
        Vec::new(),
    )?;
    enc_key.zeroize();
    dec_key.zeroize();
    if let Some(st) = stats {
        st.streams_opened.fetch_add(1, Ordering::Relaxed);
    }
    let _ = copy_bidirectional(&mut aead, &mut upstream).await;
    Ok(())
}

fn aes128_open_aad<'a>(
    key: &[u8],
    iv: &[u8],
    aad: &[u8],
    buf: &'a mut [u8],
) -> Result<&'a [u8], Error> {
    let k = LessSafeKey::new(
        UnboundKey::new(&AES_128_GCM, key).map_err(|_| Error::other("invalid aes128 key"))?,
    );
    let nonce: [u8; 12] = iv.try_into().map_err(|_| Error::other("invalid iv len"))?;
    k.open_in_place(Nonce::assume_unique_for_key(nonce), Aad::from(aad), buf)
        .map(|s| &*s)
        .map_err(|_| Error::new(ErrorKind::PermissionDenied, "vmess len open failed"))
}
