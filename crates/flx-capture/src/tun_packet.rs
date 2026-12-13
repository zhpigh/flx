use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use crate::tun_dispatch::{
    TunPacketProcessor, TunProcessAction, build_icmp_unreachable_response, build_tcp_rst_response,
};

/// L4 transport protocol identifier extracted from an IPv4/IPv6 packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IpProtocol {
    Icmp,
    Tcp,
    Udp,
    IcmpV6,
    Other(u8),
}

impl IpProtocol {
    pub const fn from_u8(val: u8) -> Self {
        match val {
            1 => Self::Icmp,
            6 => Self::Tcp,
            17 => Self::Udp,
            58 => Self::IcmpV6,
            other => Self::Other(other),
        }
    }

    pub const fn to_u8(self) -> u8 {
        match self {
            Self::Icmp => 1,
            Self::Tcp => 6,
            Self::Udp => 17,
            Self::IcmpV6 => 58,
            Self::Other(v) => v,
        }
    }
}

/// Errors returned by strict bounds-checked L3/L4 packet parsing (0 panic, 0 OOM per L-007).
#[derive(Debug, Clone, PartialEq, Eq, Error, Serialize, Deserialize)]
pub enum TunPacketError {
    #[error("empty IP packet")]
    Empty,
    #[error("unsupported IP version {0}")]
    UnsupportedVersion(u8),
    #[error("truncated IP header")]
    TruncatedIpHeader,
    #[error("invalid IPv4 IHL {0} bytes")]
    InvalidIpv4Ihl(usize),
    #[error("invalid IP total length {total_len} for buffer {buf_len}")]
    InvalidTotalLength { total_len: usize, buf_len: usize },
    #[error("truncated or invalid L4 header")]
    InvalidL4Header,
    #[error("too many IPv6 extension headers")]
    TooManyIpv6Extensions,
}

/// Pure safe Rust zero-copy parsed view of a raw L3 IPv4 (RFC 791) or IPv6 (RFC 8200) packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedIpPacket<'a> {
    pub version: u8,
    pub src_ip: IpAddr,
    pub dst_ip: IpAddr,
    pub proto: IpProtocol,
    pub ttl_or_hop_limit: u8,
    pub header_len: usize,
    pub total_len: usize,
    pub src_port: Option<u16>,
    pub dst_port: Option<u16>,
    pub tcp_seq: Option<u32>,
    pub tcp_ack: Option<u32>,
    pub tcp_flags: Option<u8>,
    pub payload: &'a [u8],
    pub raw_ip: &'a [u8],
}

/// Compute standard RFC 1071 16-bit one's-complement Internet checksum.
pub fn rfc1071_checksum(data: &[u8]) -> u16 {
    let mut sum = checksum_accumulate(0, data);
    while (sum >> 16) != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

/// Verify that an IPv4 header's RFC 1071 checksum sums to `0x0000`.
pub fn verify_ipv4_header_checksum(header: &[u8]) -> bool {
    header.len() >= 20 && rfc1071_checksum(header) == 0
}

/// Compute IPv4/IPv6 pseudo-header + transport segment checksum (TCP/UDP/ICMPv6).
pub fn transport_checksum(src: IpAddr, dst: IpAddr, proto: u8, segment: &[u8]) -> u16 {
    let mut sum = 0u32;
    match (src, dst) {
        (IpAddr::V4(s), IpAddr::V4(d)) => {
            sum = checksum_accumulate(sum, &s.octets());
            sum = checksum_accumulate(sum, &d.octets());
            let len_u16 = segment.len().min(u16::MAX as usize) as u16;
            sum = checksum_accumulate(sum, &[0, proto, (len_u16 >> 8) as u8, len_u16 as u8]);
        }
        (IpAddr::V6(s), IpAddr::V6(d)) => {
            sum = checksum_accumulate(sum, &s.octets());
            sum = checksum_accumulate(sum, &d.octets());
            let len_u32 = segment.len() as u32;
            sum = checksum_accumulate(sum, &len_u32.to_be_bytes());
            sum = checksum_accumulate(sum, &[0, 0, 0, proto]);
        }
        _ => return 0,
    }
    sum = checksum_accumulate(sum, segment);
    while (sum >> 16) != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

fn checksum_accumulate(mut sum: u32, data: &[u8]) -> u32 {
    let mut chunks = data.chunks_exact(2);
    for c in &mut chunks {
        sum += u32::from(u16::from_be_bytes([c[0], c[1]]));
    }
    if let Some(&last) = chunks.remainder().first() {
        sum += u32::from(u16::from_be_bytes([last, 0]));
    }
    sum
}

/// Parse a raw L3 IPv4 (RFC 791) or IPv6 (RFC 8200) packet with strict bounds validation.
pub fn parse_l3_packet(raw: &[u8]) -> Result<ParsedIpPacket<'_>, TunPacketError> {
    if raw.is_empty() {
        return Err(TunPacketError::Empty);
    }
    match raw[0] >> 4 {
        4 => parse_ipv4(raw),
        6 => parse_ipv6(raw),
        other => Err(TunPacketError::UnsupportedVersion(other)),
    }
}

fn parse_ipv4(raw: &[u8]) -> Result<ParsedIpPacket<'_>, TunPacketError> {
    if raw.len() < 20 {
        return Err(TunPacketError::TruncatedIpHeader);
    }
    let ihl = ((raw[0] & 0x0f) as usize) * 4;
    if ihl < 20 || ihl > raw.len() {
        return Err(TunPacketError::InvalidIpv4Ihl(ihl));
    }
    let total_len = u16::from_be_bytes([raw[2], raw[3]]) as usize;
    if total_len < ihl || total_len > raw.len() {
        return Err(TunPacketError::InvalidTotalLength {
            total_len,
            buf_len: raw.len(),
        });
    }
    let pkt = &raw[..total_len];
    let ttl = pkt[8];
    let proto = IpProtocol::from_u8(pkt[9]);
    let src_ip = IpAddr::V4(Ipv4Addr::new(pkt[12], pkt[13], pkt[14], pkt[15]));
    let dst_ip = IpAddr::V4(Ipv4Addr::new(pkt[16], pkt[17], pkt[18], pkt[19]));
    parse_l4(
        4,
        src_ip,
        dst_ip,
        proto,
        ttl,
        ihl,
        total_len,
        &pkt[ihl..],
        pkt,
    )
}

fn parse_ipv6(raw: &[u8]) -> Result<ParsedIpPacket<'_>, TunPacketError> {
    if raw.len() < 40 {
        return Err(TunPacketError::TruncatedIpHeader);
    }
    let payload_len = u16::from_be_bytes([raw[4], raw[5]]) as usize;
    let total_len = 40usize
        .checked_add(payload_len)
        .ok_or(TunPacketError::InvalidTotalLength {
            total_len: usize::MAX,
            buf_len: raw.len(),
        })?;
    if total_len > raw.len() {
        return Err(TunPacketError::InvalidTotalLength {
            total_len,
            buf_len: raw.len(),
        });
    }
    let pkt = &raw[..total_len];
    let hop_limit = pkt[7];
    let mut s = [0u8; 16];
    let mut d = [0u8; 16];
    s.copy_from_slice(&pkt[8..24]);
    d.copy_from_slice(&pkt[24..40]);
    let src_ip = IpAddr::V6(Ipv6Addr::from(s));
    let dst_ip = IpAddr::V6(Ipv6Addr::from(d));

    let mut next_hdr = pkt[6];
    let mut offset = 40usize;
    for _ in 0..8 {
        match next_hdr {
            0 | 43 | 60 => {
                if offset + 2 > total_len {
                    return Err(TunPacketError::TruncatedIpHeader);
                }
                let ext_len = (pkt[offset + 1] as usize + 1) * 8;
                let next_offset = offset
                    .checked_add(ext_len)
                    .ok_or(TunPacketError::TruncatedIpHeader)?;
                if next_offset > total_len {
                    return Err(TunPacketError::TruncatedIpHeader);
                }
                next_hdr = pkt[offset];
                offset = next_offset;
            }
            44 => {
                if offset + 8 > total_len {
                    return Err(TunPacketError::TruncatedIpHeader);
                }
                next_hdr = pkt[offset];
                offset += 8;
            }
            _ => {
                let proto = IpProtocol::from_u8(next_hdr);
                return parse_l4(
                    6,
                    src_ip,
                    dst_ip,
                    proto,
                    hop_limit,
                    offset,
                    total_len,
                    &pkt[offset..],
                    pkt,
                );
            }
        }
    }
    Err(TunPacketError::TooManyIpv6Extensions)
}

#[allow(clippy::too_many_arguments)]
fn parse_l4<'a>(
    version: u8,
    src_ip: IpAddr,
    dst_ip: IpAddr,
    proto: IpProtocol,
    ttl_or_hop_limit: u8,
    header_len: usize,
    total_len: usize,
    l4: &'a [u8],
    raw_ip: &'a [u8],
) -> Result<ParsedIpPacket<'a>, TunPacketError> {
    match proto {
        IpProtocol::Tcp => {
            if l4.len() < 20 {
                return Err(TunPacketError::InvalidL4Header);
            }
            let src_port = u16::from_be_bytes([l4[0], l4[1]]);
            let dst_port = u16::from_be_bytes([l4[2], l4[3]]);
            let seq = u32::from_be_bytes([l4[4], l4[5], l4[6], l4[7]]);
            let ack = u32::from_be_bytes([l4[8], l4[9], l4[10], l4[11]]);
            let data_offset = ((l4[12] >> 4) as usize) * 4;
            if data_offset < 20 || data_offset > l4.len() {
                return Err(TunPacketError::InvalidL4Header);
            }
            Ok(ParsedIpPacket {
                version,
                src_ip,
                dst_ip,
                proto,
                ttl_or_hop_limit,
                header_len,
                total_len,
                src_port: Some(src_port),
                dst_port: Some(dst_port),
                tcp_seq: Some(seq),
                tcp_ack: Some(ack),
                tcp_flags: Some(l4[13]),
                payload: &l4[data_offset..],
                raw_ip,
            })
        }
        IpProtocol::Udp => {
            if l4.len() < 8 {
                return Err(TunPacketError::InvalidL4Header);
            }
            let src_port = u16::from_be_bytes([l4[0], l4[1]]);
            let dst_port = u16::from_be_bytes([l4[2], l4[3]]);
            let udp_len = u16::from_be_bytes([l4[4], l4[5]]) as usize;
            if udp_len < 8 || udp_len > l4.len() {
                return Err(TunPacketError::InvalidL4Header);
            }
            Ok(ParsedIpPacket {
                version,
                src_ip,
                dst_ip,
                proto,
                ttl_or_hop_limit,
                header_len,
                total_len,
                src_port: Some(src_port),
                dst_port: Some(dst_port),
                tcp_seq: None,
                tcp_ack: None,
                tcp_flags: None,
                payload: &l4[8..udp_len],
                raw_ip,
            })
        }
        IpProtocol::Icmp | IpProtocol::IcmpV6 => {
            if l4.len() < 8 {
                return Err(TunPacketError::InvalidL4Header);
            }
            Ok(ParsedIpPacket {
                version,
                src_ip,
                dst_ip,
                proto,
                ttl_or_hop_limit,
                header_len,
                total_len,
                src_port: None,
                dst_port: None,
                tcp_seq: None,
                tcp_ack: None,
                tcp_flags: None,
                payload: &l4[8..],
                raw_ip,
            })
        }
        IpProtocol::Other(_) => Ok(ParsedIpPacket {
            version,
            src_ip,
            dst_ip,
            proto,
            ttl_or_hop_limit,
            header_len,
            total_len,
            src_port: None,
            dst_port: None,
            tcp_seq: None,
            tcp_ack: None,
            tcp_flags: None,
            payload: l4,
            raw_ip,
        }),
    }
}
