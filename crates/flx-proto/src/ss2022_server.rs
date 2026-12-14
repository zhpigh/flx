use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::addr::{decode_socks5_addr_slice, fill_random};
use crate::aead::{AEAD_TAG_LEN, AeadChunkStream, increment_nonce_le};
use crate::ss2022::{
    SS2022_TYPE_CLIENT, SS2022_TYPE_SERVER, SaltReplayCache, Ss2022Cipher, derive_ss2022_subkey,
    unix_now_secs,
};
use flx_core::TargetAddr;

/// Real local SS2022 server enforcing timestamp window & salt replay rejection.
#[derive(Debug)]
pub struct Ss2022Server {
    pub listen_addr: SocketAddr,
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
        let listener = TcpListener::bind(bind_addr).await?;
        let listen_addr = listener.local_addr()?;
        let psk = Arc::new(psk);
        let cache = Arc::new(Mutex::new(SaltReplayCache::new(4096)));
        let replay_rejections = Arc::new(Mutex::new(0u64));
        let rej_clone = Arc::clone(&replay_rejections);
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
                            tokio::spawn(async move {
                                if let Err(err) = handle_ss2022_client(stream, cipher, &psk_c, &cache_c).await
                                    && err.kind() == ErrorKind::PermissionDenied
                                    && let Ok(mut guard) = rej_c.lock()
                                {
                                    *guard += 1;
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

async fn handle_ss2022_client(
    mut stream: TcpStream,
    cipher: Ss2022Cipher,
    psk: &[u8],
    cache: &Mutex<SaltReplayCache>,
) -> std::io::Result<()> {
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
    let init_payload_start = consumed + 2 + pad_len;
    if init_payload_start > plain_var.len() {
        return Err(Error::new(ErrorKind::InvalidData, "invalid SS2022 padding"));
    }
    let initial_payload = plain_var[init_payload_start..].to_vec();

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

    let mut upstream = match target {
        TargetAddr::Socket(sa) => TcpStream::connect(sa).await?,
        TargetAddr::Domain(h, p) => TcpStream::connect((h.as_str(), p)).await?,
    };
    if !initial_payload.is_empty() {
        upstream.write_all(&initial_payload).await?;
    }

    let mut aead_stream = AeadChunkStream::new(
        stream,
        aead,
        &resp_subkey,
        &req_subkey,
        enc_nonce,
        dec_nonce,
        Vec::new(),
    )?;
    let _ = copy_bidirectional(&mut aead_stream, &mut upstream).await;
    Ok(())
}
