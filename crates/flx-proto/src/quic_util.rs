use std::fmt;
use std::io::Error;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use flx_core::{OutboundError, TargetAddr};
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use quinn::{
    ClientConfig, Connection, Endpoint, RecvStream, SendStream, ServerConfig, TransportConfig,
};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use crate::transport::{
    BootstrapResolver, MAX_BOOTSTRAP_CANDIDATES, TlsConfig, build_tls_client_config,
    build_tls_server_config, is_public_domain,
};

const QUIC_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Combined `quinn::SendStream` + `quinn::RecvStream` implementing `AsyncRead + AsyncWrite + Unpin`.
pub struct QuicBidiStream {
    pub send: SendStream,
    pub recv: RecvStream,
}

impl fmt::Debug for QuicBidiStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QuicBidiStream").finish_non_exhaustive()
    }
}

impl QuicBidiStream {
    pub fn new(send: SendStream, recv: RecvStream) -> Self {
        Self { send, recv }
    }
}

impl AsyncRead for QuicBidiStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<Result<(), Error>> {
        Pin::new(&mut self.recv).poll_read(cx, buf)
    }
}

impl AsyncWrite for QuicBidiStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<Result<usize, Error>> {
        Pin::new(&mut self.send)
            .poll_write(cx, buf)
            .map_err(Error::other)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Error>> {
        Pin::new(&mut self.send).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Error>> {
        Pin::new(&mut self.send).poll_shutdown(cx)
    }
}

/// Build a `quinn::ClientConfig` with datagrams enabled and explicit ALPN via `ring`.
pub fn build_quic_client_config(tls: &TlsConfig) -> Result<ClientConfig, OutboundError> {
    let rustls_cfg = build_tls_client_config(tls)?;
    let quic_crypto = QuicClientConfig::try_from(Arc::new(rustls_cfg))
        .map_err(|e| OutboundError::HandshakeFailed(format!("QUIC client TLS config: {e}")))?;
    let mut cfg = ClientConfig::new(Arc::new(quic_crypto));
    let mut transport = TransportConfig::default();
    transport.datagram_receive_buffer_size(Some(65_536));
    transport.datagram_send_buffer_size(65_536);
    cfg.transport_config(Arc::new(transport));
    Ok(cfg)
}

/// Build a `quinn::ServerConfig` with datagrams enabled and explicit ALPN via `ring`.
pub fn build_quic_server_config(
    cert_der: Vec<u8>,
    key_der: Vec<u8>,
    alpn: Vec<Vec<u8>>,
) -> Result<ServerConfig, OutboundError> {
    let rustls_cfg = build_tls_server_config(vec![cert_der], key_der, alpn)?;
    let quic_crypto = QuicServerConfig::try_from(Arc::new(rustls_cfg))
        .map_err(|e| OutboundError::HandshakeFailed(format!("QUIC server TLS config: {e}")))?;
    let mut cfg = ServerConfig::with_crypto(Arc::new(quic_crypto));
    let mut transport = TransportConfig::default();
    transport.datagram_receive_buffer_size(Some(65_536));
    transport.datagram_send_buffer_size(65_536);
    cfg.transport_config(Arc::new(transport));
    Ok(cfg)
}

/// Create a local client `quinn::Endpoint` bound to `127.0.0.1:0` or `[::]:0`.
pub fn create_client_endpoint(server_addr: SocketAddr) -> Result<Endpoint, OutboundError> {
    let bind: SocketAddr = if server_addr.is_ipv6() {
        ([0, 0, 0, 0, 0, 0, 0, 0], 0).into()
    } else {
        ([0, 0, 0, 0], 0).into()
    };
    Endpoint::client(bind).map_err(OutboundError::Io)
}

/// Resolve a `TargetAddr` (socket or domain) into a concrete `SocketAddr` via async DNS lookup.
pub async fn resolve_target_socket_addr(target: &TargetAddr) -> Result<SocketAddr, OutboundError> {
    match target {
        TargetAddr::Socket(sa) => Ok(*sa),
        TargetAddr::Domain(host, port) => {
            if let Ok(ip) = host.parse::<IpAddr>() {
                return Ok(SocketAddr::new(ip, *port));
            }
            let mut addrs = tokio::net::lookup_host((host.as_str(), *port))
                .await
                .map_err(OutboundError::Io)?;
            // Prefer IPv4 when available for local loopback/QUIC parity, else first resolved addr
            let mut first_v6 = None;
            for sa in &mut addrs {
                if sa.is_ipv4() {
                    return Ok(sa);
                }
                if first_v6.is_none() {
                    first_v6 = Some(sa);
                }
            }
            first_v6.ok_or_else(|| {
                OutboundError::HandshakeFailed(format!(
                    "DNS lookup returned no addresses for {host}:{port}"
                ))
            })
        }
    }
}

/// Dial a QUIC endpoint with optional `BootstrapResolver` anti-DNS-pollution failover.
///
/// Enforces full TLS certificate verification (`PinnedCertVerifier` / WebPKI + SNI) on every candidate.
pub async fn connect_quic_with_bootstrap(
    server: &TargetAddr,
    tls: &TlsConfig,
    bootstrap: Option<&BootstrapResolver>,
) -> Result<(Endpoint, Connection), OutboundError> {
    let client_cfg = build_quic_client_config(tls)?;
    if let (Some(resolver), TargetAddr::Domain(host, port)) = (bootstrap, server)
        && is_public_domain(host)
    {
        let mut tried = Vec::new();
        let mut last_err: Option<OutboundError> = None;
        for sa in resolver.initial_candidates(host, *port).await {
            if tried.len() >= MAX_BOOTSTRAP_CANDIDATES {
                break;
            }
            tried.push(sa.ip());
            match try_quic_candidate(sa, &tls.sni, client_cfg.clone()).await {
                Ok(pair) => {
                    resolver.record_success(host, sa.ip());
                    return Ok(pair);
                }
                Err(err) => {
                    resolver.invalidate_if_matches(host, sa.ip());
                    last_err = Some(err);
                }
            }
        }
        for sa in resolver
            .bootstrap_candidates(host, *port, &tried, MAX_BOOTSTRAP_CANDIDATES)
            .await
        {
            tried.push(sa.ip());
            match try_quic_candidate(sa, &tls.sni, client_cfg.clone()).await {
                Ok(pair) => {
                    resolver.record_success(host, sa.ip());
                    return Ok(pair);
                }
                Err(err) => {
                    last_err = Some(err);
                }
            }
        }
        return Err(last_err.unwrap_or_else(|| {
            OutboundError::HandshakeFailed(format!(
                "no reachable QUIC IP candidates for {host}:{port}"
            ))
        }));
    }

    let server_addr = resolve_target_socket_addr(server).await?;
    try_quic_candidate(server_addr, &tls.sni, client_cfg).await
}

async fn try_quic_candidate(
    server_addr: SocketAddr,
    sni: &str,
    client_cfg: ClientConfig,
) -> Result<(Endpoint, Connection), OutboundError> {
    let mut endpoint = create_client_endpoint(server_addr)?;
    endpoint.set_default_client_config(client_cfg);
    let connecting = endpoint
        .connect(server_addr, sni)
        .map_err(|e| OutboundError::HandshakeFailed(e.to_string()))?;
    let conn = tokio::time::timeout(QUIC_CONNECT_TIMEOUT, connecting)
        .await
        .map_err(|_| {
            OutboundError::HandshakeFailed(format!("QUIC connect timeout: {server_addr}"))
        })?
        .map_err(|e| OutboundError::HandshakeFailed(format!("QUIC connect: {e}")))?;
    Ok((endpoint, conn))
}
