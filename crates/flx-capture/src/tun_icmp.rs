//! Pure-safe IPv4 ICMP (Protocol 1) Echo Request/Reply parsing, checksum verification,
//! authentic reply synthesis, and Subnet Router SNAT / reverse-NAT rewriting (0 `unsafe`).

use std::net::Ipv4Addr;

use crate::tun_packet::{TunPacketError, rfc1071_checksum, verify_ipv4_header_checksum};

/// ICMPv4 Echo Reply type (RFC 792).
pub const ICMP_TYPE_ECHO_REPLY: u8 = 0;
/// ICMPv4 Echo Request type (RFC 792).
pub const ICMP_TYPE_ECHO_REQUEST: u8 = 8;
/// ICMPv4 Echo Request/Reply code (RFC 792).
pub const ICMP_CODE_ECHO: u8 = 0;
/// Default IPv4 TTL for synthesized ICMP Echo replies.
pub const DEFAULT_ICMP_TTL: u8 = 64;

/// Zero-copy parsed view of an IPv4 ICMP Echo Request or Echo Reply packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IcmpEchoView<'a> {
    pub src_ip: Ipv4Addr,
    pub dst_ip: Ipv4Addr,
    pub ttl: u8,
    pub header_len: usize,
    pub total_len: usize,
    pub icmp_type: u8,
    pub icmp_code: u8,
    pub identifier: u16,
    pub sequence: u16,
    pub payload: &'a [u8],
    pub ip_checksum_valid: bool,
    pub icmp_checksum_valid: bool,
}

impl IcmpEchoView<'_> {
    pub const fn is_echo_request(&self) -> bool {
        self.icmp_type == ICMP_TYPE_ECHO_REQUEST && self.icmp_code == ICMP_CODE_ECHO
    }

    pub const fn is_echo_reply(&self) -> bool {
        self.icmp_type == ICMP_TYPE_ECHO_REPLY && self.icmp_code == ICMP_CODE_ECHO
    }

    pub const fn checksums_valid(&self) -> bool {
        self.ip_checksum_valid && self.icmp_checksum_valid
    }
}

/// Returns `true` when `ip` falls inside the RFC 6598 Mesh CGNAT overlay (`100.64.0.0/10`).
pub const fn is_cgnat_mesh_v4(ip: Ipv4Addr) -> bool {
    let oct = ip.octets();
    oct[0] == 100 && (oct[1] & 0xC0) == 64
}

/// Strictly parse an IPv4 ICMP Echo Request (type 8) or Echo Reply (type 0) packet.
pub fn parse_ipv4_icmp_echo(raw: &[u8]) -> Result<IcmpEchoView<'_>, TunPacketError> {
    if raw.is_empty() {
        return Err(TunPacketError::Empty);
    }
    let version = raw[0] >> 4;
    if version != 4 {
        return Err(TunPacketError::UnsupportedVersion(version));
    }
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
    if pkt[9] != 1 {
        return Err(TunPacketError::InvalidL4Header);
    }
    let icmp = &pkt[ihl..];
    if icmp.len() < 8 {
        return Err(TunPacketError::InvalidL4Header);
    }
    let icmp_type = icmp[0];
    let icmp_code = icmp[1];
    if !matches!(icmp_type, ICMP_TYPE_ECHO_REPLY | ICMP_TYPE_ECHO_REQUEST)
        || icmp_code != ICMP_CODE_ECHO
    {
        return Err(TunPacketError::InvalidL4Header);
    }
    Ok(IcmpEchoView {
        src_ip: Ipv4Addr::new(pkt[12], pkt[13], pkt[14], pkt[15]),
        dst_ip: Ipv4Addr::new(pkt[16], pkt[17], pkt[18], pkt[19]),
        ttl: pkt[8],
        header_len: ihl,
        total_len,
        icmp_type,
        icmp_code,
        identifier: u16::from_be_bytes([icmp[4], icmp[5]]),
        sequence: u16::from_be_bytes([icmp[6], icmp[7]]),
        payload: &icmp[8..],
        ip_checksum_valid: verify_ipv4_header_checksum(&pkt[..ihl]),
        icmp_checksum_valid: rfc1071_checksum(icmp) == 0,
    })
}

/// Verify both the IPv4 header checksum and ICMP RFC 1071 checksum on a raw packet.
pub fn verify_ipv4_icmp_checksums(raw: &[u8]) -> bool {
    parse_ipv4_icmp_echo(raw).is_ok_and(|v| v.checksums_valid())
}

/// Construct a checksum-valid IPv4 ICMP Echo Request or Echo Reply packet (RFC 791 + RFC 792).
pub fn build_ipv4_icmp_echo(
    src: Ipv4Addr,
    dst: Ipv4Addr,
    icmp_type: u8,
    identifier: u16,
    sequence: u16,
    ttl: u8,
    payload: &[u8],
) -> Vec<u8> {
    let icmp_len = 8usize.saturating_add(payload.len());
    let total_len = 20usize.saturating_add(icmp_len).min(u16::MAX as usize);
    let capped_payload = &payload[..total_len.saturating_sub(28)];

    let mut icmp = Vec::with_capacity(8 + capped_payload.len());
    icmp.push(icmp_type);
    icmp.push(ICMP_CODE_ECHO);
    icmp.extend_from_slice(&[0x00, 0x00]);
    icmp.extend_from_slice(&identifier.to_be_bytes());
    icmp.extend_from_slice(&sequence.to_be_bytes());
    icmp.extend_from_slice(capped_payload);
    let icmp_ck = rfc1071_checksum(&icmp);
    icmp[2..4].copy_from_slice(&icmp_ck.to_be_bytes());

    let mut pkt = Vec::with_capacity(20 + icmp.len());
    pkt.push(0x45);
    pkt.push(0x00);
    pkt.extend_from_slice(&((20 + icmp.len()) as u16).to_be_bytes());
    pkt.extend_from_slice(&[0x00, 0x00, 0x40, 0x00]);
    pkt.push(ttl);
    pkt.push(1); // IPPROTO_ICMP
    pkt.extend_from_slice(&[0x00, 0x00]);
    pkt.extend_from_slice(&src.octets());
    pkt.extend_from_slice(&dst.octets());
    let ip_ck = rfc1071_checksum(&pkt[..20]);
    pkt[10..12].copy_from_slice(&ip_ck.to_be_bytes());
    pkt.extend_from_slice(&icmp);
    pkt
}

/// Construct a checksum-valid IPv4 ICMP Echo Request (type 8, code 0).
pub fn build_ipv4_icmp_echo_request(
    src: Ipv4Addr,
    dst: Ipv4Addr,
    identifier: u16,
    sequence: u16,
    ttl: u8,
    payload: &[u8],
) -> Vec<u8> {
    build_ipv4_icmp_echo(
        src,
        dst,
        ICMP_TYPE_ECHO_REQUEST,
        identifier,
        sequence,
        ttl,
        payload,
    )
}

/// Construct a checksum-valid IPv4 ICMP Echo Reply (type 0, code 0).
pub fn build_ipv4_icmp_echo_reply(
    src: Ipv4Addr,
    dst: Ipv4Addr,
    identifier: u16,
    sequence: u16,
    ttl: u8,
    payload: &[u8],
) -> Vec<u8> {
    build_ipv4_icmp_echo(
        src,
        dst,
        ICMP_TYPE_ECHO_REPLY,
        identifier,
        sequence,
        ttl,
        payload,
    )
}

/// Synthesize a checksum-valid ICMP Echo Reply for an inbound IPv4 ICMP Echo Request,
/// swapping `src_ip`/`dst_ip` and preserving `identifier`, `sequence`, and payload.
pub fn build_icmp_echo_reply_from_request(req_raw: &[u8], reply_ttl: u8) -> Option<Vec<u8>> {
    let view = parse_ipv4_icmp_echo(req_raw).ok()?;
    if !view.is_echo_request() {
        return None;
    }
    Some(build_ipv4_icmp_echo_reply(
        view.dst_ip,
        view.src_ip,
        view.identifier,
        view.sequence,
        reply_ttl.max(1),
        view.payload,
    ))
}

/// Rewrite IPv4 `src`/`dst`, optional ICMP `identifier`, and optional TTL decrement on an
/// IPv4 ICMP Echo packet, accurately recomputing both IPv4 header and ICMP checksums.
/// Returns `None` if `decrement_ttl` is set and `ttl <= 1` (prevents forwarding loops).
pub fn rewrite_ipv4_icmp_nat(
    raw: &[u8],
    new_src: Option<Ipv4Addr>,
    new_dst: Option<Ipv4Addr>,
    new_identifier: Option<u16>,
    decrement_ttl: bool,
) -> Option<Vec<u8>> {
    let view = parse_ipv4_icmp_echo(raw).ok()?;
    let next_ttl = if decrement_ttl {
        if view.ttl <= 1 {
            return None;
        }
        view.ttl - 1
    } else {
        view.ttl
    };
    Some(build_ipv4_icmp_echo(
        new_src.unwrap_or(view.src_ip),
        new_dst.unwrap_or(view.dst_ip),
        view.icmp_type,
        new_identifier.unwrap_or(view.identifier),
        view.sequence,
        next_ttl,
        view.payload,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icmp_echo_request_reply_and_nat_rewrite_preserve_exact_checksums() {
        let req = build_ipv4_icmp_echo_request(
            Ipv4Addr::new(100, 64, 1, 1),
            Ipv4Addr::new(192, 168, 55, 10),
            0x1234,
            7,
            64,
            b"flx-mesh-ping-payload",
        );
        let parsed = parse_ipv4_icmp_echo(&req).expect("parse req");
        assert!(parsed.is_echo_request());
        assert!(parsed.checksums_valid());
        assert_eq!(parsed.identifier, 0x1234);
        assert_eq!(parsed.sequence, 7);
        assert_eq!(parsed.payload, b"flx-mesh-ping-payload");

        let reply = build_icmp_echo_reply_from_request(&req, 64).expect("reply");
        let parsed_reply = parse_ipv4_icmp_echo(&reply).expect("parse reply");
        assert!(parsed_reply.is_echo_reply());
        assert!(parsed_reply.checksums_valid());
        assert_eq!(parsed_reply.src_ip, Ipv4Addr::new(192, 168, 55, 10));
        assert_eq!(parsed_reply.dst_ip, Ipv4Addr::new(100, 64, 1, 1));
        assert_eq!(parsed_reply.identifier, 0x1234);
        assert_eq!(parsed_reply.sequence, 7);
        assert_eq!(parsed_reply.payload, b"flx-mesh-ping-payload");

        let snat = rewrite_ipv4_icmp_nat(
            &req,
            Some(Ipv4Addr::new(192, 168, 55, 1)),
            None,
            Some(0x9988),
            true,
        )
        .expect("snat");
        let parsed_snat = parse_ipv4_icmp_echo(&snat).expect("parse snat");
        assert!(parsed_snat.checksums_valid());
        assert_eq!(parsed_snat.src_ip, Ipv4Addr::new(192, 168, 55, 1));
        assert_eq!(parsed_snat.dst_ip, Ipv4Addr::new(192, 168, 55, 10));
        assert_eq!(parsed_snat.identifier, 0x9988);
        assert_eq!(parsed_snat.ttl, 63);

        // TTL <= 1 rejected on decrement to prevent forwarding loops
        let ttl1 = build_ipv4_icmp_echo_request(
            Ipv4Addr::new(100, 64, 1, 1),
            Ipv4Addr::new(100, 64, 1, 2),
            1,
            1,
            1,
            b"x",
        );
        assert!(rewrite_ipv4_icmp_nat(&ttl1, None, None, None, true).is_none());
    }
}
