use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use flx_core::OutboundProtocol;
use flx_core::outbound::{BoxFuture, BoxedStream};
use flx_core::{Outbound, OutboundError, TargetAddr, Transport};
use sha2::{Digest, Sha224};
use tokio::io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;

use crate::addr::{encode_socks5_addr, read_socks5_addr};
use crate::transport::{TlsConfig, TlsTransport, build_tls_server_config};

const TROJAN_CMD_CONNECT: u8 = 0x01;
const TROJAN_HASH_HEX_LEN: usize = 56;

/// Compute the 56-byte lowercase hex `SHA-224(password)` authentication token required by Trojan.
pub fn trojan_password_hash(password: &str) -> String {
    let digest = Sha224::digest(password.as_bytes());
    let mut out = String::with_capacity(TROJAN_HASH_HEX_LEN);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Real Trojan-over-TLS outbound adapter (`SHA224(pw) + CRLF + CMD + SOCKS5_ADDR + CRLF + payload`).
#[derive(Debug)]
pub struct TrojanOutbound {
    name: String,
    server: TargetAddr,
    password_hash: String,
    transport: Arc<dyn Transport>,
}

impl TrojanOutbound {
    pub fn over_tls(
        name: impl Into<String>,
        server: TargetAddr,
        password: &str,
        tls: TlsConfig,
    ) -> Self {
        Self::with_transport(
            name,
            server,
            password,
            Arc::new(TlsTransport::over_tcp(tls)),
        )
    }

    pub fn with_transport(
        name: impl Into<String>,
        server: TargetAddr,
        password: &str,
        transport: Arc<dyn Transport>,
    ) -> Self {
        Self {
            name: name.into(),
            server,
            password_hash: trojan_password_hash(password),
            transport,
        }
    }
}

impl Outbound for TrojanOutbound {
    fn name(&self) -> &str {
        &self.name
    }

    fn protocol(&self) -> OutboundProtocol {
        OutboundProtocol::Trojan
    }

    fn connect<'a>(
        &'a self,
        target: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            let mut stream = self.transport.dial(&self.server).await?;
            let mut header = Vec::with_capacity(96);
            header.extend_from_slice(self.password_hash.as_bytes());
            header.extend_from_slice(b"\r\n");
            header.push(TROJAN_CMD_CONNECT);
            encode_socks5_addr(target, &mut header)?;
            header.extend_from_slice(b"\r\n");
            stream.write_all(&header).await?;
            stream.flush().await?;
            Ok(stream)
        })
    }
}

/// Live counters emitted by `TrojanServer` for zero-mock loopback verification.
#[derive(Debug, Default)]
pub struct TrojanServerStats {
    pub auth_ok: AtomicU64,
    pub auth_failed: AtomicU64,
    pub streams_opened: AtomicU64,
}

/// Real local Trojan-over-TLS server for loopback E2E tests.
#[derive(Debug)]
pub struct TrojanServer {
    pub listen_addr: SocketAddr,
    pub stats: Arc<TrojanServerStats>,
    shutdown_tx: Option<oneshot::Sender<()>>,
    join: JoinHandle<()>,
}

impl TrojanServer {
    pub async fn bind(
        bind_addr: SocketAddr,
        password: &str,
        cert_der: Vec<u8>,
        key_der: Vec<u8>,
    ) -> Result<Self, OutboundError> {
        Self::bind_with_upstream_override(bind_addr, password, cert_der, key_der, vec![], None)
            .await
    }

    pub async fn bind_with_upstream_override(
        bind_addr: SocketAddr,
        password: &str,
        cert_der: Vec<u8>,
        key_der: Vec<u8>,
        alpn: Vec<Vec<u8>>,
        upstream_override: Option<SocketAddr>,
    ) -> Result<Self, OutboundError> {
        let server_cfg = build_tls_server_config(vec![cert_der], key_der, alpn)?;
        let acceptor = TlsAcceptor::from(Arc::new(server_cfg));
        let listener = TcpListener::bind(bind_addr).await?;
        let listen_addr = listener.local_addr()?;
        let expected_hash = Arc::new(trojan_password_hash(password));
        let stats = Arc::new(TrojanServerStats::default());
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel();

        let stats_loop = Arc::clone(&stats);
        let join = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => break,
                    res = listener.accept() => {
                        if let Ok((tcp, _)) = res {
                            let acc = acceptor.clone();
                            let hash = Arc::clone(&expected_hash);
                            let st = Arc::clone(&stats_loop);
                            tokio::spawn(async move {
                                let _ = handle_trojan_client(tcp, acc, &hash, upstream_override, &st).await;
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

async fn handle_trojan_client(
    tcp: TcpStream,
    acceptor: TlsAcceptor,
    expected_hash: &str,
    upstream_override: Option<SocketAddr>,
    stats: &TrojanServerStats,
) -> std::io::Result<()> {
    let mut tls = acceptor.accept(tcp).await?;
    let mut hash_buf = [0u8; TROJAN_HASH_HEX_LEN];
    tls.read_exact(&mut hash_buf).await?;
    if !constant_time_eq(&hash_buf, expected_hash.as_bytes()) {
        stats.auth_failed.fetch_add(1, Ordering::Relaxed);
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "Trojan SHA-224 password hash mismatch",
        ));
    }
    stats.auth_ok.fetch_add(1, Ordering::Relaxed);
    let mut crlf = [0u8; 2];
    tls.read_exact(&mut crlf).await?;
    if &crlf != b"\r\n" {
        return Err(Error::new(ErrorKind::InvalidData, "missing Trojan CRLF"));
    }
    let mut cmd = [0u8; 1];
    tls.read_exact(&mut cmd).await?;
    if cmd[0] != TROJAN_CMD_CONNECT {
        return Err(Error::new(
            ErrorKind::Unsupported,
            format!("unsupported Trojan cmd 0x{:02x}", cmd[0]),
        ));
    }
    let target = read_socks5_addr(&mut tls).await?;
    tls.read_exact(&mut crlf).await?;
    if &crlf != b"\r\n" {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "missing Trojan trailing CRLF",
        ));
    }

    let mut upstream = match upstream_override {
        Some(sa) => TcpStream::connect(sa).await?,
        None => match target {
            TargetAddr::Socket(sa) => TcpStream::connect(sa).await?,
            TargetAddr::Domain(h, p) => TcpStream::connect((h.as_str(), p)).await?,
        },
    };
    stats.streams_opened.fetch_add(1, Ordering::Relaxed);
    let _ = copy_bidirectional(&mut tls, &mut upstream).await;
    Ok(())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}
