//! Real `tokio::net::UdpSocket` transport abstraction supporting both direct OS UDP sockets
//! and loopback UDP NAT gateway forwarding without root/TUN privileges.

use std::io::{self, Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};

use tokio::net::UdpSocket;

/// 4-byte magic prefix used ONLY on the local LAN hop between a `ViaUdpGateway` client
/// and its local UDP NAT box (`magic(4) + dst_ip(4) + dst_port(2) + raw_payload`).
pub const NAT_GATEWAY_ENVELOPE_MAGIC: [u8; 4] = *b"FLXG";
/// Fixed local-hop envelope header length (`4 + 4 + 2 = 10` bytes).
pub const NAT_GATEWAY_ENVELOPE_LEN: usize = 10;
/// Maximum raw UDP datagram payload carried over a `TraversalSocket`.
pub const MAX_TRAVERSAL_DATAGRAM_BYTES: usize = 2048;

/// Real async UDP socket transport (`Direct` in production; `ViaUdpGateway` when traversing
/// a local user-space NAT forwarding box over real loopback UDP sockets).
#[derive(Debug)]
pub enum TraversalSocket {
    Direct(UdpSocket),
    ViaUdpGateway {
        sock: UdpSocket,
        gateway: SocketAddr,
    },
}

impl TraversalSocket {
    /// Wrap an OS `UdpSocket` for direct UDP transmission.
    pub fn direct(sock: UdpSocket) -> Self {
        Self::Direct(sock)
    }

    /// Bind an ephemeral loopback `UdpSocket` in direct mode.
    pub async fn bind_loopback_direct() -> io::Result<Self> {
        Ok(Self::Direct(UdpSocket::bind("127.0.0.1:0").await?))
    }

    /// Bind an ephemeral loopback `UdpSocket` routed through a local UDP NAT gateway.
    pub async fn bind_via_gateway(gateway: SocketAddr) -> io::Result<Self> {
        let sock = UdpSocket::bind("127.0.0.1:0").await?;
        Ok(Self::ViaUdpGateway { sock, gateway })
    }

    /// Return the local bound socket address of the underlying `UdpSocket`.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        match self {
            Self::Direct(sock) | Self::ViaUdpGateway { sock, .. } => sock.local_addr(),
        }
    }

    /// Send a raw UDP datagram `payload` to `target` over a real `UdpSocket`.
    pub async fn send_to(&self, payload: &[u8], target: SocketAddr) -> io::Result<usize> {
        if payload.len() > MAX_TRAVERSAL_DATAGRAM_BYTES {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "datagram exceeds MAX_TRAVERSAL_DATAGRAM_BYTES",
            ));
        }
        match self {
            Self::Direct(sock) => sock.send_to(payload, target).await,
            Self::ViaUdpGateway { sock, gateway } => {
                let framed = encode_gateway_frame(target, payload)?;
                sock.send_to(&framed, *gateway).await?;
                Ok(payload.len())
            }
        }
    }

    /// Receive a raw UDP datagram and its logical remote source `SocketAddr`.
    pub async fn recv_from(&self, out: &mut [u8]) -> io::Result<(usize, SocketAddr)> {
        match self {
            Self::Direct(sock) => sock.recv_from(out).await,
            Self::ViaUdpGateway { sock, gateway } => {
                let mut raw = [0u8; MAX_TRAVERSAL_DATAGRAM_BYTES + NAT_GATEWAY_ENVELOPE_LEN];
                loop {
                    let (n, src) = sock.recv_from(&mut raw).await?;
                    if src != *gateway {
                        continue;
                    }
                    let Ok((remote_addr, body)) = decode_gateway_frame(&raw[..n]) else {
                        continue;
                    };
                    if body.len() > out.len() {
                        continue;
                    }
                    out[..body.len()].copy_from_slice(body);
                    return Ok((body.len(), remote_addr));
                }
            }
        }
    }
}

/// Encode a local-hop NAT gateway envelope carrying an IPv4 remote endpoint and raw UDP payload.
pub fn encode_gateway_frame(remote: SocketAddr, payload: &[u8]) -> io::Result<Vec<u8>> {
    let IpAddr::V4(v4) = remote.ip() else {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "UDP NAT gateway envelope requires IPv4 endpoint",
        ));
    };
    let mut out = Vec::with_capacity(NAT_GATEWAY_ENVELOPE_LEN + payload.len());
    out.extend_from_slice(&NAT_GATEWAY_ENVELOPE_MAGIC);
    out.extend_from_slice(&v4.octets());
    out.extend_from_slice(&remote.port().to_be_bytes());
    out.extend_from_slice(payload);
    Ok(out)
}

/// Decode a local-hop NAT gateway envelope into `(remote_addr, raw_payload)`.
pub fn decode_gateway_frame(buf: &[u8]) -> io::Result<(SocketAddr, &[u8])> {
    if buf.len() < NAT_GATEWAY_ENVELOPE_LEN || buf[0..4] != NAT_GATEWAY_ENVELOPE_MAGIC {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "invalid NAT gateway envelope",
        ));
    }
    let ip = Ipv4Addr::new(buf[4], buf[5], buf[6], buf[7]);
    let port = u16::from_be_bytes([buf[8], buf[9]]);
    if port == 0 {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "zero port in NAT gateway envelope",
        ));
    }
    Ok((
        SocketAddr::V4(SocketAddrV4::new(ip, port)),
        &buf[NAT_GATEWAY_ENVELOPE_LEN..],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gateway_frame_roundtrip_and_invalid_rejection() {
        let addr: SocketAddr = "127.0.0.1:42424".parse().unwrap();
        let encoded = encode_gateway_frame(addr, b"ping").unwrap();
        let (decoded_addr, body) = decode_gateway_frame(&encoded).unwrap();
        assert_eq!(decoded_addr, addr);
        assert_eq!(body, b"ping");
        assert!(decode_gateway_frame(b"BAD!").is_err());
    }
}
