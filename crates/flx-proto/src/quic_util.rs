use std::fmt;
use std::io::Error;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use flx_core::OutboundError;
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use quinn::{ClientConfig, Endpoint, RecvStream, SendStream, ServerConfig, TransportConfig};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use crate::transport::{TlsConfig, build_tls_client_config, build_tls_server_config};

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
