use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, Mutex as StdMutex};

use flx_core::OutboundProtocol;
use flx_core::outbound::{BoxFuture, BoxedStream};
use flx_core::{Outbound, OutboundError, TargetAddr};
use quinn::{Connection, Endpoint};
use ring::hmac;
use tokio::io::{AsyncRead, AsyncReadExt};

use crate::quic_util::{
    QuicBidiStream, build_quic_client_config, create_client_endpoint, resolve_target_socket_addr,
};
use crate::transport::TlsConfig;

pub use crate::tuic_server::{TuicServer, TuicServerStats};

pub const TUIC_VERSION: u8 = 0x05;
pub const TUIC_CMD_AUTHENTICATE: u8 = 0x00;
pub const TUIC_CMD_CONNECT: u8 = 0x01;
pub const TUIC_CMD_PACKET: u8 = 0x02;

/// Derive a deterministic 32-byte TUIC v5 auth token from UUID + password via HMAC-SHA256.
pub fn derive_tuic_token(uuid: &[u8; 16], password: &str) -> [u8; 32] {
    let key = hmac::Key::new(hmac::HMAC_SHA256, password.as_bytes());
    let tag = hmac::sign(&key, uuid);
    let mut out = [0u8; 32];
    out.copy_from_slice(tag.as_ref());
    out
}

/// Encode TUIC v5 address (`0x00=Domain(len+host+port)`, `0x01=IPv4(4+2)`, `0x02=IPv6(16+2)`).
pub fn encode_tuic_addr(target: &TargetAddr, out: &mut Vec<u8>) -> Result<(), Error> {
    match target {
        TargetAddr::Socket(SocketAddr::V4(v4)) => {
            out.push(0x01);
            out.extend_from_slice(&v4.ip().octets());
            out.extend_from_slice(&v4.port().to_be_bytes());
        }
        TargetAddr::Socket(SocketAddr::V6(v6)) => {
            out.push(0x02);
            out.extend_from_slice(&v6.ip().octets());
            out.extend_from_slice(&v6.port().to_be_bytes());
        }
        TargetAddr::Domain(host, port) => {
            if let Ok(IpAddr::V4(v4)) = host.parse::<IpAddr>() {
                out.push(0x01);
                out.extend_from_slice(&v4.octets());
            } else if let Ok(IpAddr::V6(v6)) = host.parse::<IpAddr>() {
                out.push(0x02);
                out.extend_from_slice(&v6.octets());
            } else {
                let bytes = host.as_bytes();
                let len = u8::try_from(bytes.len())
                    .map_err(|_| Error::new(ErrorKind::InvalidInput, "TUIC domain > 255"))?;
                out.push(0x00);
                out.push(len);
                out.extend_from_slice(bytes);
            }
            out.extend_from_slice(&port.to_be_bytes());
        }
    }
    Ok(())
}

pub fn decode_tuic_addr_slice(buf: &[u8]) -> Result<(TargetAddr, usize), Error> {
    if buf.is_empty() {
        return Err(Error::new(ErrorKind::UnexpectedEof, "empty TUIC addr"));
    }
    match buf[0] {
        0x00 => {
            if buf.len() < 2 {
                return Err(Error::new(
                    ErrorKind::UnexpectedEof,
                    "truncated TUIC domain len",
                ));
            }
            let len = buf[1] as usize;
            let total = 2 + len + 2;
            if buf.len() < total {
                return Err(Error::new(
                    ErrorKind::UnexpectedEof,
                    "truncated TUIC domain",
                ));
            }
            let host = String::from_utf8(buf[2..2 + len].to_vec())
                .map_err(|_| Error::new(ErrorKind::InvalidData, "invalid utf-8 TUIC domain"))?;
            let port = u16::from_be_bytes([buf[2 + len], buf[3 + len]]);
            Ok((TargetAddr::Domain(host, port), total))
        }
        0x01 => {
            if buf.len() < 7 {
                return Err(Error::new(ErrorKind::UnexpectedEof, "truncated TUIC IPv4"));
            }
            let ip = Ipv4Addr::new(buf[1], buf[2], buf[3], buf[4]);
            let port = u16::from_be_bytes([buf[5], buf[6]]);
            Ok((TargetAddr::Socket(SocketAddr::new(IpAddr::V4(ip), port)), 7))
        }
        0x02 => {
            if buf.len() < 19 {
                return Err(Error::new(ErrorKind::UnexpectedEof, "truncated TUIC IPv6"));
            }
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&buf[1..17]);
            let port = u16::from_be_bytes([buf[17], buf[18]]);
            Ok((
                TargetAddr::Socket(SocketAddr::new(IpAddr::V6(Ipv6Addr::from(octets)), port)),
                19,
            ))
        }
        other => Err(Error::new(
            ErrorKind::InvalidData,
            format!("unsupported TUIC ATYP 0x{other:02x}"),
        )),
    }
}

pub(crate) async fn read_tuic_addr<R: AsyncRead + Unpin>(
    reader: &mut R,
) -> Result<TargetAddr, Error> {
    let mut atyp = [0u8; 1];
    reader.read_exact(&mut atyp).await?;
    match atyp[0] {
        0x00 => {
            let mut len = [0u8; 1];
            reader.read_exact(&mut len).await?;
            let mut host = vec![0u8; len[0] as usize];
            let mut port = [0u8; 2];
            reader.read_exact(&mut host).await?;
            reader.read_exact(&mut port).await?;
            let domain = String::from_utf8(host)
                .map_err(|_| Error::new(ErrorKind::InvalidData, "invalid utf-8 TUIC domain"))?;
            Ok(TargetAddr::Domain(domain, u16::from_be_bytes(port)))
        }
        0x01 => {
            let mut buf = [0u8; 6];
            reader.read_exact(&mut buf).await?;
            let ip = Ipv4Addr::new(buf[0], buf[1], buf[2], buf[3]);
            let port = u16::from_be_bytes([buf[4], buf[5]]);
            Ok(TargetAddr::Socket(SocketAddr::new(IpAddr::V4(ip), port)))
        }
        0x02 => {
            let mut buf = [0u8; 18];
            reader.read_exact(&mut buf).await?;
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&buf[..16]);
            let port = u16::from_be_bytes([buf[16], buf[17]]);
            Ok(TargetAddr::Socket(SocketAddr::new(
                IpAddr::V6(Ipv6Addr::from(octets)),
                port,
            )))
        }
        other => Err(Error::new(
            ErrorKind::InvalidData,
            format!("unsupported TUIC ATYP 0x{other:02x}"),
        )),
    }
}

/// TUIC v5 `Packet` UDP frame usable over both Native QUIC Datagrams and QUIC uni-streams.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TuicUdpPacket {
    pub assoc_id: u16,
    pub pkt_id: u16,
    pub frag_total: u8,
    pub frag_id: u8,
    pub addr: TargetAddr,
    pub payload: Vec<u8>,
}

impl TuicUdpPacket {
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        let size = u16::try_from(self.payload.len())
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "TUIC UDP payload > 65535"))?;
        let mut out = Vec::with_capacity(24 + self.payload.len());
        out.push(TUIC_VERSION);
        out.push(TUIC_CMD_PACKET);
        out.extend_from_slice(&self.assoc_id.to_be_bytes());
        out.extend_from_slice(&self.pkt_id.to_be_bytes());
        out.push(self.frag_total);
        out.push(self.frag_id);
        out.extend_from_slice(&size.to_be_bytes());
        encode_tuic_addr(&self.addr, &mut out)?;
        out.extend_from_slice(&self.payload);
        Ok(out)
    }

    pub fn decode(buf: &[u8]) -> Result<Self, Error> {
        if buf.len() < 10 || buf[0] != TUIC_VERSION || buf[1] != TUIC_CMD_PACKET {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "invalid TUIC Packet header",
            ));
        }
        let assoc_id = u16::from_be_bytes([buf[2], buf[3]]);
        let pkt_id = u16::from_be_bytes([buf[4], buf[5]]);
        let frag_total = buf[6];
        let frag_id = buf[7];
        let size = u16::from_be_bytes([buf[8], buf[9]]) as usize;
        let (addr, consumed) = decode_tuic_addr_slice(&buf[10..])?;
        let payload_start = 10 + consumed;
        if buf.len() < payload_start + size {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated TUIC UDP payload",
            ));
        }
        Ok(Self {
            assoc_id,
            pkt_id,
            frag_total,
            frag_id,
            addr,
            payload: buf[payload_start..payload_start + size].to_vec(),
        })
    }
}

/// Real TUIC v5 outbound over `quinn` QUIC with pooled connection lifecycle.
#[derive(Debug)]
pub struct TuicOutbound {
    name: String,
    server: TargetAddr,
    uuid: [u8; 16],
    password: String,
    tls: TlsConfig,
    pool: Arc<StdMutex<Option<(Endpoint, Connection)>>>,
}

impl TuicOutbound {
    pub fn new(
        name: impl Into<String>,
        server: SocketAddr,
        uuid: [u8; 16],
        password: impl Into<String>,
        tls: TlsConfig,
    ) -> Self {
        Self::with_target(name, TargetAddr::Socket(server), uuid, password, tls)
    }

    pub fn with_target(
        name: impl Into<String>,
        server: TargetAddr,
        uuid: [u8; 16],
        password: impl Into<String>,
        mut tls: TlsConfig,
    ) -> Self {
        if tls.alpn.is_empty() {
            tls.alpn = vec![b"tuic".to_vec()];
        }
        Self {
            name: name.into(),
            server,
            uuid,
            password: password.into(),
            tls,
            pool: Arc::new(StdMutex::new(None)),
        }
    }

    async fn get_or_connect_pooled(&self) -> Result<(Connection, bool), OutboundError> {
        if let Ok(mut guard) = self.pool.lock()
            && let Some((_, ref conn)) = *guard
        {
            if conn.close_reason().is_none() {
                return Ok((conn.clone(), true));
            }
            guard.take();
        }
        let (endpoint, conn) = self.connect_authenticated().await?;
        let shared = conn.clone();
        if let Ok(mut guard) = self.pool.lock() {
            let should_install = guard
                .as_ref()
                .is_none_or(|(_, c)| c.close_reason().is_some());
            if should_install {
                *guard = Some((endpoint, conn));
            }
        }
        Ok((shared, false))
    }

    /// Connect over QUIC (resolving domain endpoints asynchronously) and send TUIC v5 `Authenticate`.
    pub async fn connect_authenticated(&self) -> Result<(Endpoint, Connection), OutboundError> {
        let server_addr = resolve_target_socket_addr(&self.server).await?;
        let client_cfg = build_quic_client_config(&self.tls)?;
        let mut endpoint = create_client_endpoint(server_addr)?;
        endpoint.set_default_client_config(client_cfg);
        let conn = endpoint
            .connect(server_addr, &self.tls.sni)
            .map_err(|e| OutboundError::HandshakeFailed(e.to_string()))?
            .await
            .map_err(|e| OutboundError::HandshakeFailed(format!("TUIC QUIC connect: {e}")))?;

        let mut auth_uni = conn
            .open_uni()
            .await
            .map_err(|e| OutboundError::HandshakeFailed(format!("TUIC auth uni: {e}")))?;
        let token = derive_tuic_token(&self.uuid, &self.password);
        let mut frame = Vec::with_capacity(50);
        frame.push(TUIC_VERSION);
        frame.push(TUIC_CMD_AUTHENTICATE);
        frame.extend_from_slice(&self.uuid);
        frame.extend_from_slice(&token);
        auth_uni.write_all(&frame).await.map_err(Error::other)?;
        auth_uni
            .finish()
            .map_err(|e| OutboundError::HandshakeFailed(e.to_string()))?;
        Ok((endpoint, conn))
    }

    pub async fn open_connect_stream(
        conn: &Connection,
        target: &TargetAddr,
    ) -> Result<BoxedStream, OutboundError> {
        let (mut send, recv) = conn
            .open_bi()
            .await
            .map_err(|e| OutboundError::HandshakeFailed(format!("TUIC open_bi: {e}")))?;
        let mut req = Vec::with_capacity(32);
        req.push(TUIC_VERSION);
        req.push(TUIC_CMD_CONNECT);
        encode_tuic_addr(target, &mut req)?;
        send.write_all(&req).await.map_err(Error::other)?;
        Ok(Box::new(QuicBidiStream::new(send, recv)) as BoxedStream)
    }
}

impl Outbound for TuicOutbound {
    fn name(&self) -> &str {
        &self.name
    }

    fn protocol(&self) -> OutboundProtocol {
        OutboundProtocol::Tuic
    }

    fn connect<'a>(
        &'a self,
        target: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            let (conn, was_reused) = self.get_or_connect_pooled().await?;
            match Self::open_connect_stream(&conn, target).await {
                Ok(stream) => Ok(stream),
                Err(err) => {
                    if let Ok(mut guard) = self.pool.lock()
                        && let Some((_, ref existing)) = *guard
                        && existing.stable_id() == conn.stable_id()
                    {
                        guard.take();
                    }
                    if was_reused {
                        let (fresh, _) = self.get_or_connect_pooled().await?;
                        Self::open_connect_stream(&fresh, target).await
                    } else {
                        Err(err)
                    }
                }
            }
        })
    }

    fn clear_session_pool(&self) -> usize {
        if let Ok(mut guard) = self.pool.lock()
            && let Some((_, conn)) = guard.take()
        {
            conn.close(0u32.into(), b"pool_reset");
            return 1;
        }
        0
    }
}
