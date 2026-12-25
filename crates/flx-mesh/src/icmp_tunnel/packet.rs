//! Pure-safe IPv4 ICMP Echo codec, checksum verifier, NAT rewriter, and E2EE Mesh L3/UDP
//! probe wire framing for cross-subnet ICMP reachability (0 `unsafe`).

use std::io::{Error, ErrorKind};
use std::net::Ipv4Addr;

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};

/// ICMPv4 Echo Reply type (RFC 792).
pub const ICMP_ECHO_REPLY: u8 = 0;
/// ICMPv4 Echo Request type (RFC 792).
pub const ICMP_ECHO_REQUEST: u8 = 8;
/// Magic header for ChaCha20-Poly1305 encrypted Mesh L3 IP packet datagrams.
pub const MESH_L3_MAGIC: [u8; 5] = *b"FLXL3";
/// Magic header for direct UDP hole-punch ping frames multiplexed on the Mesh UDP socket.
pub const MESH_UDP_PING_MAGIC: [u8; 5] = *b"FLXDP";
/// Magic header for direct UDP hole-punch pong frames multiplexed on the Mesh UDP socket.
pub const MESH_UDP_PONG_MAGIC: [u8; 5] = *b"FLXDQ";

/// Parsed IPv4 ICMP Echo Request or Echo Reply packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ipv4IcmpEcho {
    pub src_ip: Ipv4Addr,
    pub dst_ip: Ipv4Addr,
    pub ttl: u8,
    pub icmp_type: u8,
    pub icmp_code: u8,
    pub identifier: u16,
    pub sequence: u16,
    pub payload: Vec<u8>,
    pub ip_checksum_valid: bool,
    pub icmp_checksum_valid: bool,
}

impl Ipv4IcmpEcho {
    pub const fn is_request(&self) -> bool {
        self.icmp_type == ICMP_ECHO_REQUEST && self.icmp_code == 0
    }

    pub const fn is_reply(&self) -> bool {
        self.icmp_type == ICMP_ECHO_REPLY && self.icmp_code == 0
    }

    pub const fn checksums_valid(&self) -> bool {
        self.ip_checksum_valid && self.icmp_checksum_valid
    }
}

/// Compute RFC 1071 16-bit one's-complement Internet checksum.
pub fn rfc1071_checksum(data: &[u8]) -> u16 {
    let mut sum = 0u32;
    let mut chunks = data.chunks_exact(2);
    for c in &mut chunks {
        sum += u32::from(u16::from_be_bytes([c[0], c[1]]));
    }
    if let Some(&last) = chunks.remainder().first() {
        sum += u32::from(u16::from_be_bytes([last, 0]));
    }
    while (sum >> 16) != 0 {
        sum = (sum & 0xFFFF) + (sum >> 16);
    }
    !(sum as u16)
}

/// Strictly parse an IPv4 ICMP Echo Request/Reply packet with full bounds & checksum checks.
pub fn parse_ipv4_icmp_echo(raw: &[u8]) -> Result<Ipv4IcmpEcho, String> {
    if raw.len() < 28 {
        return Err("truncated IPv4 ICMP packet".to_string());
    }
    if (raw[0] >> 4) != 4 {
        return Err("not an IPv4 packet".to_string());
    }
    let ihl = ((raw[0] & 0x0f) as usize) * 4;
    if ihl < 20 || ihl > raw.len() {
        return Err("invalid IPv4 IHL".to_string());
    }
    let total_len = u16::from_be_bytes([raw[2], raw[3]]) as usize;
    if total_len < ihl + 8 || total_len > raw.len() {
        return Err("invalid IPv4 total_len".to_string());
    }
    let pkt = &raw[..total_len];
    if pkt[9] != 1 {
        return Err("not ICMP protocol 1".to_string());
    }
    let icmp = &pkt[ihl..];
    let icmp_type = icmp[0];
    let icmp_code = icmp[1];
    if !matches!(icmp_type, ICMP_ECHO_REPLY | ICMP_ECHO_REQUEST) || icmp_code != 0 {
        return Err("not ICMP Echo Request/Reply".to_string());
    }
    Ok(Ipv4IcmpEcho {
        src_ip: Ipv4Addr::new(pkt[12], pkt[13], pkt[14], pkt[15]),
        dst_ip: Ipv4Addr::new(pkt[16], pkt[17], pkt[18], pkt[19]),
        ttl: pkt[8],
        icmp_type,
        icmp_code,
        identifier: u16::from_be_bytes([icmp[4], icmp[5]]),
        sequence: u16::from_be_bytes([icmp[6], icmp[7]]),
        payload: icmp[8..].to_vec(),
        ip_checksum_valid: rfc1071_checksum(&pkt[..ihl]) == 0,
        icmp_checksum_valid: rfc1071_checksum(icmp) == 0,
    })
}

/// Verify both IPv4 header checksum and ICMP RFC 1071 checksum.
pub fn verify_ipv4_icmp_checksums(raw: &[u8]) -> bool {
    parse_ipv4_icmp_echo(raw).is_ok_and(|p| p.checksums_valid())
}

/// Build a checksum-valid IPv4 ICMP Echo packet (`type = 8` request or `type = 0` reply).
pub fn build_ipv4_icmp_echo(
    src: Ipv4Addr,
    dst: Ipv4Addr,
    icmp_type: u8,
    identifier: u16,
    sequence: u16,
    ttl: u8,
    payload: &[u8],
) -> Vec<u8> {
    let max_payload = (u16::MAX as usize) - 28;
    let body = &payload[..payload.len().min(max_payload)];
    let mut icmp = Vec::with_capacity(8 + body.len());
    icmp.push(icmp_type);
    icmp.push(0);
    icmp.extend_from_slice(&[0, 0]);
    icmp.extend_from_slice(&identifier.to_be_bytes());
    icmp.extend_from_slice(&sequence.to_be_bytes());
    icmp.extend_from_slice(body);
    let icmp_ck = rfc1071_checksum(&icmp);
    icmp[2..4].copy_from_slice(&icmp_ck.to_be_bytes());

    let total_len = (20 + icmp.len()) as u16;
    let mut pkt = Vec::with_capacity(total_len as usize);
    pkt.push(0x45);
    pkt.push(0x00);
    pkt.extend_from_slice(&total_len.to_be_bytes());
    pkt.extend_from_slice(&[0x00, 0x00, 0x40, 0x00]);
    pkt.push(ttl);
    pkt.push(1);
    pkt.extend_from_slice(&[0x00, 0x00]);
    pkt.extend_from_slice(&src.octets());
    pkt.extend_from_slice(&dst.octets());
    let ip_ck = rfc1071_checksum(&pkt[..20]);
    pkt[10..12].copy_from_slice(&ip_ck.to_be_bytes());
    pkt.extend_from_slice(&icmp);
    pkt
}

/// Synthesize a checksum-valid ICMP Echo Reply swapping `src`/`dst` of an Echo Request.
pub fn build_echo_reply_for_request(req_raw: &[u8], reply_ttl: u8) -> Option<Vec<u8>> {
    let parsed = parse_ipv4_icmp_echo(req_raw).ok()?;
    if !parsed.is_request() {
        return None;
    }
    Some(build_ipv4_icmp_echo(
        parsed.dst_ip,
        parsed.src_ip,
        ICMP_ECHO_REPLY,
        parsed.identifier,
        parsed.sequence,
        reply_ttl.max(1),
        &parsed.payload,
    ))
}

/// Rewrite IPv4 src/dst, optional ICMP identifier, and optional TTL decrement, recomputing
/// both IPv4 header and ICMP checksums. Returns `None` if `decrement_ttl && ttl <= 1`.
pub fn rewrite_ipv4_icmp_nat(
    raw: &[u8],
    new_src: Option<Ipv4Addr>,
    new_dst: Option<Ipv4Addr>,
    new_id: Option<u16>,
    decrement_ttl: bool,
) -> Option<Vec<u8>> {
    let parsed = parse_ipv4_icmp_echo(raw).ok()?;
    let next_ttl = if decrement_ttl {
        if parsed.ttl <= 1 {
            return None;
        }
        parsed.ttl - 1
    } else {
        parsed.ttl
    };
    Some(build_ipv4_icmp_echo(
        new_src.unwrap_or(parsed.src_ip),
        new_dst.unwrap_or(parsed.dst_ip),
        parsed.icmp_type,
        new_id.unwrap_or(parsed.identifier),
        parsed.sequence,
        next_ttl,
        &parsed.payload,
    ))
}

/// Seal a raw IPv4/ICMP L3 packet for encrypted Mesh transport (direct UDP or TLS relay):
/// `[5B FLXL3][32B src_peer][32B dst_peer][12B nonce][ciphertext + 16B Poly1305 tag]`.
pub fn seal_mesh_l3_packet(
    src_peer: &[u8; 32],
    dst_peer: &[u8; 32],
    e2ee_key: &[u8; 32],
    ip_packet: &[u8],
) -> Result<Vec<u8>, Error> {
    let mut nonce = [0u8; 12];
    getrandom::fill(&mut nonce).map_err(|_| Error::other("csprng failure"))?;
    let mut aad = [0u8; 69];
    aad[0..5].copy_from_slice(&MESH_L3_MAGIC);
    aad[5..37].copy_from_slice(src_peer);
    aad[37..69].copy_from_slice(dst_peer);

    let ub = UnboundKey::new(&CHACHA20_POLY1305, e2ee_key)
        .map_err(|_| Error::other("invalid mesh L3 key"))?;
    let key = LessSafeKey::new(ub);
    let mut ct = ip_packet.to_vec();
    key.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce),
        Aad::from(&aad),
        &mut ct,
    )
    .map_err(|_| Error::other("mesh L3 seal failed"))?;

    let mut wire = Vec::with_capacity(69 + 12 + ct.len());
    wire.extend_from_slice(&aad);
    wire.extend_from_slice(&nonce);
    wire.extend_from_slice(&ct);
    Ok(wire)
}

/// Open and authenticate an encrypted Mesh L3 packet frame.
pub fn open_mesh_l3_packet(
    expected_dst_peer: &[u8; 32],
    e2ee_key: &[u8; 32],
    wire: &[u8],
) -> Result<([u8; 32], Vec<u8>), Error> {
    if wire.len() < 69 + 12 + 16 || wire[0..5] != MESH_L3_MAGIC {
        return Err(Error::new(ErrorKind::InvalidData, "invalid mesh L3 frame"));
    }
    let mut src_peer = [0u8; 32];
    let mut dst_peer = [0u8; 32];
    src_peer.copy_from_slice(&wire[5..37]);
    dst_peer.copy_from_slice(&wire[37..69]);
    if &dst_peer != expected_dst_peer {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "mesh L3 recipient mismatch",
        ));
    }
    let mut nonce = [0u8; 12];
    nonce.copy_from_slice(&wire[69..81]);
    let ub = UnboundKey::new(&CHACHA20_POLY1305, e2ee_key)
        .map_err(|_| Error::other("invalid mesh L3 key"))?;
    let key = LessSafeKey::new(ub);
    let mut ct = wire[81..].to_vec();
    let plain = key
        .open_in_place(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(&wire[0..69]),
            &mut ct,
        )
        .map_err(|_| Error::new(ErrorKind::PermissionDenied, "mesh L3 AEAD auth failed"))?;
    Ok((src_peer, plain.to_vec()))
}

/// Encode a direct UDP hole-punch ping or pong frame (`45` bytes).
pub fn encode_udp_probe(is_pong: bool, sender_peer: &[u8; 32], nonce: [u8; 8]) -> [u8; 45] {
    let mut out = [0u8; 45];
    out[0..5].copy_from_slice(if is_pong {
        &MESH_UDP_PONG_MAGIC
    } else {
        &MESH_UDP_PING_MAGIC
    });
    out[5..37].copy_from_slice(sender_peer);
    out[37..45].copy_from_slice(&nonce);
    out
}

/// Decode a direct UDP hole-punch ping or pong frame: returns `(is_pong, sender_peer, nonce)`.
pub fn decode_udp_probe(buf: &[u8]) -> Option<(bool, [u8; 32], [u8; 8])> {
    if buf.len() != 45 {
        return None;
    }
    let is_pong = if buf[0..5] == MESH_UDP_PING_MAGIC {
        false
    } else if buf[0..5] == MESH_UDP_PONG_MAGIC {
        true
    } else {
        return None;
    };
    let mut peer = [0u8; 32];
    let mut nonce = [0u8; 8];
    peer.copy_from_slice(&buf[5..37]);
    nonce.copy_from_slice(&buf[37..45]);
    Some((is_pong, peer, nonce))
}
