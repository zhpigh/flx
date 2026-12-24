//! Concurrent and ordered RFC 5389/5780 multi-STUN probing routines.

use flx_core::VecMap;
use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use tokio::net::UdpSocket;
use tokio::time::timeout;

use crate::nat::{
    MAX_STUN_PACKET_BYTES, STUN_BINDING_REQUEST, STUN_BINDING_SUCCESS, STUN_MAGIC_COOKIE,
    StunPacket,
};

use super::nat_types::{ConcurrentStunReport, StunObservation, classify_detailed_nat};
use super::transport::TraversalSocket;

/// RFC 5780 / RFC 3489 CHANGE-REQUEST STUN attribute type.
pub const STUN_ATTR_CHANGE_REQUEST: u16 = 0x0003;
const CHANGE_IP_FLAG: u32 = 0x0000_0004;
const CHANGE_PORT_FLAG: u32 = 0x0000_0002;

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

/// Probe `>= 2` STUN servers in strict send order over a `TraversalSocket` to accurately
/// distinguish `EndpointIndependent` (Cone) from `AddressPortDependent` (Symmetric) and
/// measure deterministic sequential `port_stride`.
pub async fn probe_stun_ordered_socket(
    sock: &TraversalSocket,
    servers: &[SocketAddr],
    per_probe_timeout: Duration,
) -> ConcurrentStunReport {
    let local_addr = sock
        .local_addr()
        .unwrap_or_else(|_| SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0));
    let mut observations = Vec::with_capacity(servers.len());
    let mut best_rtt: Option<u32> = None;
    let mut buf = [0u8; 1500];

    for &srv in servers {
        let mut tx_id = [0u8; 12];
        if getrandom::fill(&mut tx_id).is_err() {
            continue;
        }
        let pkt = StunPacket::binding_request(tx_id).encode();
        let started = Instant::now();
        if sock.send_to(&pkt, srv).await.is_err() {
            continue;
        }
        let deadline = started + per_probe_timeout;
        while let Some(rem) = deadline.checked_duration_since(Instant::now()) {
            match timeout(rem, sock.recv_from(&mut buf)).await {
                Ok(Ok((n, _src))) => {
                    if let Ok(resp) = StunPacket::decode(&buf[..n])
                        && resp.msg_type == STUN_BINDING_SUCCESS
                        && resp.transaction_id == tx_id
                        && let Some(mapped) = resp.xor_mapped_addr
                    {
                        let rtt_ms = started.elapsed().as_millis() as u32;
                        best_rtt = Some(best_rtt.map_or(rtt_ms, |prev| prev.min(rtt_ms)));
                        observations.push(StunObservation {
                            server: srv,
                            mapped_addr: mapped,
                            rtt_ms,
                        });
                        break;
                    }
                }
                _ => break,
            }
        }
    }

    let (nat_type, stride) =
        classify_detailed_nat(local_addr, &observations, false, false, servers.len());
    ConcurrentStunReport {
        local_addr,
        probes_succeeded: observations.len(),
        observations,
        nat_type,
        stride,
        change_ip_supported: false,
        change_port_supported: false,
        probes_attempted: servers.len(),
        best_rtt_ms: best_rtt,
    }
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
    let mut pending: VecMap<[u8; 12], (usize, SocketAddr, Instant)> = VecMap::new();
    for (idx, &srv) in servers.iter().enumerate() {
        let mut tx_id = [0u8; 12];
        if getrandom::fill(&mut tx_id).is_err() {
            continue;
        }
        let pkt = StunPacket::binding_request(tx_id).encode();
        if sock.send_to(&pkt, srv).await.is_ok() {
            pending.insert(tx_id, (idx, srv, Instant::now()));
        }
    }

    let mut indexed: Vec<(usize, StunObservation)> = Vec::with_capacity(servers.len());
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
                    && let Some((idx, srv, started)) = pending.remove(&resp.transaction_id)
                {
                    let rtt_ms = started.elapsed().as_millis() as u32;
                    best_rtt = Some(best_rtt.map_or(rtt_ms, |prev| prev.min(rtt_ms)));
                    indexed.push((
                        idx,
                        StunObservation {
                            server: srv,
                            mapped_addr: mapped,
                            rtt_ms,
                        },
                    ));
                }
            }
            _ => break,
        }
    }
    flx_core::compact_sort_by_key(&mut indexed, |(idx, _)| *idx);
    let observations: Vec<StunObservation> = indexed.into_iter().map(|(_, obs)| obs).collect();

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
