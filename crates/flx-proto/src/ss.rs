use std::net::SocketAddr;
use std::sync::Arc;

use flx_core::OutboundProtocol;
use flx_core::outbound::{BoxFuture, BoxedStream, TcpTransport};
use flx_core::{Outbound, OutboundError, TargetAddr, Transport};
use tokio::io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::addr::{decode_socks5_addr_slice, encode_socks5_addr, fill_random};
use crate::aead::{AeadChunkStream, AeadCipher, evp_bytes_to_key, hkdf_sha1_subkey};

/// Legacy Shadowsocks AEAD (`aes-128-gcm`, `aes-256-gcm`, `chacha20-poly1305`) outbound.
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
            crate::aead::increment_nonce_le(&mut enc_nonce);
            self.cipher
                .seal_in_place(&enc_key, enc_nonce, &mut addr_buf)?;
            crate::aead::increment_nonce_le(&mut enc_nonce);

            stream.write_all(&len_block).await?;
            stream.write_all(&addr_buf).await?;
            stream.flush().await?;

            // Read server response salt and derive decryption subkey
            let mut resp_salt = vec![0u8; salt_len];
            stream.read_exact(&mut resp_salt).await?;
            let dec_key = hkdf_sha1_subkey(&self.master_key, &resp_salt, self.cipher.key_len())?;

            let aead_stream = AeadChunkStream::new(
                stream,
                self.cipher,
                &enc_key,
                &dec_key,
                enc_nonce,
                [0u8; 12],
                Vec::new(),
            )?;
            Ok(Box::new(aead_stream) as BoxedStream)
        })
    }
}

/// Live local Shadowsocks AEAD server for real loopback E2E testing and relay duties.
#[derive(Debug)]
pub struct ShadowsocksServer {
    pub listen_addr: SocketAddr,
    shutdown_tx: Option<oneshot::Sender<()>>,
    join: JoinHandle<()>,
}

impl ShadowsocksServer {
    pub async fn bind(
        bind_addr: SocketAddr,
        cipher: AeadCipher,
        password: &str,
    ) -> std::io::Result<Self> {
        let listener = TcpListener::bind(bind_addr).await?;
        let listen_addr = listener.local_addr()?;
        let master_key = Arc::new(evp_bytes_to_key(password.as_bytes(), cipher.key_len()));
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel();
        let join = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => break,
                    res = listener.accept() => {
                        if let Ok((stream, _)) = res {
                            let mk = Arc::clone(&master_key);
                            tokio::spawn(async move {
                                let _ = handle_ss_client(stream, cipher, &mk).await;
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

async fn handle_ss_client(
    mut stream: TcpStream,
    cipher: AeadCipher,
    master_key: &[u8],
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
    let mut upstream = match target {
        TargetAddr::Socket(sa) => TcpStream::connect(sa).await?,
        TargetAddr::Domain(h, p) => TcpStream::connect((h.as_str(), p)).await?,
    };
    if consumed < first.len() {
        upstream.write_all(&first[consumed..]).await?;
    }
    let _ = copy_bidirectional(&mut aead_stream, &mut upstream).await;
    Ok(())
}
