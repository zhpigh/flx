use std::collections::{HashMap, VecDeque};
use std::io::{Error, ErrorKind};
use std::net::SocketAddr;

use flx_core::OutboundProtocol;
use flx_core::outbound::{BoxFuture, BoxedStream};
use flx_core::{Outbound, OutboundError, TargetAddr};
use quinn::{Connection, Endpoint};

use crate::addr::{decode_quic_varint_slice, encode_quic_varint, fill_random, read_quic_varint};
use crate::quic_util::{
    QuicBidiStream, build_quic_client_config, create_client_endpoint, resolve_target_socket_addr,
};
use crate::transport::TlsConfig;

pub use crate::hysteria2_server::Hysteria2Server;

pub const HY2_TCP_STREAM_TYPE: u64 = 0x401;
pub(crate) const HY2_AUTH_STATUS: u16 = 233;
pub const HY2_MAX_ADDR_LEN: usize = 2048;
pub const HY2_MAX_MSG_LEN: usize = 4096;
pub const HY2_MAX_PAD_LEN: usize = 65_536;
pub const HY2_MAX_PENDING_FRAGMENTS: usize = 256;

/// Brutal congestion control bandwidth negotiation parameters for Hysteria2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrutalConfig {
    pub tx_bps: u64,
    pub rx_bps: u64,
}

impl Default for BrutalConfig {
    fn default() -> Self {
        Self {
            tx_bps: 100_000_000,
            rx_bps: 100_000_000,
        }
    }
}

/// Hysteria2 QUIC Datagram UDP frame (`session_id | packet_id | frag_id | frag_count | addr | payload`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hysteria2UdpPacket {
    pub session_id: u32,
    pub packet_id: u16,
    pub frag_id: u8,
    pub frag_count: u8,
    pub addr: String,
    pub payload: Vec<u8>,
}

impl Hysteria2UdpPacket {
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        let mut out = Vec::with_capacity(16 + self.addr.len() + self.payload.len());
        out.extend_from_slice(&self.session_id.to_be_bytes());
        out.extend_from_slice(&self.packet_id.to_be_bytes());
        out.push(self.frag_id);
        out.push(self.frag_count);
        encode_quic_varint(self.addr.len() as u64, &mut out)?;
        out.extend_from_slice(self.addr.as_bytes());
        out.extend_from_slice(&self.payload);
        Ok(out)
    }

    pub fn decode(buf: &[u8]) -> Result<Self, Error> {
        if buf.len() < 9 {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated Hy2 UDP packet",
            ));
        }
        let session_id = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]);
        let packet_id = u16::from_be_bytes([buf[4], buf[5]]);
        let frag_id = buf[6];
        let frag_count = buf[7];
        let (addr_len, consumed) = decode_quic_varint_slice(&buf[8..])?;
        if addr_len > HY2_MAX_ADDR_LEN as u64 {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "Hy2 UDP addr_len exceeds maximum",
            ));
        }
        let addr_start = 8 + consumed;
        let addr_end = addr_start
            .checked_add(addr_len as usize)
            .ok_or_else(|| Error::new(ErrorKind::InvalidData, "Hy2 UDP addr_len overflow"))?;
        if buf.len() < addr_end {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated Hy2 UDP addr",
            ));
        }
        let addr = String::from_utf8(buf[addr_start..addr_end].to_vec())
            .map_err(|_| Error::new(ErrorKind::InvalidData, "invalid utf-8 Hy2 UDP addr"))?;
        Ok(Self {
            session_id,
            packet_id,
            frag_id,
            frag_count,
            addr,
            payload: buf[addr_end..].to_vec(),
        })
    }
}

#[derive(Debug)]
struct PendingFragments {
    addr: String,
    parts: Vec<Option<Vec<u8>>>,
}

/// Reassembles fragmented Hysteria2 QUIC Datagram UDP payloads with bounded memory.
#[derive(Debug, Default)]
pub struct UdpFragmentReassembler {
    pending: HashMap<(u32, u16), PendingFragments>,
    order: VecDeque<(u32, u16)>,
}

impl UdpFragmentReassembler {
    /// Push a fragment; returns `Some((addr, full_payload))` once all fragments arrive.
    pub fn push(&mut self, pkt: Hysteria2UdpPacket) -> Option<(String, Vec<u8>)> {
        if pkt.frag_count <= 1 {
            return Some((pkt.addr, pkt.payload));
        }
        if pkt.frag_count > 64 || pkt.frag_id >= pkt.frag_count {
            return None;
        }
        let key = (pkt.session_id, pkt.packet_id);
        if !self.pending.contains_key(&key) {
            while self.pending.len() >= HY2_MAX_PENDING_FRAGMENTS {
                if let Some(oldest) = self.order.pop_front() {
                    self.pending.remove(&oldest);
                } else {
                    break;
                }
            }
            self.order.push_back(key);
            self.pending.insert(
                key,
                PendingFragments {
                    addr: pkt.addr.clone(),
                    parts: vec![None; pkt.frag_count as usize],
                },
            );
        }
        let entry = self.pending.get_mut(&key)?;
        let idx = pkt.frag_id as usize;
        if idx < entry.parts.len() {
            entry.parts[idx] = Some(pkt.payload);
        }
        if entry.parts.iter().all(Option::is_some) {
            let completed = self.pending.remove(&key)?;
            let mut merged = Vec::new();
            for part in completed.parts.into_iter().flatten() {
                merged.extend_from_slice(&part);
            }
            return Some((completed.addr, merged));
        }
        None
    }

    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }
}

/// Real Hysteria2 over QUIC (`quinn`) outbound with Brutal CC negotiation, `/auth`, TCP & UDP.
#[derive(Debug)]
pub struct Hysteria2Outbound {
    name: String,
    server: TargetAddr,
    password: String,
    brutal: BrutalConfig,
    tls: TlsConfig,
}

impl Hysteria2Outbound {
    pub fn new(
        name: impl Into<String>,
        server: SocketAddr,
        password: impl Into<String>,
        brutal: BrutalConfig,
        tls: TlsConfig,
    ) -> Self {
        Self::with_target(name, TargetAddr::Socket(server), password, brutal, tls)
    }

    pub fn with_target(
        name: impl Into<String>,
        server: TargetAddr,
        password: impl Into<String>,
        brutal: BrutalConfig,
        mut tls: TlsConfig,
    ) -> Self {
        if tls.alpn.is_empty() {
            tls.alpn = vec![b"h3".to_vec()];
        }
        Self {
            name: name.into(),
            server,
            password: password.into(),
            brutal,
            tls,
        }
    }

    /// Establish a QUIC connection (resolving domain endpoints asynchronously) and perform `/auth`.
    pub async fn connect_authenticated(
        &self,
    ) -> Result<(Endpoint, Connection, u64), OutboundError> {
        let server_addr = resolve_target_socket_addr(&self.server).await?;
        let client_cfg = build_quic_client_config(&self.tls)?;
        let mut endpoint = create_client_endpoint(server_addr)?;
        endpoint.set_default_client_config(client_cfg);
        let conn = endpoint
            .connect(server_addr, &self.tls.sni)
            .map_err(|e| OutboundError::HandshakeFailed(e.to_string()))?
            .await
            .map_err(|e| OutboundError::HandshakeFailed(format!("Hy2 QUIC connect: {e}")))?;

        let (mut send, mut recv) = conn
            .open_bi()
            .await
            .map_err(|e| OutboundError::HandshakeFailed(format!("Hy2 auth stream: {e}")))?;
        let mut pad = [0u8; 12];
        fill_random(&mut pad)?;
        let pad_hex: String = pad.iter().map(|b| format!("{b:02x}")).collect();
        let req = format!(
            "POST /auth HTTP/3\r\nHost: hysteria\r\nHysteria-Auth: {}\r\nHysteria-CC-RX: {}\r\nHysteria-Padding: {}\r\n\r\n",
            self.password, self.brutal.rx_bps, pad_hex
        );
        send.write_all(req.as_bytes()).await.map_err(Error::other)?;
        send.finish()
            .map_err(|e| OutboundError::HandshakeFailed(e.to_string()))?;

        let resp_bytes = recv
            .read_to_end(4096)
            .await
            .map_err(|e| OutboundError::HandshakeFailed(format!("Hy2 auth read: {e}")))?;
        let resp_str = String::from_utf8_lossy(&resp_bytes);
        if !resp_str.starts_with(&format!("HTTP/3 {HY2_AUTH_STATUS}")) {
            return Err(OutboundError::HandshakeFailed(format!(
                "Hy2 auth rejected: {}",
                resp_str.lines().next().unwrap_or("")
            )));
        }
        let server_rx = resp_str
            .lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                if k.trim().eq_ignore_ascii_case("hysteria-cc-rx") {
                    v.trim().parse::<u64>().ok()
                } else {
                    None
                }
            })
            .unwrap_or(self.brutal.tx_bps);
        Ok((endpoint, conn, server_rx))
    }

    /// Open a Hysteria2 TCP proxy stream (`0x401 + addr + padding`) on an authenticated QUIC conn.
    pub async fn open_tcp_stream(
        conn: &Connection,
        target: &TargetAddr,
    ) -> Result<BoxedStream, OutboundError> {
        let (mut send, mut recv) = conn
            .open_bi()
            .await
            .map_err(|e| OutboundError::HandshakeFailed(format!("Hy2 open_bi: {e}")))?;
        let addr_str = target.to_host_port();
        let mut hdr = Vec::with_capacity(32 + addr_str.len());
        encode_quic_varint(HY2_TCP_STREAM_TYPE, &mut hdr)?;
        encode_quic_varint(addr_str.len() as u64, &mut hdr)?;
        hdr.extend_from_slice(addr_str.as_bytes());
        encode_quic_varint(4, &mut hdr)?;
        let mut pad = [0u8; 4];
        fill_random(&mut pad)?;
        hdr.extend_from_slice(&pad);
        send.write_all(&hdr).await.map_err(Error::other)?;

        let mut status = [0u8; 1];
        recv.read_exact(&mut status)
            .await
            .map_err(|e| OutboundError::HandshakeFailed(format!("Hy2 tcp status: {e}")))?;
        let msg_len_u64 = read_quic_varint(&mut recv).await?;
        if msg_len_u64 > HY2_MAX_MSG_LEN as u64 {
            return Err(OutboundError::HandshakeFailed(format!(
                "Hy2 tcp msg_len {msg_len_u64} exceeds cap {HY2_MAX_MSG_LEN}"
            )));
        }
        let msg_len = msg_len_u64 as usize;
        let mut msg = vec![0u8; msg_len];
        if msg_len > 0 {
            recv.read_exact(&mut msg)
                .await
                .map_err(|e| OutboundError::HandshakeFailed(e.to_string()))?;
        }
        let pad_len_u64 = read_quic_varint(&mut recv).await?;
        if pad_len_u64 > HY2_MAX_PAD_LEN as u64 {
            return Err(OutboundError::HandshakeFailed(format!(
                "Hy2 tcp pad_len {pad_len_u64} exceeds cap {HY2_MAX_PAD_LEN}"
            )));
        }
        let pad_len = pad_len_u64 as usize;
        if pad_len > 0 {
            let mut p = vec![0u8; pad_len];
            recv.read_exact(&mut p)
                .await
                .map_err(|e| OutboundError::HandshakeFailed(e.to_string()))?;
        }
        if status[0] != 0x00 {
            return Err(OutboundError::HandshakeFailed(format!(
                "Hy2 TCP connect error {}: {}",
                status[0],
                String::from_utf8_lossy(&msg)
            )));
        }
        Ok(Box::new(QuicBidiStream::new(send, recv)) as BoxedStream)
    }
}

impl Outbound for Hysteria2Outbound {
    fn name(&self) -> &str {
        &self.name
    }

    fn protocol(&self) -> OutboundProtocol {
        OutboundProtocol::Hysteria2
    }

    fn connect<'a>(
        &'a self,
        target: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            let (_endpoint, conn, _cc_rx) = self.connect_authenticated().await?;
            Self::open_tcp_stream(&conn, target).await
        })
    }
}
