//! Pure-Tokio (`unsafe_code = "forbid"`) TCP keepalive socket helpers and chained multi-hop
//! proxy tunnel dialing (RFC 1928 SOCKS5 & HTTP CONNECT) for transparent TCP tunnels.
//!
//! After hop tunnel setup completes, zero L7 protocol parsing is performed on the resulting
//! `BoxedStream`; bytes are forwarded transparently end-to-end.

use std::io::{Error, ErrorKind};
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use flx_core::outbound::BoxedStream;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpSocket, TcpStream};

use crate::runtime::DaemonRuntime;
use crate::tunnel::TunnelVia;
use crate::tunnel::dial::{DIAL_TIMEOUT, check_kill_switch, dial_single_endpoint};
use crate::tunnel::guard::ValidatedTunnelTarget;
use crate::tunnel::hops::{HopProtocol, ValidatedHop};

const MAX_HTTP_CONNECT_HEADER_BYTES: usize = 4096;

/// Parameters for dialing an upstream transparent TCP tunnel stream.
pub(crate) struct DialTunnelSpec<'a> {
    pub(crate) via: &'a TunnelVia,
    pub(crate) target: &'a ValidatedTunnelTarget,
    pub(crate) hops: &'a [ValidatedHop],
    pub(crate) allow_loopback: bool,
    pub(crate) allow_loopback_hops: bool,
    pub(crate) enable_keepalive: bool,
}

/// Dial an upstream bidirectional byte stream (direct or chained through `via_hops`).
pub(crate) async fn dial_tunnel_upstream(
    rt: &DaemonRuntime,
    spec: &DialTunnelSpec<'_>,
) -> std::io::Result<BoxedStream> {
    check_kill_switch(rt, spec.target, spec.allow_loopback)?;
    if spec.hops.is_empty() {
        return dial_single_endpoint(
            rt,
            spec.via,
            spec.target,
            spec.allow_loopback,
            spec.enable_keepalive,
        )
        .await;
    }

    check_kill_switch(rt, &spec.hops[0].target, spec.allow_loopback_hops)?;
    verify_circle_hops_online(rt, spec.via, spec.hops).await?;

    let mut stream = dial_single_endpoint(
        rt,
        spec.via,
        &spec.hops[0].target,
        spec.allow_loopback_hops,
        spec.enable_keepalive,
    )
    .await?;
    // For `HopProtocol::Auto`, attempt HTTP CONNECT first: HTTP proxies accept immediately while
    // SOCKS5 servers reject byte 0 (`'C' != 0x05`) and close without hanging for `\r\n\r\n`,
    // enabling instant fallback to RFC 1928 SOCKS5.
    match handshake_hop_chain(&mut stream, spec.hops, spec.target, false, DIAL_TIMEOUT).await {
        Ok(()) => Ok(stream),
        Err(err)
            if is_hop_proto_mismatch(&err)
                && spec.hops.iter().any(|h| h.protocol == HopProtocol::Auto) =>
        {
            drop(stream);
            let mut retry_stream = dial_single_endpoint(
                rt,
                spec.via,
                &spec.hops[0].target,
                spec.allow_loopback_hops,
                spec.enable_keepalive,
            )
            .await?;
            handshake_hop_chain(
                &mut retry_stream,
                spec.hops,
                spec.target,
                true,
                DIAL_TIMEOUT,
            )
            .await?;
            Ok(retry_stream)
        }
        Err(err) => Err(err),
    }
}

/// Re-verify that every circle peer hop in `hops` is still inside an enabled circle and online.
pub(crate) async fn verify_circle_hops_online(
    rt: &DaemonRuntime,
    via: &TunnelVia,
    hops: &[ValidatedHop],
) -> std::io::Result<()> {
    let TunnelVia::Circle(cid) = via else {
        return Ok(());
    };
    let circle = rt
        .wave31
        .circles
        .read()
        .await
        .get_circle(cid)
        .ok_or_else(|| Error::new(ErrorKind::NotFound, "circle not found"))?;
    if !circle.enabled {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "circle is disabled",
        ));
    }
    for hop in hops {
        if let Some(ref peer_id) = hop.target.circle_peer_id
            && !circle
                .peers
                .iter()
                .any(|p| p.peer_id == *peer_id && p.online)
        {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                "intermediate circle hop peer offline, revoked, or not found",
            ));
        }
    }
    Ok(())
}

/// Bind a strict loopback `127.0.0.1:0` listener, enabling kernel `SO_KEEPALIVE` when requested
/// (inherited by accepted TCP connections on POSIX platforms).
pub(crate) fn bind_loopback_listener(enable_keepalive: bool) -> std::io::Result<TcpListener> {
    let socket = TcpSocket::new_v4()?;
    if enable_keepalive {
        socket.set_keepalive(true)?;
    }
    socket.bind(SocketAddr::from(([127, 0, 0, 1], 0)))?;
    socket.listen(1024)
}

/// Dial a TCP endpoint using `TcpSocket`, setting `TCP_NODELAY` and optional kernel `SO_KEEPALIVE`.
pub(crate) async fn connect_tcp_with_keepalive(
    addr: SocketAddr,
    enable_keepalive: bool,
) -> std::io::Result<TcpStream> {
    let socket = match addr {
        SocketAddr::V4(_) => TcpSocket::new_v4()?,
        SocketAddr::V6(_) => TcpSocket::new_v6()?,
    };
    let _ = socket.set_nodelay(true);
    if enable_keepalive {
        socket.set_keepalive(true)?;
    }
    socket.connect(addr).await
}

/// Dial a TCP endpoint with timeout and optional `SO_KEEPALIVE`, returning a boxed byte stream.
pub(crate) async fn connect_tcp_boxed_with_keepalive(
    addr: SocketAddr,
    enable_keepalive: bool,
    timeout: Duration,
    timeout_msg: &'static str,
) -> std::io::Result<BoxedStream> {
    let stream = tokio::time::timeout(timeout, connect_tcp_with_keepalive(addr, enable_keepalive))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, timeout_msg))??;
    Ok(Box::new(stream))
}

/// Perform chained tunnel handshakes across every hop in `hops` leading to `target`.
///
/// The caller must already have established `stream` to `hops[0]`. Each hop `i` tunnels onward
/// to `hops[i + 1]`, and the final hop tunnels onward to `target`.
pub(crate) async fn handshake_hop_chain(
    stream: &mut BoxedStream,
    hops: &[ValidatedHop],
    target: &ValidatedTunnelTarget,
    auto_use_socks5: bool,
    timeout: Duration,
) -> std::io::Result<()> {
    for (idx, hop) in hops.iter().enumerate() {
        let next = hops.get(idx + 1).map(|h| &h.target).unwrap_or(target);
        match hop.protocol {
            HopProtocol::Socks5 => {
                socks5_connect_over_stream(stream, next, timeout).await?;
            }
            HopProtocol::HttpConnect => {
                http_connect_over_stream(stream, next, timeout).await?;
            }
            HopProtocol::Auto => {
                if auto_use_socks5 {
                    socks5_connect_over_stream(stream, next, timeout).await?;
                } else {
                    http_connect_over_stream(stream, next, timeout).await?;
                }
            }
        }
    }
    Ok(())
}

/// Returns `true` when a hop handshake error indicates a protocol mismatch suitable for retrying
/// `HopProtocol::Auto` hops with HTTP CONNECT.
pub(crate) fn is_hop_proto_mismatch(err: &Error) -> bool {
    matches!(
        err.kind(),
        ErrorKind::InvalidData
            | ErrorKind::UnexpectedEof
            | ErrorKind::ConnectionReset
            | ErrorKind::BrokenPipe
    )
}

/// RFC 1928 no-auth SOCKS5 CONNECT handshake over an already-established byte stream.
pub(crate) async fn socks5_connect_over_stream(
    stream: &mut BoxedStream,
    next: &ValidatedTunnelTarget,
    timeout: Duration,
) -> std::io::Result<()> {
    tokio::time::timeout(timeout, async {
        stream.write_all(&[0x05, 0x01, 0x00]).await?;
        stream.flush().await?;
        let mut greeting = [0u8; 2];
        stream.read_exact(&mut greeting).await?;
        if greeting != [0x05, 0x00] {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "SOCKS5 hop rejected no-auth greeting",
            ));
        }

        let mut req = Vec::with_capacity(32);
        req.extend_from_slice(&[0x05, 0x01, 0x00]);
        match next.dial_ip {
            Some(IpAddr::V4(v4)) => {
                req.push(0x01);
                req.extend_from_slice(&v4.octets());
            }
            Some(IpAddr::V6(v6)) => {
                req.push(0x04);
                req.extend_from_slice(&v6.octets());
            }
            None => {
                if let Ok(ip) = next.host.parse::<IpAddr>() {
                    match ip {
                        IpAddr::V4(v4) => {
                            req.push(0x01);
                            req.extend_from_slice(&v4.octets());
                        }
                        IpAddr::V6(v6) => {
                            req.push(0x04);
                            req.extend_from_slice(&v6.octets());
                        }
                    }
                } else {
                    let bytes = next.host.as_bytes();
                    let len = u8::try_from(bytes.len()).map_err(|_| {
                        Error::new(ErrorKind::InvalidInput, "hop target domain exceeds 255B")
                    })?;
                    req.push(0x03);
                    req.push(len);
                    req.extend_from_slice(bytes);
                }
            }
        }
        req.extend_from_slice(&next.port.to_be_bytes());
        stream.write_all(&req).await?;
        stream.flush().await?;

        let mut hdr = [0u8; 4];
        stream.read_exact(&mut hdr).await?;
        if hdr[0] != 0x05 {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "invalid SOCKS5 version in hop connect reply",
            ));
        }
        if hdr[1] != 0x00 {
            return Err(Error::new(
                ErrorKind::ConnectionRefused,
                format!("SOCKS5 hop connect failed (rep={})", hdr[1]),
            ));
        }
        let tail_len = match hdr[3] {
            0x01 => 6,
            0x04 => 18,
            0x03 => {
                let mut len = [0u8; 1];
                stream.read_exact(&mut len).await?;
                len[0] as usize + 2
            }
            other => {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    format!("unsupported SOCKS5 ATYP {other}"),
                ));
            }
        };
        let mut discard = vec![0u8; tail_len];
        stream.read_exact(&mut discard).await?;
        Ok(())
    })
    .await
    .map_err(|_| Error::new(ErrorKind::TimedOut, "SOCKS5 hop handshake timed out"))?
}

/// HTTP CONNECT handshake over an already-established byte stream (reads strictly to `\r\n\r\n`).
pub(crate) async fn http_connect_over_stream(
    stream: &mut BoxedStream,
    next: &ValidatedTunnelTarget,
    timeout: Duration,
) -> std::io::Result<()> {
    let authority = format_next_authority(next)?;
    tokio::time::timeout(timeout, async {
        let req = format!(
            "CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\nProxy-Connection: Keep-Alive\r\n\r\n"
        );
        stream.write_all(req.as_bytes()).await?;
        stream.flush().await?;

        let mut buf = Vec::with_capacity(256);
        let mut byte = [0u8; 1];
        while buf.len() < MAX_HTTP_CONNECT_HEADER_BYTES {
            stream.read_exact(&mut byte).await?;
            buf.push(byte[0]);
            if buf.ends_with(b"\r\n\r\n") {
                break;
            }
        }
        if !buf.ends_with(b"\r\n\r\n") {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "HTTP CONNECT hop header exceeded limit",
            ));
        }
        let head = String::from_utf8_lossy(&buf);
        let status_line = head.lines().next().unwrap_or("");
        if !(status_line.starts_with("HTTP/1.1 200") || status_line.starts_with("HTTP/1.0 200")) {
            return Err(Error::new(
                ErrorKind::ConnectionRefused,
                format!("HTTP CONNECT hop failed: {status_line}"),
            ));
        }
        Ok(())
    })
    .await
    .map_err(|_| Error::new(ErrorKind::TimedOut, "HTTP CONNECT hop handshake timed out"))?
}

fn format_next_authority(next: &ValidatedTunnelTarget) -> std::io::Result<String> {
    let authority = match next.dial_ip {
        Some(IpAddr::V6(v6)) => format!("[{v6}]:{}", next.port),
        Some(IpAddr::V4(v4)) => format!("{v4}:{}", next.port),
        None => match next.host.parse::<IpAddr>() {
            Ok(IpAddr::V6(v6)) => format!("[{v6}]:{}", next.port),
            _ => format!("{}:{}", next.host, next.port),
        },
    };
    if authority
        .bytes()
        .any(|b| b == b'\r' || b == b'\n' || b == 0)
    {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "invalid control character in hop authority",
        ));
    }
    Ok(authority)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn tcp_socket_enables_kernel_so_keepalive_safely() {
        let sock = TcpSocket::new_v4().unwrap();
        sock.set_keepalive(true).unwrap();
        assert!(sock.keepalive().unwrap());

        let listener = bind_loopback_listener(true).unwrap();
        let addr = listener.local_addr().unwrap();
        assert!(addr.ip().is_loopback());

        let accept_task = tokio::spawn(async move { listener.accept().await.unwrap() });
        let client = connect_tcp_with_keepalive(addr, true).await.unwrap();
        let (server, _) = accept_task.await.unwrap();
        drop(client);
        drop(server);
    }
}
