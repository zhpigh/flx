//! Concurrent multi-STUN probing, fine-grained NAT classification (Full-Cone / Restricted /
//! Port-Restricted / Symmetric), and Symmetric NAT Birthday-Paradox UDP hole punching.

use std::collections::BTreeSet;
use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use flx_core::VecMap;

use serde::{Deserialize, Serialize};
use tokio::net::UdpSocket;
use tokio::time::timeout;

use crate::nat::{
    MAX_STUN_PACKET_BYTES, STUN_BINDING_REQUEST, STUN_BINDING_SUCCESS, STUN_MAGIC_COOKIE,
    StunPacket,
};
use crate::stun_client::{NatType, is_globally_routable_ip};

/// RFC 5780 / RFC 3489 CHANGE-REQUEST STUN attribute type.
pub const STUN_ATTR_CHANGE_REQUEST: u16 = 0x0003;
const CHANGE_IP_FLAG: u32 = 0x0000_0004;
const CHANGE_PORT_FLAG: u32 = 0x0000_0002;

/// Fine-grained NAT mapping and filtering behavior classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DetailedNatType {
    OpenInternet,
    FullCone,
    RestrictedCone,
    PortRestrictedCone,
    Symmetric,
    UdpBlocked,
    #[default]
    Unknown,
}

impl DetailedNatType {
    pub const fn can_assist_peer_relay(self) -> bool {
        matches!(
            self,
            Self::OpenInternet | Self::FullCone | Self::RestrictedCone
        )
    }

    pub const fn is_cone(self) -> bool {
        matches!(
            self,
            Self::FullCone | Self::RestrictedCone | Self::PortRestrictedCone
        )
    }

    pub const fn needs_birthday_punch(self) -> bool {
        matches!(self, Self::Symmetric)
    }

    pub const fn to_coarse(self) -> NatType {
        match self {
            Self::OpenInternet => NatType::OpenInternet,
            Self::FullCone | Self::RestrictedCone | Self::PortRestrictedCone => {
                NatType::FullOrRestrictedCone
            }
            Self::Symmetric => NatType::Symmetric,
            Self::UdpBlocked => NatType::UdpBlocked,
            Self::Unknown => NatType::Unknown,
        }
    }
}

/// Port allocation stride inferred across distinct STUN server observations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NatStridePattern {
    Fixed,
    Sequential { delta: i32 },
    Random,
}

/// Single verified STUN server reflexive observation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StunObservation {
    pub server: SocketAddr,
    pub mapped_addr: SocketAddr,
    pub rtt_ms: u32,
}

/// Result of concurrent multi-STUN probing and NAT classification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConcurrentStunReport {
    pub local_addr: SocketAddr,
    pub observations: Vec<StunObservation>,
    pub nat_type: DetailedNatType,
    pub stride: NatStridePattern,
    pub change_ip_supported: bool,
    pub change_port_supported: bool,
    pub probes_attempted: usize,
    pub probes_succeeded: usize,
    pub best_rtt_ms: Option<u32>,
}

/// Encode an RFC 5389/5780 STUN Binding Request carrying a `CHANGE-REQUEST` attribute.
pub fn encode_stun_change_request(tx_id: [u8; 12], change_ip: bool, change_port: bool) -> Vec<u8> {
    let mut flags = 0u32;
    if change_ip {
        flags |= CHANGE_IP_FLAG;
    }
    if change_port {
        flags |= CHANGE_PORT_FLAG;
    }
    let mut out = Vec::with_capacity(28);
    out.extend_from_slice(&STUN_BINDING_REQUEST.to_be_bytes());
    out.extend_from_slice(&8u16.to_be_bytes());
    out.extend_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
    out.extend_from_slice(&tx_id);
    out.extend_from_slice(&STUN_ATTR_CHANGE_REQUEST.to_be_bytes());
    out.extend_from_slice(&4u16.to_be_bytes());
    out.extend_from_slice(&flags.to_be_bytes());
    out
}

/// Decode the optional `CHANGE-REQUEST` `(change_ip, change_port)` flags from a STUN request.
pub fn decode_stun_change_request(buf: &[u8]) -> Result<Option<(bool, bool)>, Error> {
    if buf.len() < 20 || buf.len() > MAX_STUN_PACKET_BYTES {
        return Err(Error::new(ErrorKind::InvalidData, "invalid STUN length"));
    }
    let msg_len = u16::from_be_bytes([buf[2], buf[3]]) as usize;
    let total = 20usize
        .checked_add(msg_len)
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, "STUN length overflow"))?;
    if total > buf.len() {
        return Err(Error::new(ErrorKind::UnexpectedEof, "truncated STUN body"));
    }
    let mut pos = 20;
    while pos + 4 <= total {
        let attr_type = u16::from_be_bytes([buf[pos], buf[pos + 1]]);
        let attr_len = u16::from_be_bytes([buf[pos + 2], buf[pos + 3]]) as usize;
        let val_start = pos + 4;
        let val_end = val_start
            .checked_add(attr_len)
            .ok_or_else(|| Error::new(ErrorKind::InvalidData, "STUN attr overflow"))?;
        if val_end > total {
            return Err(Error::new(ErrorKind::UnexpectedEof, "truncated STUN attr"));
        }
        if attr_type == STUN_ATTR_CHANGE_REQUEST && attr_len >= 4 {
            let flags = u32::from_be_bytes([
                buf[val_start],
                buf[val_start + 1],
                buf[val_start + 2],
                buf[val_start + 3],
            ]);
            return Ok(Some((
                (flags & CHANGE_IP_FLAG) != 0,
                (flags & CHANGE_PORT_FLAG) != 0,
            )));
        }
        let padded = (attr_len + 3) & !3;
        pos = val_start
            .checked_add(padded)
            .ok_or_else(|| Error::new(ErrorKind::InvalidData, "STUN padding overflow"))?;
    }
    Ok(None)
}

/// Concurrently send STUN Binding Requests to all `servers` on the same `UdpSocket`,
/// collect replies in a single receive loop, and classify NAT behavior + port stride.
pub async fn probe_stun_concurrent(
    sock: &UdpSocket,
    servers: &[SocketAddr],
    total_timeout: Duration,
) -> ConcurrentStunReport {
    probe_stun_with_filtering(sock, servers, None, total_timeout).await
}

/// Concurrent multi-STUN probe with optional RFC 5780 CHANGE-REQUEST filtering tests to
/// distinguish `FullCone`, `RestrictedCone`, and `PortRestrictedCone`.
pub async fn probe_stun_with_filtering(
    sock: &UdpSocket,
    servers: &[SocketAddr],
    filter_probe_timeout: Option<Duration>,
    total_timeout: Duration,
) -> ConcurrentStunReport {
    let local_addr = sock
        .local_addr()
        .unwrap_or_else(|_| SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0));
    let mut pending: VecMap<[u8; 12], (SocketAddr, Instant)> = VecMap::new();
    for &srv in servers {
        let mut tx_id = [0u8; 12];
        if getrandom::fill(&mut tx_id).is_err() {
            continue;
        }
        let pkt = StunPacket::binding_request(tx_id).encode();
        if sock.send_to(&pkt, srv).await.is_ok() {
            pending.insert(tx_id, (srv, Instant::now()));
        }
    }

    let mut observations = Vec::with_capacity(servers.len());
    let mut best_rtt: Option<u32> = None;
    let deadline = Instant::now() + total_timeout;
    let mut buf = [0u8; 1500];

    while !pending.is_empty() {
        let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
            break;
        };
        match timeout(rem, sock.recv_from(&mut buf)).await {
            Ok(Ok((n, _src))) => {
                if let Ok(resp) = StunPacket::decode(&buf[..n])
                    && resp.msg_type == STUN_BINDING_SUCCESS
                    && let Some(mapped) = resp.xor_mapped_addr
                    && let Some((srv, started)) = pending.remove(&resp.transaction_id)
                {
                    let rtt_ms = started.elapsed().as_millis() as u32;
                    best_rtt = Some(best_rtt.map_or(rtt_ms, |prev| prev.min(rtt_ms)));
                    observations.push(StunObservation {
                        server: srv,
                        mapped_addr: mapped,
                        rtt_ms,
                    });
                }
            }
            _ => break,
        }
    }

    let mut change_ip_ok = false;
    let mut change_port_ok = false;
    if let Some(wait) = filter_probe_timeout
        && let Some(first) = observations.first()
    {
        change_ip_ok = send_change_probe(sock, first.server, true, true, wait).await;
        if change_ip_ok {
            change_port_ok = true;
        } else {
            change_port_ok = send_change_probe(sock, first.server, false, true, wait).await;
        }
    }

    let (nat_type, stride) = classify_detailed_nat(
        local_addr,
        &observations,
        change_ip_ok,
        change_port_ok,
        servers.len(),
    );
    ConcurrentStunReport {
        local_addr,
        probes_succeeded: observations.len(),
        observations,
        nat_type,
        stride,
        change_ip_supported: change_ip_ok,
        change_port_supported: change_port_ok,
        probes_attempted: servers.len(),
        best_rtt_ms: best_rtt,
    }
}

async fn send_change_probe(
    sock: &UdpSocket,
    server: SocketAddr,
    change_ip: bool,
    change_port: bool,
    wait: Duration,
) -> bool {
    let mut tx_id = [0u8; 12];
    if getrandom::fill(&mut tx_id).is_err() {
        return false;
    }
    let req = encode_stun_change_request(tx_id, change_ip, change_port);
    if sock.send_to(&req, server).await.is_err() {
        return false;
    }
    let deadline = Instant::now() + wait;
    let mut buf = [0u8; 1500];
    while let Some(rem) = deadline.checked_duration_since(Instant::now()) {
        match timeout(rem, sock.recv_from(&mut buf)).await {
            Ok(Ok((n, _))) => {
                if let Ok(resp) = StunPacket::decode(&buf[..n])
                    && resp.msg_type == STUN_BINDING_SUCCESS
                    && resp.transaction_id == tx_id
                {
                    return true;
                }
            }
            _ => return false,
        }
    }
    false
}

/// Pure classifier returning `(DetailedNatType, NatStridePattern)`.
pub fn classify_detailed_nat(
    local_addr: SocketAddr,
    observations: &[StunObservation],
    change_ip_ok: bool,
    change_port_ok: bool,
    probes_attempted: usize,
) -> (DetailedNatType, NatStridePattern) {
    if probes_attempted == 0 {
        return (DetailedNatType::Unknown, NatStridePattern::Fixed);
    }
    if observations.is_empty() {
        return (DetailedNatType::UdpBlocked, NatStridePattern::Fixed);
    }
    let unique_mapped: BTreeSet<SocketAddr> = observations.iter().map(|o| o.mapped_addr).collect();
    if unique_mapped.len() >= 2 {
        let stride = infer_port_stride(observations);
        return (DetailedNatType::Symmetric, stride);
    }
    let mapped = observations[0].mapped_addr;
    if mapped == local_addr && is_globally_routable_ip(mapped.ip()) {
        return (DetailedNatType::OpenInternet, NatStridePattern::Fixed);
    }
    if change_ip_ok {
        return (DetailedNatType::FullCone, NatStridePattern::Fixed);
    }
    if change_port_ok {
        return (DetailedNatType::RestrictedCone, NatStridePattern::Fixed);
    }
    (DetailedNatType::PortRestrictedCone, NatStridePattern::Fixed)
}

/// Infer port allocation stride from ordered multi-STUN observations.
pub fn infer_port_stride(observations: &[StunObservation]) -> NatStridePattern {
    if observations.len() < 2 {
        return NatStridePattern::Fixed;
    }
    let ports: Vec<i32> = observations
        .iter()
        .map(|o| i32::from(o.mapped_addr.port()))
        .collect();
    if ports.iter().all(|&p| p == ports[0]) {
        return NatStridePattern::Fixed;
    }
    let first_delta = ports[1] - ports[0];
    if first_delta != 0
        && first_delta.abs() <= 64
        && ports.windows(2).all(|w| w[1] - w[0] == first_delta)
    {
        return NatStridePattern::Sequential { delta: first_delta };
    }
    NatStridePattern::Random
}
