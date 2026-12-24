//! IPv4/IPv6 UDP/QUIC packet classification, anti-loop protection, and checksum-valid UDP builders (0 `unsafe`).

use flx_core::VecMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use serde::Serialize;

use crate::tun_packet::{ParsedIpPacket, rfc1071_checksum, transport_checksum};

pub const DEFAULT_TUN_BYPASS_FWMARK: u32 = 0x0000_0001;

/// High-level UDP transport classification for transparent TUN packets (RSI #06 `Serialize`-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UdpTransportKind {
    Quic,
    Dns,
    RawUdp,
}

/// Parsed RFC 9000 QUIC Long Header metadata (L-007 strict bounds checked, 0 panics).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct QuicPacketInfo {
    pub version: u32,
    pub is_initial: bool,
    pub dcid_len: u8,
    pub scid_len: u8,
}

/// Pure-safe bounds-checked RFC 9000 QUIC Long Header detector (v1 `0x00000001` & v2 `0x6b3343cf`).
pub fn inspect_quic_long_header(payload: &[u8]) -> Option<QuicPacketInfo> {
    if payload.len() < 7 {
        return None;
    }
    let first = payload[0];
    // Bit 7 (Header Form) == 1 (Long) and Bit 6 (Fixed Bit) == 1
    if (first & 0xC0) != 0xC0 {
        return None;
    }
    let version = u32::from_be_bytes([payload[1], payload[2], payload[3], payload[4]]);
    if version == 0 {
        return None;
    }
    let dcid_len = payload[5];
    let scid_len_pos = 6usize.checked_add(dcid_len as usize)?;
    let scid_len = *payload.get(scid_len_pos)?;
    let end = scid_len_pos
        .checked_add(1)?
        .checked_add(scid_len as usize)?;
    if end > payload.len() {
        return None;
    }
    let is_initial = match version {
        0x6b33_43cf => ((first >> 4) & 0x03) == 0x01,
        _ => ((first >> 4) & 0x03) == 0x00,
    };
    Some(QuicPacketInfo {
        version,
        is_initial,
        dcid_len,
        scid_len,
    })
}

/// Classify a UDP datagram payload into QUIC, DNS, or generic raw UDP.
pub fn classify_udp_payload(
    dst_port: u16,
    payload: &[u8],
) -> (UdpTransportKind, Option<QuicPacketInfo>) {
    if let Some(quic) = inspect_quic_long_header(payload) {
        return (UdpTransportKind::Quic, Some(quic));
    }
    if dst_port == 443 && !payload.is_empty() && (payload[0] & 0x40) != 0 {
        return (UdpTransportKind::Quic, None);
    }
    if dst_port == 53 && payload.len() >= 12 {
        return (UdpTransportKind::Dns, None);
    }
    (UdpTransportKind::RawUdp, None)
}

/// Anti-loop guard preventing daemon/proxy/loopback/low-TTL packets from re-entering TUN capture.
#[derive(Debug, Clone)]
pub struct TunLoopGuard {
    protected_endpoints: VecMap<SocketAddr, ()>,
    protected_ips: VecMap<IpAddr, ()>,
    bypass_fwmark: u32,
    min_ttl_or_hop_limit: u8,
}

impl Default for TunLoopGuard {
    fn default() -> Self {
        Self {
            protected_endpoints: VecMap::new(),
            protected_ips: VecMap::new(),
            bypass_fwmark: DEFAULT_TUN_BYPASS_FWMARK,
            min_ttl_or_hop_limit: 1,
        }
    }
}

fn normalize_loop_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        IpAddr::V4(_) => ip,
    }
}

impl TunLoopGuard {
    pub fn protect_endpoint(&mut self, addr: SocketAddr) {
        self.protected_endpoints.insert(
            SocketAddr::new(normalize_loop_ip(addr.ip()), addr.port()),
            (),
        );
    }

    pub fn protect_ip(&mut self, ip: IpAddr) {
        self.protected_ips.insert(normalize_loop_ip(ip), ());
    }

    pub fn clear_protected_ips(&mut self) {
        self.protected_ips.clear();
    }

    pub fn bypass_fwmark(&self) -> u32 {
        self.bypass_fwmark
    }

    /// Return `Some(reason)` when the packet MUST bypass TUN capture to prevent a forwarding loop.
    pub fn check_loop(
        &self,
        parsed: &ParsedIpPacket<'_>,
        packet_mark: Option<u32>,
    ) -> Option<&'static str> {
        if self.bypass_fwmark != 0 && packet_mark == Some(self.bypass_fwmark) {
            return Some("fwmark_bypass");
        }
        if parsed.ttl_or_hop_limit <= self.min_ttl_or_hop_limit {
            return Some("ttl_loop_guard");
        }
        let dst_ip = normalize_loop_ip(parsed.dst_ip);
        let src_ip = normalize_loop_ip(parsed.src_ip);
        if dst_ip.is_loopback() || src_ip.is_loopback() {
            return Some("loopback_anti_loop");
        }
        if dst_ip.is_multicast() || dst_ip.is_unspecified() {
            return Some("multicast_or_unspecified_bypass");
        }
        if let IpAddr::V4(v4) = dst_ip
            && v4.is_broadcast()
        {
            return Some("broadcast_bypass");
        }
        if self.protected_ips.contains_key(&dst_ip) {
            return Some("protected_outbound_ip");
        }
        if let Some(port) = parsed.dst_port
            && self
                .protected_endpoints
                .contains_key(&SocketAddr::new(dst_ip, port))
        {
            return Some("protected_outbound_endpoint");
        }
        None
    }
}

/// Construct a checksum-valid IPv4 UDP packet (RFC 791 + RFC 1071 + UDP pseudo-header checksum).
pub fn build_ipv4_udp_packet(
    src: Ipv4Addr,
    dst: Ipv4Addr,
    src_port: u16,
    dst_port: u16,
    ttl: u8,
    payload: &[u8],
) -> Vec<u8> {
    let udp_len = (8 + payload.len()) as u16;
    let total_len = (20 + udp_len as usize) as u16;
    let mut udp = Vec::with_capacity(udp_len as usize);
    udp.extend_from_slice(&src_port.to_be_bytes());
    udp.extend_from_slice(&dst_port.to_be_bytes());
    udp.extend_from_slice(&udp_len.to_be_bytes());
    udp.extend_from_slice(&[0, 0]);
    udp.extend_from_slice(payload);
    let cksum = transport_checksum(IpAddr::V4(src), IpAddr::V4(dst), 17, &udp);
    let final_ck = if cksum == 0 { 0xFFFF } else { cksum };
    udp[6..8].copy_from_slice(&final_ck.to_be_bytes());

    let mut pkt = Vec::with_capacity(total_len as usize);
    pkt.push(0x45);
    pkt.push(0x00);
    pkt.extend_from_slice(&total_len.to_be_bytes());
    pkt.extend_from_slice(&[0x00, 0x00, 0x40, 0x00]);
    pkt.push(ttl);
    pkt.push(17);
    pkt.extend_from_slice(&[0x00, 0x00]);
    pkt.extend_from_slice(&src.octets());
    pkt.extend_from_slice(&dst.octets());
    let ip_ck = rfc1071_checksum(&pkt[..20]);
    pkt[10..12].copy_from_slice(&ip_ck.to_be_bytes());
    pkt.extend_from_slice(&udp);
    pkt
}

/// Construct a checksum-valid IPv6 UDP packet (RFC 8200 + mandatory UDP pseudo-header checksum).
pub fn build_ipv6_udp_packet(
    src: Ipv6Addr,
    dst: Ipv6Addr,
    src_port: u16,
    dst_port: u16,
    hop_limit: u8,
    payload: &[u8],
) -> Vec<u8> {
    let udp_len = (8 + payload.len()) as u16;
    let mut udp = Vec::with_capacity(udp_len as usize);
    udp.extend_from_slice(&src_port.to_be_bytes());
    udp.extend_from_slice(&dst_port.to_be_bytes());
    udp.extend_from_slice(&udp_len.to_be_bytes());
    udp.extend_from_slice(&[0, 0]);
    udp.extend_from_slice(payload);
    let cksum = transport_checksum(IpAddr::V6(src), IpAddr::V6(dst), 17, &udp);
    let final_ck = if cksum == 0 { 0xFFFF } else { cksum };
    udp[6..8].copy_from_slice(&final_ck.to_be_bytes());

    let mut pkt = Vec::with_capacity(40 + udp.len());
    pkt.extend_from_slice(&[0x60, 0x00, 0x00, 0x00]);
    pkt.extend_from_slice(&udp_len.to_be_bytes());
    pkt.push(17);
    pkt.push(hop_limit);
    pkt.extend_from_slice(&src.octets());
    pkt.extend_from_slice(&dst.octets());
    pkt.extend_from_slice(&udp);
    pkt
}

/// Build a checksum-valid IPv4/IPv6 UDP reply packet swapping `(src, dst)` of an inbound request.
pub fn build_udp_reply_packet(
    req_src: SocketAddr,
    req_dst: SocketAddr,
    reply_payload: &[u8],
) -> Option<Vec<u8>> {
    match (req_dst.ip(), req_src.ip()) {
        (IpAddr::V4(s), IpAddr::V4(d)) => Some(build_ipv4_udp_packet(
            s,
            d,
            req_dst.port(),
            req_src.port(),
            64,
            reply_payload,
        )),
        (IpAddr::V6(s), IpAddr::V6(d)) => Some(build_ipv6_udp_packet(
            s,
            d,
            req_dst.port(),
            req_src.port(),
            64,
            reply_payload,
        )),
        _ => None,
    }
}
