//! Cross-platform TLS client config (reusing `flx-proto`'s `BoxedStream` + OS/Android root store)
//! and Android `VpnService.protect` socket helpers for Zero-VPS Serverless Relay & STUN (0 `unsafe`).

use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use flx_core::outbound::BoxedStream;
use flx_proto::transport::{TlsConfig, build_tls_client_config, load_os_pem_root_certs};
use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, RootCertStore};
use tokio::net::{TcpStream, UdpSocket, lookup_host};
use tokio::time::timeout;
use tokio_rustls::TlsConnector;

/// Optional platform socket-protection callback (e.g. Android `VpnService.protect(fd)`)
/// so outbound mesh STUN/UDP/TLS sockets never loop into an active VPN TUN.
pub type SocketProtectFn = Arc<dyn Fn(i32) -> bool + Send + Sync>;

/// Install/construct the `ring` crypto provider for rustls without global mutable state.
pub fn ring_provider() -> Arc<rustls::crypto::CryptoProvider> {
    crate::icmp_tunnel::tls_relay::ring_crypto_provider()
}

/// Load PEM certificates from OS trust stores (macOS, Linux, Android, env vars).
pub fn load_os_root_certs(store: &mut RootCertStore) {
    load_os_pem_root_certs(store);
}

/// Build a rustls `ClientConfig` trusting a single pinned CA certificate (for deterministic tests).
pub fn build_pinned_tls_config(
    ca_der: CertificateDer<'static>,
) -> Result<Arc<ClientConfig>, Error> {
    let mut cfg = TlsConfig::new("");
    cfg.root_certs_der.push(ca_der.to_vec());
    build_tls_client_config(&cfg)
        .map(Arc::new)
        .map_err(|e| Error::new(ErrorKind::InvalidInput, e.to_string()))
}

/// Build a rustls `ClientConfig` loaded from OS trust stores (macOS, Linux, Android, env vars).
pub fn build_public_tls_config() -> Result<Arc<ClientConfig>, Error> {
    let cfg = TlsConfig::new("");
    build_tls_client_config(&cfg)
        .map(Arc::new)
        .map_err(|e| Error::other(e.to_string()))
}

/// Connect a TLS stream wrapped as `flx_core::outbound::BoxedStream` so `flxctl` reuses the
/// exact `tokio_rustls::client::TlsStream<BoxedStream>` monomorphization from `flx-proto`.
pub async fn connect_tls_boxed(
    host: &str,
    port: u16,
    wait: Duration,
    custom_ca: Option<CertificateDer<'static>>,
    protect_fd: Option<&SocketProtectFn>,
) -> Result<BoxedStream, Error> {
    let tls_cfg = match custom_ca {
        Some(ca) => build_pinned_tls_config(ca)?,
        None => build_public_tls_config()?,
    };
    let tcp = connect_protected_tcp(host, port, wait, protect_fd).await?;
    let sni = ServerName::try_from(host.to_string())
        .map_err(|_| Error::new(ErrorKind::InvalidInput, "invalid TLS SNI"))?;
    let boxed_tcp: BoxedStream = Box::new(tcp);
    let tls = timeout(wait, TlsConnector::from(tls_cfg).connect(sni, boxed_tcp))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "TLS handshake timed out"))??;
    Ok(Box::new(tls))
}

/// Bind a UDP socket and apply optional platform socket protection (`VpnService.protect`).
pub async fn bind_protected_udp(
    bind_addr: SocketAddr,
    protect_fd: Option<&SocketProtectFn>,
) -> Result<UdpSocket, Error> {
    let sock = UdpSocket::bind(bind_addr).await?;
    protect_udp_socket(&sock, protect_fd)?;
    Ok(sock)
}

#[cfg(unix)]
fn protect_udp_socket(sock: &UdpSocket, protect_fd: Option<&SocketProtectFn>) -> Result<(), Error> {
    use std::os::fd::AsRawFd;
    if let Some(cb) = protect_fd
        && !cb(sock.as_raw_fd())
    {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "platform protect_fd rejected UDP socket",
        ));
    }
    Ok(())
}

#[cfg(not(unix))]
fn protect_udp_socket(
    _sock: &UdpSocket,
    _protect_fd: Option<&SocketProtectFn>,
) -> Result<(), Error> {
    Ok(())
}

/// Connect a TCP stream with optional pre-connect platform socket protection (`VpnService.protect`).
pub async fn connect_protected_tcp(
    host: &str,
    port: u16,
    wait: Duration,
    protect_fd: Option<&SocketProtectFn>,
) -> Result<TcpStream, Error> {
    let addrs: Vec<SocketAddr> = timeout(wait, lookup_host((host, port)))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, format!("DNS lookup timed out: {host}")))??
        .collect();
    if addrs.is_empty() {
        return Err(Error::new(
            ErrorKind::NotFound,
            format!("no addresses resolved for {host}:{port}"),
        ));
    }
    let mut last_err = None;
    let per_addr = (wait / addrs.len().min(3) as u32).max(Duration::from_millis(500));
    for addr in addrs.into_iter().take(4) {
        match connect_single_tcp(addr, per_addr, protect_fd).await {
            Ok(stream) => {
                let _ = stream.set_nodelay(true);
                return Ok(stream);
            }
            Err(e) => last_err = Some(e),
        }
    }
    Err(last_err.unwrap_or_else(|| Error::new(ErrorKind::TimedOut, "TCP connect failed")))
}

#[cfg(unix)]
async fn connect_single_tcp(
    addr: SocketAddr,
    wait: Duration,
    protect_fd: Option<&SocketProtectFn>,
) -> Result<TcpStream, Error> {
    use std::os::fd::AsRawFd;
    let sock = if addr.is_ipv6() {
        tokio::net::TcpSocket::new_v6()?
    } else {
        tokio::net::TcpSocket::new_v4()?
    };
    if let Some(cb) = protect_fd
        && !cb(sock.as_raw_fd())
    {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "platform protect_fd rejected TCP socket",
        ));
    }
    timeout(wait, sock.connect(addr))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "TCP connect timed out"))?
}

#[cfg(not(unix))]
async fn connect_single_tcp(
    addr: SocketAddr,
    wait: Duration,
    _protect_fd: Option<&SocketProtectFn>,
) -> Result<TcpStream, Error> {
    timeout(wait, TcpStream::connect(addr))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "TCP connect timed out"))?
}
