use std::io::{Error, ErrorKind};
use std::sync::Arc;

use flx_core::OutboundProtocol;
use flx_core::outbound::{BoxFuture, BoxedStream};
use flx_core::{Outbound, OutboundError, TargetAddr, Transport};

use crate::addr::{decode_quic_varint_slice, encode_quic_varint, fill_random};
use crate::transport::OutboundTransport;

/// AnyTLS session frame commands (dynamic length padding to eliminate TLS-in-TLS fingerprints).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum AnyTlsCommand {
    Waste = 0x00,
    Syn = 0x01,
    Psh = 0x02,
    Fin = 0x03,
    Settings = 0x04,
}

/// Configurable per-packet padding bounds for AnyTLS anti-fingerprinting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnyTlsPaddingScheme {
    pub stop_after_packets: usize,
    pub min_padding: u16,
    pub max_padding: u16,
}

impl Default for AnyTlsPaddingScheme {
    fn default() -> Self {
        Self {
            stop_after_packets: 8,
            min_padding: 16,
            max_padding: 256,
        }
    }
}

impl AnyTlsPaddingScheme {
    /// Compute dynamic padding length for packet index `pkt_idx` within `[min_padding, max_padding]`.
    pub fn padding_for_packet(&self, pkt_idx: usize) -> Result<u16, Error> {
        if pkt_idx >= self.stop_after_packets || self.max_padding == 0 {
            return Ok(0);
        }
        let lo = self.min_padding.min(self.max_padding);
        let hi = self.max_padding.max(self.min_padding);
        if lo == hi {
            return Ok(lo);
        }
        let mut r = [0u8; 2];
        fill_random(&mut r)?;
        let span = u32::from(hi - lo) + 1;
        Ok(lo + (u32::from(u16::from_le_bytes(r)) % span) as u16)
    }
}

/// AnyTLS multiplexed padded frame (`[cmd(1B) | stream_id(u32 be) | data_len(u16 be) | pad_len(u16 be) | data | pad]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnyTlsFrame {
    pub cmd: AnyTlsCommand,
    pub stream_id: u32,
    pub data: Vec<u8>,
    pub padding_len: u16,
}

impl AnyTlsFrame {
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        let data_len = u16::try_from(self.data.len())
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "AnyTLS data > 65535"))?;
        let mut out = Vec::with_capacity(9 + self.data.len() + self.padding_len as usize);
        out.push(self.cmd as u8);
        out.extend_from_slice(&self.stream_id.to_be_bytes());
        out.extend_from_slice(&data_len.to_be_bytes());
        out.extend_from_slice(&self.padding_len.to_be_bytes());
        out.extend_from_slice(&self.data);
        if self.padding_len > 0 {
            let start = out.len();
            out.resize(start + self.padding_len as usize, 0);
            fill_random(&mut out[start..])?;
        }
        Ok(out)
    }

    pub fn decode(buf: &[u8]) -> Result<(Self, usize), Error> {
        if buf.len() < 9 {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated AnyTLS frame header",
            ));
        }
        let cmd = match buf[0] {
            0x00 => AnyTlsCommand::Waste,
            0x01 => AnyTlsCommand::Syn,
            0x02 => AnyTlsCommand::Psh,
            0x03 => AnyTlsCommand::Fin,
            0x04 => AnyTlsCommand::Settings,
            other => {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    format!("unknown AnyTLS command 0x{other:02x}"),
                ));
            }
        };
        let stream_id = u32::from_be_bytes([buf[1], buf[2], buf[3], buf[4]]);
        let data_len = u16::from_be_bytes([buf[5], buf[6]]) as usize;
        let padding_len = u16::from_be_bytes([buf[7], buf[8]]);
        let total = 9 + data_len + padding_len as usize;
        if buf.len() < total {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated AnyTLS frame payload",
            ));
        }
        Ok((
            Self {
                cmd,
                stream_id,
                data: buf[9..9 + data_len].to_vec(),
                padding_len,
            },
            total,
        ))
    }
}

/// MASQUE proxy mode (RFC 9298 `CONNECT-UDP` or RFC 9484 `CONNECT-IP`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MasqueMode {
    ConnectUdp,
    ConnectIp,
}

impl MasqueMode {
    pub const fn protocol_header(self) -> &'static str {
        match self {
            Self::ConnectUdp => "connect-udp",
            Self::ConnectIp => "connect-ip",
        }
    }
}

/// RFC 9297 HTTP Capsule frame (`[capsule_type(varint) | length(varint) | value]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MasqueCapsule {
    pub capsule_type: u64,
    pub payload: Vec<u8>,
}

impl MasqueCapsule {
    pub const DATAGRAM: u64 = 0x00;
    pub const ADDRESS_ASSIGN: u64 = 0x01;
    pub const ROUTE_ADVERTISEMENT: u64 = 0x03;

    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        let mut out = Vec::with_capacity(16 + self.payload.len());
        encode_quic_varint(self.capsule_type, &mut out)?;
        encode_quic_varint(self.payload.len() as u64, &mut out)?;
        out.extend_from_slice(&self.payload);
        Ok(out)
    }

    pub fn decode(buf: &[u8]) -> Result<(Self, usize), Error> {
        let (capsule_type, c1) = decode_quic_varint_slice(buf)?;
        let (len, c2) = decode_quic_varint_slice(&buf[c1..])?;
        let start = c1 + c2;
        let end = start + len as usize;
        if buf.len() < end {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated MASQUE HTTP capsule",
            ));
        }
        Ok((
            Self {
                capsule_type,
                payload: buf[start..end].to_vec(),
            },
            end,
        ))
    }
}

/// RFC 9298 / RFC 9484 HTTP/3 Datagram (`[quarter_stream_id(varint) | context_id(varint) | payload]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MasqueDatagram {
    pub quarter_stream_id: u64,
    pub context_id: u64,
    pub payload: Vec<u8>,
}

impl MasqueDatagram {
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        let mut out = Vec::with_capacity(16 + self.payload.len());
        encode_quic_varint(self.quarter_stream_id, &mut out)?;
        encode_quic_varint(self.context_id, &mut out)?;
        out.extend_from_slice(&self.payload);
        Ok(out)
    }

    pub fn decode(buf: &[u8]) -> Result<Self, Error> {
        let (quarter_stream_id, c1) = decode_quic_varint_slice(buf)?;
        let (context_id, c2) = decode_quic_varint_slice(&buf[c1..])?;
        Ok(Self {
            quarter_stream_id,
            context_id,
            payload: buf[c1 + c2..].to_vec(),
        })
    }

    /// Format the Extended CONNECT HTTP/3 request headers for `connect-udp` or `connect-ip`.
    pub fn format_connect_request(
        mode: MasqueMode,
        authority: &str,
        target: &TargetAddr,
    ) -> String {
        let path = match mode {
            MasqueMode::ConnectUdp => format!(
                "/.well-known/masque/udp/{}/{}/",
                target.host(),
                target.port()
            ),
            MasqueMode::ConnectIp => "/.well-known/masque/ip/*/*/".to_string(),
        };
        format!(
            "CONNECT {path} HTTP/3\r\n:protocol: {}\r\nHost: {authority}\r\nCapsule-Protocol: ?1\r\n\r\n",
            mode.protocol_header()
        )
    }
}

/// Multi-hop proxy chain (`Outbound A -> dial -> Outbound B -> ... -> Target`).
///
/// Built orthogonally by wrapping each upstream `Outbound` in `OutboundTransport`,
/// so any protocol (`Socks5`, `SS2022`, `VLESS`, `Trojan`, `HttpConnect`) can tunnel over any other!
#[derive(Debug)]
pub struct ChainOutbound {
    name: String,
    final_hop: Arc<dyn Outbound>,
    hop_names: Vec<String>,
}

impl ChainOutbound {
    /// Construct a multi-hop chain where `upstream_hop` dials the next hop's server address
    /// and `build_next_hop` constructs the downstream `Outbound` over `OutboundTransport(upstream_hop)`.
    pub fn two_hop<F>(
        name: impl Into<String>,
        upstream_hop: Arc<dyn Outbound>,
        build_next_hop: F,
    ) -> Self
    where
        F: FnOnce(Arc<dyn Transport>) -> Arc<dyn Outbound>,
    {
        let hop1_name = upstream_hop.name().to_string();
        let transport: Arc<dyn Transport> = Arc::new(OutboundTransport::new(upstream_hop));
        let final_hop = build_next_hop(transport);
        let hop2_name = final_hop.name().to_string();
        Self {
            name: name.into(),
            final_hop,
            hop_names: vec![hop1_name, hop2_name],
        }
    }

    pub fn hop_names(&self) -> &[String] {
        &self.hop_names
    }
}

impl Outbound for ChainOutbound {
    fn name(&self) -> &str {
        &self.name
    }

    fn protocol(&self) -> OutboundProtocol {
        OutboundProtocol::Chain
    }

    fn connect<'a>(
        &'a self,
        target: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        self.final_hop.connect(target)
    }
}
