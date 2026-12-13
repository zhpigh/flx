use std::net::{IpAddr, SocketAddr};

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::config::OutboundProtocol;
use crate::outbound::{
    BoxFuture, BoxedStream, Outbound, OutboundError, TargetAddr, TcpTransport, Transport,
};

/// Real SOCKS5 (RFC 1928 no-auth) outbound adapter.
#[derive(Debug)]
pub struct Socks5Outbound {
    name: String,
    proxy_addr: TargetAddr,
    transport: TcpTransport,
}

impl Socks5Outbound {
    pub fn new(name: impl Into<String>, server: String, port: u16) -> Self {
        Self {
            name: name.into(),
            proxy_addr: TargetAddr::Domain(server, port),
            transport: TcpTransport,
        }
    }
}

impl Outbound for Socks5Outbound {
    fn name(&self) -> &str {
        &self.name
    }

    fn protocol(&self) -> OutboundProtocol {
        OutboundProtocol::Socks5
    }

    fn connect<'a>(
        &'a self,
        target: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            let mut stream = self.transport.dial(&self.proxy_addr).await?;
            stream.write_all(&[0x05, 0x01, 0x00]).await?;
            let mut greeting_resp = [0u8; 2];
            stream.read_exact(&mut greeting_resp).await?;
            if greeting_resp != [0x05, 0x00] {
                return Err(OutboundError::HandshakeFailed(
                    "SOCKS5 server rejected no-auth greeting".to_string(),
                ));
            }

            let mut req = vec![0x05, 0x01, 0x00];
            match target {
                TargetAddr::Socket(SocketAddr::V4(v4)) => {
                    req.push(0x01);
                    req.extend_from_slice(&v4.ip().octets());
                    req.extend_from_slice(&v4.port().to_be_bytes());
                }
                TargetAddr::Socket(SocketAddr::V6(v6)) => {
                    req.push(0x04);
                    req.extend_from_slice(&v6.ip().octets());
                    req.extend_from_slice(&v6.port().to_be_bytes());
                }
                TargetAddr::Domain(host, port) => {
                    if let Ok(ip) = host.parse::<IpAddr>() {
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
                        let bytes = host.as_bytes();
                        let len = u8::try_from(bytes.len()).map_err(|_| {
                            OutboundError::HandshakeFailed("domain exceeds 255 bytes".to_string())
                        })?;
                        req.push(0x03);
                        req.push(len);
                        req.extend_from_slice(bytes);
                    }
                    req.extend_from_slice(&port.to_be_bytes());
                }
            }
            stream.write_all(&req).await?;

            let mut hdr = [0u8; 4];
            stream.read_exact(&mut hdr).await?;
            if hdr[0] != 0x05 || hdr[1] != 0x00 {
                return Err(OutboundError::HandshakeFailed(format!(
                    "SOCKS5 connect reply code {}",
                    hdr[1]
                )));
            }
            let tail_len = match hdr[3] {
                0x01 => 6,
                0x04 => 18,
                0x03 => {
                    let mut len_buf = [0u8; 1];
                    stream.read_exact(&mut len_buf).await?;
                    len_buf[0] as usize + 2
                }
                other => {
                    return Err(OutboundError::HandshakeFailed(format!(
                        "unsupported SOCKS5 ATYP {other}"
                    )));
                }
            };
            let mut discard = vec![0u8; tail_len];
            stream.read_exact(&mut discard).await?;
            Ok(stream)
        })
    }
}

/// Real HTTP CONNECT proxy outbound adapter.
#[derive(Debug)]
pub struct HttpConnectOutbound {
    name: String,
    proxy_addr: TargetAddr,
    transport: TcpTransport,
}

impl HttpConnectOutbound {
    pub fn new(name: impl Into<String>, server: String, port: u16) -> Self {
        Self {
            name: name.into(),
            proxy_addr: TargetAddr::Domain(server, port),
            transport: TcpTransport,
        }
    }
}

impl Outbound for HttpConnectOutbound {
    fn name(&self) -> &str {
        &self.name
    }

    fn protocol(&self) -> OutboundProtocol {
        OutboundProtocol::HttpConnect
    }

    fn connect<'a>(
        &'a self,
        target: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            let mut stream = self.transport.dial(&self.proxy_addr).await?;
            let host_port = target.to_host_port();
            let req = format!(
                "CONNECT {host_port} HTTP/1.1\r\nHost: {host_port}\r\nProxy-Connection: Keep-Alive\r\n\r\n"
            );
            stream.write_all(req.as_bytes()).await?;

            let mut buf = Vec::with_capacity(256);
            let mut byte = [0u8; 1];
            while buf.len() < 4096 {
                stream.read_exact(&mut byte).await?;
                buf.push(byte[0]);
                if buf.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            let head = String::from_utf8_lossy(&buf);
            let status_line = head.lines().next().unwrap_or("");
            if !status_line.contains(" 200") {
                return Err(OutboundError::HandshakeFailed(format!(
                    "HTTP CONNECT failed: {status_line}"
                )));
            }
            Ok(stream)
        })
    }
}
