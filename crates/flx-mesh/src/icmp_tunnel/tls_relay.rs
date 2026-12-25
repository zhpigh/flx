//! Real TLS/443 DERP-equivalent relay server (`tokio-rustls` + `rustls`, zero `unsafe`)
//! carrying E2EE ChaCha20-Poly1305 Mesh packets (including IPv4/ICMP) when direct UDP P2P
//! is blocked by symmetric NAT, CGNAT, or strict enterprise firewalls.

use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flx_core::VecMap;
use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_rustls::TlsAcceptor;

use crate::derp_client::verify_derp_auth_sig;
use crate::derp_state::{DerpFrame, MAX_DERP_FRAME_BYTES};

#[allow(deprecated)]
pub(crate) fn ring_crypto_provider() -> Arc<rustls::crypto::CryptoProvider> {
    // Intentionally use rustls `ring` provider (Apache-2.0/ISC, compact binary, zero CMake).
    Arc::new(rustls::crypto::ring::default_provider())
}

pub(crate) async fn read_frame_async<R: AsyncRead + Unpin>(
    rd: &mut R,
    wait: Duration,
) -> Result<DerpFrame, Error> {
    let mut len_buf = [0u8; 4];
    timeout(wait, rd.read_exact(&mut len_buf))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "TLS DERP read timed out"))??;
    let body_len = u32::from_be_bytes(len_buf) as usize;
    if !(6..=MAX_DERP_FRAME_BYTES).contains(&body_len) {
        return Err(Error::new(ErrorKind::InvalidData, "TLS DERP frame bounds"));
    }
    let mut body = vec![0u8; body_len];
    timeout(wait, rd.read_exact(&mut body))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "TLS DERP body timed out"))??;
    DerpFrame::decode_body(&body)
}

struct TlsPeerSlot {
    conn_id: u64,
    tx: mpsc::Sender<Vec<u8>>,
    stop_tx: watch::Sender<bool>,
}

#[derive(Default)]
struct TlsRelayInner {
    peers: VecMap<[u8; 32], TlsPeerSlot>,
    next_conn_id: u64,
    forwarded_packets: u64,
    forwarded_bytes: u64,
}

/// Real TLS/443-compatible DERP relay server forwarding opaque E2EE ciphertext between peers.
pub struct TlsMeshRelayServer {
    listen_addr: SocketAddr,
    region_id: u16,
    inner: Arc<Mutex<TlsRelayInner>>,
    task: JoinHandle<()>,
}

impl std::fmt::Debug for TlsMeshRelayServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TlsMeshRelayServer")
            .field("listen_addr", &self.listen_addr)
            .field("region_id", &self.region_id)
            .finish()
    }
}

impl TlsMeshRelayServer {
    /// Start a real TLS DERP relay server bound to `listen_addr` using `cert_chain` and `key`.
    pub async fn start(
        listen_addr: SocketAddr,
        region_id: u16,
        cert_chain: Vec<CertificateDer<'static>>,
        key: PrivateKeyDer<'static>,
        mut shutdown_rx: watch::Receiver<bool>,
    ) -> Result<Self, Error> {
        let server_cfg = ServerConfig::builder_with_provider(ring_crypto_provider())
            .with_safe_default_protocol_versions()
            .map_err(|e| Error::other(format!("rustls versions: {e}")))?
            .with_no_client_auth()
            .with_single_cert(cert_chain, key)
            .map_err(|e| Error::new(ErrorKind::InvalidInput, format!("rustls cert: {e}")))?;

        let acceptor = TlsAcceptor::from(Arc::new(server_cfg));
        let listener = TcpListener::bind(listen_addr).await?;
        let bound_addr = listener.local_addr()?;
        let inner = Arc::new(Mutex::new(TlsRelayInner::default()));
        let inner_bg = Arc::clone(&inner);

        let task = flx_core::spawn_boxed(async move {
            let mut conns: Vec<JoinHandle<()>> = Vec::new();
            loop {
                if *shutdown_rx.borrow() {
                    break;
                }
                tokio::select! {
                    biased;
                    _ = shutdown_rx.changed() => break,
                    accepted = listener.accept() => {
                        let Ok((tcp, _)) = accepted else { break };
                        conns.retain(|h| !h.is_finished());
                        let acc = acceptor.clone();
                        let st = Arc::clone(&inner_bg);
                        let stop = shutdown_rx.clone();
                        conns.push(flx_core::spawn_boxed(async move {
                            let _ = tcp.set_nodelay(true);
                            if let Ok(tls) = timeout(Duration::from_secs(5), acc.accept(tcp)).await
                                && let Ok(stream) = tls
                            {
                                handle_tls_peer(stream, region_id, st, stop).await;
                            }
                        }));
                    }
                }
            }
            for h in conns {
                let _ = h.await;
            }
        });

        Ok(Self {
            listen_addr: bound_addr,
            region_id,
            inner,
            task,
        })
    }

    pub fn listen_addr(&self) -> SocketAddr {
        self.listen_addr
    }

    pub fn forwarded_packets(&self) -> u64 {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .forwarded_packets
    }

    pub fn forwarded_bytes(&self) -> u64 {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .forwarded_bytes
    }

    pub async fn join(self) -> Result<(), Error> {
        self.task
            .await
            .map_err(|e| Error::other(format!("tls relay join: {e}")))
    }
}

async fn handle_tls_peer<S: AsyncRead + AsyncWrite + Unpin + Send + 'static>(
    stream: S,
    region_id: u16,
    inner: Arc<Mutex<TlsRelayInner>>,
    mut global_stop: watch::Receiver<bool>,
) {
    let (mut rd, mut wr) = tokio::io::split(stream);
    let mut challenge = [0u8; 32];
    if getrandom::fill(&mut challenge).is_err() {
        return;
    }
    let Ok(chal_wire) = (DerpFrame::AuthChallenge {
        server_region_id: region_id,
        challenge,
    })
    .encode() else {
        return;
    };
    if wr.write_all(&chal_wire).await.is_err() {
        return;
    }
    let Ok(DerpFrame::RegisterAuth {
        peer_key,
        region_id: req_region,
        signer_pubkey,
        signature,
    }) = read_frame_async(&mut rd, Duration::from_secs(5)).await
    else {
        return;
    };
    if !verify_derp_auth_sig(
        &signer_pubkey,
        req_region,
        &challenge,
        &peer_key,
        &signature,
    ) {
        return;
    }

    let (tx, mut rx) = mpsc::channel::<Vec<u8>>(128);
    let (peer_stop_tx, mut peer_stop_rx) = watch::channel(false);
    let conn_id = {
        let mut g = inner.lock().unwrap_or_else(|e| e.into_inner());
        g.next_conn_id = g.next_conn_id.saturating_add(1);
        let id = g.next_conn_id;
        if let Some(prev) = g.peers.insert(
            peer_key,
            TlsPeerSlot {
                conn_id: id,
                tx: tx.clone(),
                stop_tx: peer_stop_tx,
            },
        ) {
            let _ = prev.stop_tx.send(true);
        }
        id
    };

    if let Ok(ack) = (DerpFrame::RegisterAck {
        accepted: true,
        server_region_id: region_id,
        reason_code: 0,
    })
    .encode()
    {
        let _ = tx.try_send(ack);
    }

    let mut wr_gstop = global_stop.clone();
    let mut wr_pstop = peer_stop_rx.clone();
    let writer = flx_core::spawn_boxed(async move {
        loop {
            tokio::select! {
                biased;
                _ = wr_gstop.changed() => break,
                _ = wr_pstop.changed() => break,
                msg = rx.recv() => {
                    let Some(wire) = msg else { break };
                    if wr.write_all(&wire).await.is_err() {
                        break;
                    }
                }
            }
        }
    });

    loop {
        if *global_stop.borrow() || *peer_stop_rx.borrow() {
            break;
        }
        let frame = tokio::select! {
            biased;
            _ = global_stop.changed() => break,
            _ = peer_stop_rx.changed() => break,
            res = read_frame_async(&mut rd, Duration::from_secs(60)) => match res {
                Ok(f) => f,
                Err(_) => break,
            }
        };
        match frame {
            DerpFrame::SendPacket {
                dst_peer,
                ciphertext,
            } => {
                let len = ciphertext.len() as u64;
                if let Ok(wire) = (DerpFrame::RecvPacket {
                    src_peer: peer_key,
                    ciphertext,
                })
                .encode()
                {
                    let target = inner
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .peers
                        .get(&dst_peer)
                        .map(|s| s.tx.clone());
                    if let Some(dst_tx) = target
                        && dst_tx.try_send(wire).is_ok()
                    {
                        let mut g = inner.lock().unwrap_or_else(|e| e.into_inner());
                        g.forwarded_packets = g.forwarded_packets.saturating_add(1);
                        g.forwarded_bytes = g.forwarded_bytes.saturating_add(len);
                    }
                }
            }
            DerpFrame::KeepAlive { nonce } => {
                if let Ok(w) = (DerpFrame::KeepAliveAck { nonce }).encode() {
                    let _ = tx.try_send(w);
                }
            }
            _ => {}
        }
    }

    drop(tx);
    {
        let mut g = inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.peers.get(&peer_key).is_some_and(|s| s.conn_id == conn_id) {
            g.peers.remove(&peer_key);
        }
    }
    let _ = writer.await;
}
