//! Wire-level RFC 1928 SOCKS5 CONNECT and HTTP CONNECT handshakes for chained multi-hop
//! transparent TCP tunnels (`unsafe_code = "forbid"`).
//!
//! All hops and final targets passed here are pre-resolved and IP-pinned by `tunnel::chain`,
//! so `next.dial_ip` is always populated for SSRF-safe hop forwarding.

use std::io::{Error, ErrorKind};
use std::net::IpAddr;
use std::time::Duration;

use flx_core::outbound::BoxedStream;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::tunnel::guard::ValidatedTunnelTarget;
use crate::tunnel::hops::{HopProtocol, ValidatedHop};

const MAX_HTTP_CONNECT_HEADER_BYTES: usize = 4096;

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
/// `HopProtocol::Auto` hops with SOCKS5.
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
