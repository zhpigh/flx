use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flx_core::TargetAddr;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::addr::{decode_socks5_addr_slice, fill_random};
use crate::aead::{AEAD_TAG_LEN, AeadCipher, MAX_CHUNK_PAYLOAD, increment_nonce_le};
use crate::ss2022::{
    SS2022_MAX_VAR_HDR_LEN, SS2022_TYPE_CLIENT, SS2022_TYPE_SERVER, SaltReplayCache, Ss2022Cipher,
    derive_ss2022_subkey, unix_now_secs,
};

/// Live counters emitted by `Ss2022Server` for zero-mock loopback verification.
#[derive(Debug, Default)]
pub struct Ss2022ServerStats {
    pub auth_ok: AtomicU64,
    pub auth_failed: AtomicU64,
    pub replay_rejected: AtomicU64,
    pub streams_opened: AtomicU64,
}

/// Real local SS2022 server enforcing timestamp window, salt replay rejection,
/// 96-bit nonce fail-closed, and immediate bilateral teardown (`try_join!`) on AEAD error.
#[derive(Debug)]
pub struct Ss2022Server {
    pub listen_addr: SocketAddr,
    pub stats: Arc<Ss2022ServerStats>,
    replay_rejections: Arc<Mutex<u64>>,
    shutdown_tx: Option<oneshot::Sender<()>>,
    join: JoinHandle<()>,
}

impl Ss2022Server {
    pub async fn bind(
        bind_addr: SocketAddr,
        cipher: Ss2022Cipher,
        psk: Vec<u8>,
    ) -> std::io::Result<Self> {
        Self::bind_with_upstream_override(bind_addr, cipher, psk, None).await
    }

    pub async fn bind_with_upstream_override(
        bind_addr: SocketAddr,
        cipher: Ss2022Cipher,
        psk: Vec<u8>,
        upstream_override: Option<SocketAddr>,
    ) -> std::io::Result<Self> {
        if psk.len() != cipher.key_len() {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                format!(
                    "SS2022 server PSK length mismatch: expected {}, got {}",
                    cipher.key_len(),
                    psk.len()
                ),
            ));
        }
        let listener = TcpListener::bind(bind_addr).await?;
        let listen_addr = listener.local_addr()?;
        let psk = Arc::new(psk);
        let cache = Arc::new(Mutex::new(SaltReplayCache::new(4096)));
        let stats = Arc::new(Ss2022ServerStats::default());
        let replay_rejections = Arc::new(Mutex::new(0u64));
        let rej_clone = Arc::clone(&replay_rejections);
        let stats_loop = Arc::clone(&stats);
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel();

        let join = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => break,
                    res = listener.accept() => {
                        if let Ok((stream, _)) = res {
                            let psk_c = Arc::clone(&psk);
                            let cache_c = Arc::clone(&cache);
                            let rej_c = Arc::clone(&rej_clone);
                            let st_c = Arc::clone(&stats_loop);
                            tokio::spawn(async move {
                                if let Err(err) = handle_ss2022_client(
                                    stream,
                                    cipher,
                                    &psk_c,
                                    &cache_c,
                                    upstream_override,
                                    &st_c,
                                ).await {
                                    match err.kind() {
                                        ErrorKind::PermissionDenied => {
                                            st_c.replay_rejected.fetch_add(1, Ordering::Relaxed);
                                            if let Ok(mut guard) = rej_c.lock() {
                                                *guard += 1;
                                            }
                                        }
                                        ErrorKind::InvalidData => {
                                            st_c.auth_failed.fetch_add(1, Ordering::Relaxed);
                                        }
                                        _ => {}
                                    }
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
            replay_rejections,
            shutdown_tx: Some(shutdown_tx),
            join,
        })
    }

    pub fn replay_rejection_count(&self) -> u64 {
        self.replay_rejections.lock().map(|g| *g).unwrap_or(0)
    }

    pub async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        let _ = self.join.await;
    }
}

const SS2022_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

async fn read_ss2022_handshake(
    stream: &mut TcpStream,
    cipher: Ss2022Cipher,
    psk: &[u8],
    cache: &Mutex<SaltReplayCache>,
) -> std::io::Result<(Vec<u8>, Vec<u8>, [u8; 12], TargetAddr, Vec<u8>)> {
    let key_len = cipher.key_len();
    let aead = cipher.as_aead();

    let mut req_salt = vec![0u8; key_len];
    stream.read_exact(&mut req_salt).await?;
    let req_subkey = derive_ss2022_subkey(psk, &req_salt, key_len);

    let mut fixed_hdr = vec![0u8; 11 + AEAD_TAG_LEN];
    stream.read_exact(&mut fixed_hdr).await?;
    let mut dec_nonce = [0u8; 12];
    let plain_fixed = aead.open_in_place(&req_subkey, dec_nonce, &mut fixed_hdr)?;
    increment_nonce_le(&mut dec_nonce)?;

    if plain_fixed[0] != SS2022_TYPE_CLIENT {
        return Err(Error::new(ErrorKind::InvalidData, "invalid SS2022 type"));
    }
    let ts = u64::from_be_bytes(plain_fixed[1..9].try_into().unwrap());
    let var_len = u16::from_be_bytes([plain_fixed[9], plain_fixed[10]]) as usize;
    if var_len > SS2022_MAX_VAR_HDR_LEN {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "SS2022 var_hdr_len exceeds maximum",
        ));
    }

    {
        let mut guard = cache
            .lock()
            .map_err(|_| Error::other("replay cache poisoned"))?;
        guard.check_and_insert(&req_salt, ts, unix_now_secs())?;
    }

    let mut var_buf = vec![0u8; var_len + AEAD_TAG_LEN];
    stream.read_exact(&mut var_buf).await?;
    let plain_var = aead.open_in_place(&req_subkey, dec_nonce, &mut var_buf)?;
    increment_nonce_le(&mut dec_nonce)?;

    let (target, consumed) = decode_socks5_addr_slice(plain_var)?;
    if consumed + 2 > plain_var.len() {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "truncated SS2022 padding len",
        ));
    }
    let pad_len = u16::from_be_bytes([plain_var[consumed], plain_var[consumed + 1]]) as usize;
    let init_payload_start = consumed
        .checked_add(2)
        .and_then(|v| v.checked_add(pad_len))
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, "SS2022 padding overflow"))?;
    if init_payload_start > plain_var.len() {
        return Err(Error::new(ErrorKind::InvalidData, "invalid SS2022 padding"));
    }
    let initial_payload = plain_var[init_payload_start..].to_vec();
    Ok((req_salt, req_subkey, dec_nonce, target, initial_payload))
}

async fn handle_ss2022_client(
    mut stream: TcpStream,
    cipher: Ss2022Cipher,
    psk: &[u8],
    cache: &Mutex<SaltReplayCache>,
    upstream_override: Option<SocketAddr>,
    stats: &Ss2022ServerStats,
) -> std::io::Result<()> {
    let key_len = cipher.key_len();
    let aead = cipher.as_aead();
    let (req_salt, req_subkey, mut dec_nonce, target, initial_payload) = tokio::time::timeout(
        SS2022_HANDSHAKE_TIMEOUT,
        read_ss2022_handshake(&mut stream, cipher, psk, cache),
    )
    .await
    .map_err(|_| Error::new(ErrorKind::TimedOut, "SS2022 handshake timeout"))??;
    stats.auth_ok.fetch_add(1, Ordering::Relaxed);

    let mut resp_salt = vec![0u8; key_len];
    fill_random(&mut resp_salt)?;
    let resp_subkey = derive_ss2022_subkey(psk, &resp_salt, key_len);
    let mut resp_hdr = Vec::with_capacity(11 + key_len + AEAD_TAG_LEN);
    resp_hdr.push(SS2022_TYPE_SERVER);
    resp_hdr.extend_from_slice(&unix_now_secs().to_be_bytes());
    resp_hdr.extend_from_slice(&req_salt);
    resp_hdr.extend_from_slice(&0u16.to_be_bytes());

    let mut enc_nonce = [0u8; 12];
    aead.seal_in_place(&resp_subkey, enc_nonce, &mut resp_hdr)?;
    increment_nonce_le(&mut enc_nonce)?;

    stream.write_all(&resp_salt).await?;
    stream.write_all(&resp_hdr).await?;
    stream.flush().await?;

    let upstream = if let Some(sa) = upstream_override {
        TcpStream::connect(sa).await?
    } else {
        match target {
            TargetAddr::Socket(sa) => TcpStream::connect(sa).await?,
            TargetAddr::Domain(h, p) => TcpStream::connect((h.as_str(), p)).await?,
        }
    };
    stats.streams_opened.fetch_add(1, Ordering::Relaxed);

    let (mut cli_rd, mut cli_wr) = stream.into_split();
    let (mut up_rd, mut up_wr) = upstream.into_split();
    if !initial_payload.is_empty() {
        up_wr.write_all(&initial_payload).await?;
    }

    let c2u = async move {
        loop {
            match read_ss2022_chunk(&mut cli_rd, aead, &req_subkey, &mut dec_nonce).await {
                Ok(chunk) if chunk.is_empty() => break,
                Ok(chunk) => up_wr.write_all(&chunk).await?,
                Err(e) if e.kind() == ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(e),
            }
        }
        let _ = up_wr.shutdown().await;
        Ok::<(), Error>(())
    };

    let u2c = async move {
        let mut buf = vec![0u8; MAX_CHUNK_PAYLOAD];
        loop {
            let n = up_rd.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            write_ss2022_chunk(&mut cli_wr, aead, &resp_subkey, &mut enc_nonce, &buf[..n]).await?;
            cli_wr.flush().await?;
        }
        let _ = cli_wr.shutdown().await;
        Ok::<(), Error>(())
    };

    // Wave 12A/13A fail-closed teardown: `try_join!` cancels & drops sibling half immediately
    // on any AEAD tamper/nonce error so neither client nor upstream leaks an FD.
    tokio::try_join!(c2u, u2c)?;
    Ok(())
}

async fn read_ss2022_chunk<R: AsyncReadExt + Unpin>(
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
            "SS2022 chunk exceeds 0x3FFF cap",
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

async fn write_ss2022_chunk<W: AsyncWriteExt + Unpin>(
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
