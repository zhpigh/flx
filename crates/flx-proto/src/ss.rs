use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use flx_core::OutboundProtocol;
use flx_core::outbound::{BoxFuture, BoxedStream, TcpTransport};
use flx_core::{Outbound, OutboundError, TargetAddr, Transport};
use tokio::io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::addr::{decode_socks5_addr_slice, encode_socks5_addr, fill_random};
use crate::aead::{
    AEAD_TAG_LEN, AeadChunkStream, AeadCipher, MAX_CHUNK_PAYLOAD, evp_bytes_to_key,
    hkdf_sha1_subkey, increment_nonce_le,
};

/// Legacy Shadowsocks AEAD (`aes-128-gcm`, `aes-256-gcm`, `chacha20-poly1305`) outbound.
///
/// Defers reading the server's `resp_salt` into `AsyncRead::poll_read` so connections succeed
/// without deadlocking against standard Shadowsocks AEAD servers that emit `resp_salt` lazily
/// only after receiving client request data.
#[derive(Debug)]
pub struct ShadowsocksOutbound {
    name: String,
    server: TargetAddr,
    cipher: AeadCipher,
    master_key: Vec<u8>,
    transport: Arc<dyn Transport>,
}

impl ShadowsocksOutbound {
    pub fn new(
        name: impl Into<String>,
        server: TargetAddr,
        cipher: AeadCipher,
        password: &str,
    ) -> Self {
        Self::with_transport(name, server, cipher, password, Arc::new(TcpTransport))
    }

    pub fn with_transport(
        name: impl Into<String>,
        server: TargetAddr,
        cipher: AeadCipher,
        password: &str,
        transport: Arc<dyn Transport>,
    ) -> Self {
        let master_key = evp_bytes_to_key(password.as_bytes(), cipher.key_len());
        Self {
            name: name.into(),
            server,
            cipher,
            master_key,
            transport,
        }
    }
}

impl Outbound for ShadowsocksOutbound {
    fn name(&self) -> &str {
        &self.name
    }

    fn protocol(&self) -> OutboundProtocol {
        OutboundProtocol::Shadowsocks
    }

    fn connect<'a>(
        &'a self,
        target: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            let mut stream = self.transport.dial(&self.server).await?;
            let salt_len = self.cipher.salt_len();
            let mut req_salt = vec![0u8; salt_len];
            fill_random(&mut req_salt)?;
            let enc_key = hkdf_sha1_subkey(&self.master_key, &req_salt, self.cipher.key_len())?;

            // Send client salt + first encrypted chunk containing target SOCKS5 address
            stream.write_all(&req_salt).await?;
            let mut addr_buf = Vec::with_capacity(64);
            encode_socks5_addr(target, &mut addr_buf)?;

            let mut enc_nonce = [0u8; 12];
            let mut len_block = (addr_buf.len() as u16).to_be_bytes().to_vec();
            self.cipher
                .seal_in_place(&enc_key, enc_nonce, &mut len_block)?;
            increment_nonce_le(&mut enc_nonce)?;
            self.cipher
                .seal_in_place(&enc_key, enc_nonce, &mut addr_buf)?;
            increment_nonce_le(&mut enc_nonce)?;

            stream.write_all(&len_block).await?;
            stream.write_all(&addr_buf).await?;
            stream.flush().await?;

            // Defer reading `resp_salt` to first `AsyncRead::poll_read` (standard SS AEAD interop)
            let aead_stream = AeadChunkStream::new_lazy_ss_salt(
                stream,
                self.cipher,
                &enc_key,
                self.master_key.clone(),
                enc_nonce,
            )?;
            Ok(Box::new(aead_stream) as BoxedStream)
        })
    }
}

/// Live counters emitted by `ShadowsocksServer` for zero-mock loopback verification.
#[derive(Debug, Default)]
pub struct ShadowsocksServerStats {
    pub auth_failed: AtomicU64,
    pub streams_opened: AtomicU64,
}

/// Live local Shadowsocks AEAD server supporting both eager and standard lazy `resp_salt` modes.
#[derive(Debug)]
pub struct ShadowsocksServer {
    pub listen_addr: SocketAddr,
    pub stats: Arc<ShadowsocksServerStats>,
    shutdown_tx: Option<oneshot::Sender<()>>,
    join: JoinHandle<()>,
}

impl ShadowsocksServer {
    /// Bind a local Shadowsocks AEAD server that emits `resp_salt` eagerly after `req_salt`.
    pub async fn bind(
        bind_addr: SocketAddr,
        cipher: AeadCipher,
        password: &str,
    ) -> std::io::Result<Self> {
        Self::bind_with_mode(bind_addr, cipher, password, false).await
    }

    /// Bind a standard Shadowsocks AEAD server that emits `resp_salt` lazily only after receiving
    /// client payload and obtaining the first response bytes from upstream (matches shadowsocks-rust).
    pub async fn bind_lazy(
        bind_addr: SocketAddr,
        cipher: AeadCipher,
        password: &str,
    ) -> std::io::Result<Self> {
        Self::bind_with_mode(bind_addr, cipher, password, true).await
    }

    pub async fn bind_with_mode(
        bind_addr: SocketAddr,
        cipher: AeadCipher,
        password: &str,
        lazy_resp_salt: bool,
    ) -> std::io::Result<Self> {
        Self::bind_with_upstream_override(bind_addr, cipher, password, lazy_resp_salt, None).await
    }

    pub async fn bind_with_upstream_override(
        bind_addr: SocketAddr,
        cipher: AeadCipher,
        password: &str,
        lazy_resp_salt: bool,
        upstream_override: Option<SocketAddr>,
    ) -> std::io::Result<Self> {
        let listener = TcpListener::bind(bind_addr).await?;
        let listen_addr = listener.local_addr()?;
        let master_key = Arc::new(evp_bytes_to_key(password.as_bytes(), cipher.key_len()));
        let stats = Arc::new(ShadowsocksServerStats::default());
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel();
        let stats_loop = Arc::clone(&stats);
        let join = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => break,
                    res = listener.accept() => {
                        if let Ok((stream, _)) = res {
                            let mk = Arc::clone(&master_key);
                            let st = Arc::clone(&stats_loop);
                            tokio::spawn(async move {
                                let res = if lazy_resp_salt {
                                    handle_ss_client_lazy(stream, cipher, &mk, upstream_override, &st).await
                                } else {
                                    handle_ss_client_eager(stream, cipher, &mk, upstream_override, &st).await
                                };
                                if let Err(e) = res
                                    && e.kind() == ErrorKind::InvalidData
                                {
                                    st.auth_failed.fetch_add(1, Ordering::Relaxed);
                                }
                            });
                        } else {
                            break;
                        }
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

async fn handle_ss_client_eager(
    mut stream: TcpStream,
    cipher: AeadCipher,
    master_key: &[u8],
    upstream_override: Option<SocketAddr>,
    stats: &ShadowsocksServerStats,
) -> std::io::Result<()> {
    let salt_len = cipher.salt_len();
    let mut req_salt = vec![0u8; salt_len];
    stream.read_exact(&mut req_salt).await?;
    let dec_key = hkdf_sha1_subkey(master_key, &req_salt, cipher.key_len())?;

    let mut resp_salt = vec![0u8; salt_len];
    fill_random(&mut resp_salt)?;
    let enc_key = hkdf_sha1_subkey(master_key, &resp_salt, cipher.key_len())?;
    stream.write_all(&resp_salt).await?;
    stream.flush().await?;

    let mut aead_stream = AeadChunkStream::new(
        stream,
        cipher,
        &enc_key,
        &dec_key,
        [0u8; 12],
        [0u8; 12],
        Vec::new(),
    )?;

    let mut first = vec![0u8; 512];
    let n = aead_stream.read(&mut first).await?;
    if n == 0 {
        return Ok(());
    }
    first.truncate(n);
    let (target, consumed) = decode_socks5_addr_slice(&first)?;
    let mut upstream = connect_upstream(&target, upstream_override).await?;
    stats.streams_opened.fetch_add(1, Ordering::Relaxed);
    if consumed < first.len() {
        upstream.write_all(&first[consumed..]).await?;
    }
    let _ = copy_bidirectional(&mut aead_stream, &mut upstream).await;
    Ok(())
}

async fn handle_ss_client_lazy(
    stream: TcpStream,
    cipher: AeadCipher,
    master_key: &[u8],
    upstream_override: Option<SocketAddr>,
    stats: &ShadowsocksServerStats,
) -> std::io::Result<()> {
    let salt_len = cipher.salt_len();
    let (mut cli_rd, mut cli_wr) = stream.into_split();
    let mut req_salt = vec![0u8; salt_len];
    cli_rd.read_exact(&mut req_salt).await?;
    let dec_key = hkdf_sha1_subkey(master_key, &req_salt, cipher.key_len())?;
    let mut dec_nonce = [0u8; 12];

    let first = read_aead_chunk(&mut cli_rd, cipher, &dec_key, &mut dec_nonce).await?;
    if first.is_empty() {
        return Ok(());
    }
    let (target, consumed) = decode_socks5_addr_slice(&first)?;
    let upstream = connect_upstream(&target, upstream_override).await?;
    stats.streams_opened.fetch_add(1, Ordering::Relaxed);
    let (mut up_rd, mut up_wr) = upstream.into_split();
    if consumed < first.len() {
        up_wr.write_all(&first[consumed..]).await?;
    }

    let c2u = async {
        loop {
            match read_aead_chunk(&mut cli_rd, cipher, &dec_key, &mut dec_nonce).await {
                Ok(chunk) if chunk.is_empty() => break,
                Ok(chunk) => up_wr.write_all(&chunk).await?,
                Err(e) if e.kind() == ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(e),
            }
        }
        let _ = up_wr.shutdown().await;
        Ok::<(), Error>(())
    };

    let master_owned = master_key.to_vec();
    let u2c = async move {
        let mut buf = vec![0u8; MAX_CHUNK_PAYLOAD];
        let mut enc_state: Option<(Vec<u8>, [u8; 12])> = None;
        loop {
            let n = up_rd.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            if enc_state.is_none() {
                // Standard SS AEAD: emit resp_salt lazily only upon first upstream response bytes
                let mut resp_salt = vec![0u8; salt_len];
                fill_random(&mut resp_salt)?;
                let enc_key = hkdf_sha1_subkey(&master_owned, &resp_salt, cipher.key_len())?;
                cli_wr.write_all(&resp_salt).await?;
                enc_state = Some((enc_key, [0u8; 12]));
            }
            if let Some((ref enc_key, ref mut enc_nonce)) = enc_state {
                write_aead_chunk(&mut cli_wr, cipher, enc_key, enc_nonce, &buf[..n]).await?;
                cli_wr.flush().await?;
            }
        }
        let _ = cli_wr.shutdown().await;
        Ok::<(), Error>(())
    };

    // P1-2: `try_join!` immediately cancels & drops the sibling half on any AEAD/IO error
    // so mid-stream authentication failures tear down both TCP endpoints deterministically.
    tokio::try_join!(c2u, u2c)?;
    Ok(())
}

async fn connect_upstream(
    target: &TargetAddr,
    upstream_override: Option<SocketAddr>,
) -> std::io::Result<TcpStream> {
    if let Some(sa) = upstream_override {
        return TcpStream::connect(sa).await;
    }
    match target {
        TargetAddr::Socket(sa) => TcpStream::connect(sa).await,
        TargetAddr::Domain(h, p) => TcpStream::connect((h.as_str(), *p)).await,
    }
}

async fn read_aead_chunk<R: AsyncReadExt + Unpin>(
    rd: &mut R,
    cipher: AeadCipher,
    dec_key: &[u8],
    dec_nonce: &mut [u8; 12],
) -> std::io::Result<Vec<u8>> {
    let mut len_buf = [0u8; 2 + AEAD_TAG_LEN];
    if let Err(e) = rd.read_exact(&mut len_buf).await {
        if e.kind() == ErrorKind::UnexpectedEof {
            return Ok(Vec::new());
        }
        return Err(e);
    }
    let plain_len = cipher.open_in_place(dec_key, *dec_nonce, &mut len_buf)?;
    increment_nonce_le(dec_nonce)?;
    let payload_len = u16::from_be_bytes([plain_len[0], plain_len[1]]) as usize;
    if payload_len > MAX_CHUNK_PAYLOAD {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "SS AEAD chunk exceeds 0x3FFF cap",
        ));
    }
    let mut body = vec![0u8; payload_len + AEAD_TAG_LEN];
    rd.read_exact(&mut body).await?;
    let plain = cipher.open_in_place(dec_key, *dec_nonce, &mut body)?;
    let n = plain.len();
    increment_nonce_le(dec_nonce)?;
    body.truncate(n);
    Ok(body)
}

async fn write_aead_chunk<W: AsyncWriteExt + Unpin>(
    wr: &mut W,
    cipher: AeadCipher,
    enc_key: &[u8],
    enc_nonce: &mut [u8; 12],
    plaintext: &[u8],
) -> std::io::Result<()> {
    let mut len_block = (plaintext.len() as u16).to_be_bytes().to_vec();
    cipher.seal_in_place(enc_key, *enc_nonce, &mut len_block)?;
    increment_nonce_le(enc_nonce)?;
    let mut body = plaintext.to_vec();
    cipher.seal_in_place(enc_key, *enc_nonce, &mut body)?;
    increment_nonce_le(enc_nonce)?;
    wr.write_all(&len_block).await?;
    wr.write_all(&body).await?;
    Ok(())
}
