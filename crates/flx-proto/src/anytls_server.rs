//! Real local TLS AnyTLS v2 multiplexed server for zero-mock loopback E2E verification.

use std::collections::HashMap;
use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex};

use flx_core::TargetAddr;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;

use crate::addr::read_socks5_addr;
use crate::anytls_wire::{
    AnyTlsCommand, AnyTlsFrame, anytls_password_hash, constant_time_eq_32, parse_settings_map,
    read_anytls_handshake,
};
use crate::transport::build_tls_server_config;

/// Atomic telemetry counters exposed by `AnyTlsServer` for zero-mock E2E assertions.
#[derive(Debug, Default)]
pub struct AnyTlsServerStats {
    pub tls_accepts: AtomicUsize,
    pub auth_ok: AtomicUsize,
    pub auth_failed: AtomicUsize,
    pub streams_opened: AtomicUsize,
    pub waste_frames: AtomicUsize,
    pub heartbeats: AtomicUsize,
}

/// Real local TLS AnyTLS v2 server supporting full 7-byte multiplexed framing & SOCKS5 target dialing.
#[derive(Debug)]
pub struct AnyTlsServer {
    pub listen_addr: SocketAddr,
    pub stats: Arc<AnyTlsServerStats>,
    shutdown_tx: Option<watch::Sender<bool>>,
    join: JoinHandle<()>,
}

impl AnyTlsServer {
    pub async fn bind(
        bind_addr: SocketAddr,
        password: &str,
        cert_der: Vec<u8>,
        key_der: Vec<u8>,
        alpn: Vec<Vec<u8>>,
    ) -> Result<Self, flx_core::OutboundError> {
        Self::bind_internal(bind_addr, password, cert_der, key_der, alpn, None, 2).await
    }

    /// Bind a local TLS AnyTLS v1-only server (no `cmdServerSettings`, no `cmdSYNACK`) for v1/v2 interop tests.
    pub async fn bind_v1(
        bind_addr: SocketAddr,
        password: &str,
        cert_der: Vec<u8>,
        key_der: Vec<u8>,
        alpn: Vec<Vec<u8>>,
    ) -> Result<Self, flx_core::OutboundError> {
        Self::bind_internal(bind_addr, password, cert_der, key_der, alpn, None, 1).await
    }

    /// Bind a local TLS AnyTLS v2 server optionally redirecting dialed targets to a local test upstream.
    pub async fn bind_with_upstream_override(
        bind_addr: SocketAddr,
        password: &str,
        cert_der: Vec<u8>,
        key_der: Vec<u8>,
        alpn: Vec<Vec<u8>>,
        upstream_override: Option<SocketAddr>,
    ) -> Result<Self, flx_core::OutboundError> {
        Self::bind_internal(
            bind_addr,
            password,
            cert_der,
            key_der,
            alpn,
            upstream_override,
            2,
        )
        .await
    }

    async fn bind_internal(
        bind_addr: SocketAddr,
        password: &str,
        cert_der: Vec<u8>,
        key_der: Vec<u8>,
        alpn: Vec<Vec<u8>>,
        upstream_override: Option<SocketAddr>,
        max_protocol_version: u8,
    ) -> Result<Self, flx_core::OutboundError> {
        let server_cfg = build_tls_server_config(vec![cert_der], key_der, alpn)?;
        let acceptor = TlsAcceptor::from(Arc::new(server_cfg));
        let listener = TcpListener::bind(bind_addr).await?;
        let listen_addr = listener.local_addr()?;
        let expected_hash = anytls_password_hash(password);
        let stats = Arc::new(AnyTlsServerStats::default());
        let stats_loop = Arc::clone(&stats);
        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);

        let join = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = shutdown_rx.changed() => break,
                    res = listener.accept() => {
                        match res {
                            Ok((tcp, _)) => {
                                let acc = acceptor.clone();
                                let st = Arc::clone(&stats_loop);
                                let conn_stop = shutdown_rx.clone();
                                tokio::spawn(async move {
                                    let _ = handle_anytls_conn(
                                        tcp,
                                        acc,
                                        expected_hash,
                                        st,
                                        conn_stop,
                                        upstream_override,
                                        max_protocol_version,
                                    )
                                    .await;
                                });
                            }
                            Err(_) => break,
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
            let _ = tx.send(true);
        }
        let _ = self.join.await;
    }
}

async fn handle_anytls_conn(
    tcp: TcpStream,
    acceptor: TlsAcceptor,
    expected_hash: [u8; 32],
    stats: Arc<AnyTlsServerStats>,
    mut stop_rx: watch::Receiver<bool>,
    upstream_override: Option<SocketAddr>,
    max_protocol_version: u8,
) -> std::io::Result<()> {
    let mut tls = acceptor.accept(tcp).await?;
    stats.tls_accepts.fetch_add(1, Ordering::Relaxed);

    let (client_hash, _pad0) = read_anytls_handshake(&mut tls).await?;
    if !constant_time_eq_32(&client_hash, &expected_hash) {
        stats.auth_failed.fetch_add(1, Ordering::Relaxed);
        let _ = AnyTlsFrame::alert("invalid password")
            .write_to(&mut tls)
            .await;
        let _ = tls.flush().await;
        let _ = tls.shutdown().await;
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "AnyTLS SHA-256 password hash mismatch",
        ));
    }
    stats.auth_ok.fetch_add(1, Ordering::Relaxed);

    let (mut reader, mut writer) = tokio::io::split(tls);
    let (out_tx, mut out_rx) = mpsc::channel::<AnyTlsFrame>(256);
    let streams: Arc<StdMutex<HashMap<u32, mpsc::Sender<Vec<u8>>>>> =
        Arc::new(StdMutex::new(HashMap::new()));

    let writer_task = tokio::spawn(async move {
        while let Some(frame) = out_rx.recv().await {
            if frame.write_to(&mut writer).await.is_err() {
                break;
            }
            while let Ok(more) = out_rx.try_recv() {
                if more.write_to(&mut writer).await.is_err() {
                    return;
                }
            }
            if writer.flush().await.is_err() {
                break;
            }
        }
        let _ = writer.shutdown().await;
    });

    let mut peer_version: u8 = 1;
    loop {
        let frame = tokio::select! {
            _ = stop_rx.changed() => break,
            res = AnyTlsFrame::read_from(&mut reader) => match res {
                Ok(f) => f,
                Err(_) => break,
            }
        };
        match frame.cmd {
            AnyTlsCommand::Waste => {
                stats.waste_frames.fetch_add(1, Ordering::Relaxed);
            }
            AnyTlsCommand::Settings => {
                let map = parse_settings_map(&frame.data);
                if let Some(v) = map.get("v").and_then(|s| s.parse::<u8>().ok()) {
                    peer_version = v.min(max_protocol_version);
                }
                if peer_version >= 2 {
                    let _ = out_tx
                        .send(AnyTlsFrame::server_settings(&[("v", "2")]))
                        .await;
                }
            }
            AnyTlsCommand::HeartRequest => {
                stats.heartbeats.fetch_add(1, Ordering::Relaxed);
                let _ = out_tx.send(AnyTlsFrame::heart_response()).await;
            }
            AnyTlsCommand::Syn => {
                let sid = frame.stream_id;
                stats.streams_opened.fetch_add(1, Ordering::Relaxed);
                let (in_tx, in_rx) = mpsc::channel::<Vec<u8>>(64);
                if !frame.data.is_empty() {
                    let _ = in_tx.try_send(frame.data);
                }
                if let Ok(mut guard) = streams.lock() {
                    guard.insert(sid, in_tx);
                }
                let out_clone = out_tx.clone();
                let streams_clone = Arc::clone(&streams);
                let send_ack = peer_version >= 2;
                tokio::spawn(async move {
                    serve_logical_stream(sid, in_rx, out_clone, send_ack, upstream_override).await;
                    if let Ok(mut guard) = streams_clone.lock() {
                        guard.remove(&sid);
                    }
                });
            }
            AnyTlsCommand::Psh => {
                let tx_opt = streams
                    .lock()
                    .ok()
                    .and_then(|guard| guard.get(&frame.stream_id).cloned());
                if let Some(tx) = tx_opt
                    && !frame.data.is_empty()
                    && tx.send(frame.data).await.is_err()
                    && let Ok(mut guard) = streams.lock()
                {
                    guard.remove(&frame.stream_id);
                }
            }
            AnyTlsCommand::Fin => {
                if let Ok(mut guard) = streams.lock() {
                    guard.remove(&frame.stream_id);
                }
            }
            AnyTlsCommand::Alert => break,
            AnyTlsCommand::UpdatePaddingScheme
            | AnyTlsCommand::SynAck
            | AnyTlsCommand::HeartResponse
            | AnyTlsCommand::ServerSettings => {}
        }
    }

    if let Ok(mut guard) = streams.lock() {
        guard.clear();
    }
    drop(out_tx);
    let _ = writer_task.await;
    Ok(())
}

async fn serve_logical_stream(
    sid: u32,
    mut in_rx: mpsc::Receiver<Vec<u8>>,
    out_tx: mpsc::Sender<AnyTlsFrame>,
    send_syn_ack: bool,
    upstream_override: Option<SocketAddr>,
) {
    let (mut pipe_client, mut pipe_writer) = tokio::io::duplex(65_536);
    let pump_in = tokio::spawn(async move {
        while let Some(chunk) = in_rx.recv().await {
            if pipe_writer.write_all(&chunk).await.is_err() {
                break;
            }
        }
        let _ = pipe_writer.shutdown().await;
    });

    let target = match read_socks5_addr(&mut pipe_client).await {
        Ok(addr) => addr,
        Err(e) => {
            if send_syn_ack {
                let _ = out_tx
                    .send(AnyTlsFrame::syn_ack(sid, Some(&e.to_string())))
                    .await;
            }
            let _ = out_tx.send(AnyTlsFrame::fin(sid)).await;
            pump_in.abort();
            return;
        }
    };

    let upstream = match upstream_override {
        Some(sa) => TcpStream::connect(sa).await,
        None => match target {
            TargetAddr::Socket(sa) => TcpStream::connect(sa).await,
            TargetAddr::Domain(ref host, port) => TcpStream::connect((host.as_str(), port)).await,
        },
    };
    let upstream = match upstream {
        Ok(sock) => {
            if send_syn_ack {
                let _ = out_tx.send(AnyTlsFrame::syn_ack(sid, None)).await;
            }
            sock
        }
        Err(e) => {
            if send_syn_ack {
                let _ = out_tx
                    .send(AnyTlsFrame::syn_ack(sid, Some(&e.to_string())))
                    .await;
            }
            let _ = out_tx.send(AnyTlsFrame::fin(sid)).await;
            pump_in.abort();
            return;
        }
    };

    let (mut up_r, mut up_w) = upstream.into_split();
    let up_to_client = tokio::spawn(async move {
        let mut buf = vec![0u8; 16_384];
        loop {
            match up_r.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if out_tx
                        .send(AnyTlsFrame::psh(sid, buf[..n].to_vec()))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
            }
        }
        let _ = out_tx.send(AnyTlsFrame::fin(sid)).await;
    });

    let _ = tokio::io::copy(&mut pipe_client, &mut up_w).await;
    let _ = up_w.shutdown().await;
    let _ = up_to_client.await;
    let _ = pump_in.await;
}
