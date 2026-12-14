use std::io::{Error, ErrorKind};
use std::sync::Arc;

use flx_core::OutboundProtocol;
use flx_core::outbound::{BoxFuture, BoxedStream};
use flx_core::{Outbound, OutboundError, TargetAddr, Transport};

use crate::addr::{decode_quic_varint_slice, encode_quic_varint};
pub use crate::anytls_wire::{AnyTlsCommand, AnyTlsFrame, AnyTlsPaddingScheme};
use crate::transport::OutboundTransport;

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
