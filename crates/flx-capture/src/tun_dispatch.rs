use std::net::{IpAddr, SocketAddr};

use flx_core::{FakeIpPool, RouteQuery, RoutingEngine, RoutingMode};

use crate::killswitch::{KillSwitch, KillSwitchDecision};
use crate::tun::{L3FastPathRouter, L3RouteDecision, L3TunnelKind};
use crate::tun_packet::{
    IpProtocol, ParsedIpPacket, TunPacketError, parse_l3_packet, rfc1071_checksum,
    transport_checksum,
};
use crate::tun_udp::{UdpTransportKind, classify_udp_payload};

/// Synthesize a checksum-valid IPv4/IPv6 TCP RST+ACK packet for `Reject` or `KillSwitch` blocking.
pub fn build_tcp_rst_response(req: &ParsedIpPacket<'_>) -> Option<Vec<u8>> {
    if req.proto != IpProtocol::Tcp {
        return None;
    }
    let src_port = req.dst_port?;
    let dst_port = req.src_port?;
    let seq = req.tcp_ack.unwrap_or(0);
    let advance = u32::try_from(req.payload.len().max(1)).unwrap_or(1);
    let ack = req.tcp_seq.unwrap_or(0).wrapping_add(advance);

    let mut tcp = [0u8; 20];
    tcp[0..2].copy_from_slice(&src_port.to_be_bytes());
    tcp[2..4].copy_from_slice(&dst_port.to_be_bytes());
    tcp[4..8].copy_from_slice(&seq.to_be_bytes());
    tcp[8..12].copy_from_slice(&ack.to_be_bytes());
    tcp[12] = 0x50; // Data offset = 5 (20 bytes)
    tcp[13] = 0x14; // RST | ACK
    let cksum = transport_checksum(req.dst_ip, req.src_ip, 6, &tcp);
    tcp[16..18].copy_from_slice(&cksum.to_be_bytes());

    Some(wrap_ip_packet(req.dst_ip, req.src_ip, 6, &tcp))
}

/// Synthesize a checksum-valid ICMP (v4 Type 3 Code 13) or ICMPv6 (Type 1 Code 1) unreachable packet.
pub fn build_icmp_unreachable_response(req: &ParsedIpPacket<'_>) -> Option<Vec<u8>> {
    let quote_len = req.raw_ip.len().min(req.header_len + 8);
    let quoted = &req.raw_ip[..quote_len];
    match (req.dst_ip, req.src_ip) {
        (IpAddr::V4(_), IpAddr::V4(_)) => {
            let mut icmp = Vec::with_capacity(8 + quoted.len());
            icmp.extend_from_slice(&[3, 13, 0, 0, 0, 0, 0, 0]);
            icmp.extend_from_slice(quoted);
            let cksum = rfc1071_checksum(&icmp);
            icmp[2..4].copy_from_slice(&cksum.to_be_bytes());
            Some(wrap_ip_packet(req.dst_ip, req.src_ip, 1, &icmp))
        }
        (IpAddr::V6(_), IpAddr::V6(_)) => {
            let mut icmp6 = Vec::with_capacity(8 + quoted.len());
            icmp6.extend_from_slice(&[1, 1, 0, 0, 0, 0, 0, 0]);
            icmp6.extend_from_slice(quoted);
            let cksum = transport_checksum(req.dst_ip, req.src_ip, 58, &icmp6);
            icmp6[2..4].copy_from_slice(&cksum.to_be_bytes());
            Some(wrap_ip_packet(req.dst_ip, req.src_ip, 58, &icmp6))
        }
        _ => None,
    }
}

fn wrap_ip_packet(src: IpAddr, dst: IpAddr, proto: u8, payload: &[u8]) -> Vec<u8> {
    match (src, dst) {
        (IpAddr::V4(s), IpAddr::V4(d)) => {
            let total_len = (20 + payload.len()) as u16;
            let mut pkt = Vec::with_capacity(total_len as usize);
            pkt.push(0x45);
            pkt.push(0x00);
            pkt.extend_from_slice(&total_len.to_be_bytes());
            pkt.extend_from_slice(&[0x00, 0x00, 0x40, 0x00]); // DF
            pkt.push(64);
            pkt.push(proto);
            pkt.extend_from_slice(&[0x00, 0x00]);
            pkt.extend_from_slice(&s.octets());
            pkt.extend_from_slice(&d.octets());
            let cksum = rfc1071_checksum(&pkt[..20]);
            pkt[10..12].copy_from_slice(&cksum.to_be_bytes());
            pkt.extend_from_slice(payload);
            pkt
        }
        (IpAddr::V6(s), IpAddr::V6(d)) => {
            let plen = payload.len() as u16;
            let mut pkt = Vec::with_capacity(40 + payload.len());
            pkt.extend_from_slice(&[0x60, 0x00, 0x00, 0x00]);
            pkt.extend_from_slice(&plen.to_be_bytes());
            pkt.push(proto);
            pkt.push(64);
            pkt.extend_from_slice(&s.octets());
            pkt.extend_from_slice(&d.octets());
            pkt.extend_from_slice(payload);
            pkt
        }
        _ => Vec::new(),
    }
}

/// Outcome of routing an unpacked raw L3 TUN packet through Fake-IP + KillSwitch + L3 FastPath + Rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TunProcessAction {
    /// Zero-unpack L3 passthrough (WireGuard / MASQUE / Mesh CGNAT `100.64.0.0/10`).
    L3FastPath {
        outbound: String,
        tunnel_kind: L3TunnelKind,
        dst_ip: IpAddr,
        raw_packet: Vec<u8>,
    },
    /// Routed to L4 userspace proxy stack with optional Fake-IP reverse-resolved domain.
    L4UserspaceProxy {
        outbound: String,
        matched_rule: String,
        resolved_domain: Option<String>,
        src: SocketAddr,
        dst_ip: IpAddr,
        dst_port: u16,
        proto: IpProtocol,
        udp_kind: Option<UdpTransportKind>,
        payload_len: usize,
    },
    /// Bypassed by TUN anti-loop guard (protected outbound/loopback/fwmark/low-TTL).
    LoopBypass {
        reason: String,
        dst_ip: IpAddr,
        dst_port: u16,
    },
    /// Blocked by `reject` rule or armed unhealthy `KillSwitch`, with synthesized RST/ICMP packet.
    RejectWithPacket {
        reason: String,
        outbound: String,
        response_packet: Option<Vec<u8>>,
    },
    /// Dropped due to malformed/truncated L3/L4 header.
    DropInvalid { error: TunPacketError },
}

/// Full TUN L3 packet dispatcher integrating Fake-IP reverse lookup, Kill Switch, L3 fast-path,
/// `RoutingEngine`, and synthetic TCP RST / ICMP Unreachable generation.
#[derive(Debug, Clone)]
pub struct TunPacketProcessor {
    pub l3_router: L3FastPathRouter,
    pub kill_switch: KillSwitch,
}

impl TunPacketProcessor {
    pub fn new(l3_router: L3FastPathRouter, kill_switch: KillSwitch) -> Self {
        Self {
            l3_router,
            kill_switch,
        }
    }

    pub fn process_packet(
        &self,
        raw: &[u8],
        fake_ip_pool: &FakeIpPool,
        routing: &RoutingEngine,
        mode: RoutingMode,
        primary_outbound: &str,
    ) -> TunProcessAction {
        let parsed = match parse_l3_packet(raw) {
            Ok(p) => p,
            Err(error) => return TunProcessAction::DropInvalid { error },
        };

        let resolved_domain = match parsed.dst_ip {
            IpAddr::V4(v4) => fake_ip_pool.lookup_domain(v4).map(String::from),
            IpAddr::V6(_) => None,
        };
        let query = RouteQuery::new(resolved_domain.clone(), Some(parsed.dst_ip))
            .with_endpoint(parsed.dst_port, None);

        if let KillSwitchDecision::Block { reason } = self.kill_switch.check_query(&query) {
            return TunProcessAction::RejectWithPacket {
                reason,
                outbound: "kill_switch".to_string(),
                response_packet: synthesize_reject_packet(&parsed),
            };
        }

        // Mesh CGNAT 100.64.0.0/10 zero-unpack L3 passthrough
        if let IpAddr::V4(v4) = parsed.dst_ip {
            let oct = v4.octets();
            if oct[0] == 100 && (oct[1] & 0xC0) == 64 {
                return TunProcessAction::L3FastPath {
                    outbound: "mesh".to_string(),
                    tunnel_kind: L3TunnelKind::Mesh,
                    dst_ip: parsed.dst_ip,
                    raw_packet: parsed.raw_ip.to_vec(),
                };
            }
        }

        // WireGuard / MASQUE L3 fast-path bypass
        if let L3RouteDecision::DirectBypassL3 {
            outbound,
            tunnel_kind,
            dst_ip,
        } = self.l3_router.classify_packet(parsed.raw_ip)
        {
            return TunProcessAction::L3FastPath {
                outbound,
                tunnel_kind,
                dst_ip,
                raw_packet: parsed.raw_ip.to_vec(),
            };
        }

        let decision = routing.resolve(mode, primary_outbound, &query);
        if decision.outbound.eq_ignore_ascii_case("reject") {
            return TunProcessAction::RejectWithPacket {
                reason: format!("matched reject rule '{}'", decision.matched_rule),
                outbound: decision.outbound,
                response_packet: synthesize_reject_packet(&parsed),
            };
        }

        let dst_port = parsed.dst_port.unwrap_or(0);
        let udp_kind = if parsed.proto == IpProtocol::Udp {
            Some(classify_udp_payload(dst_port, parsed.payload).0)
        } else {
            None
        };

        TunProcessAction::L4UserspaceProxy {
            outbound: decision.outbound,
            matched_rule: decision.matched_rule,
            resolved_domain,
            src: SocketAddr::new(parsed.src_ip, parsed.src_port.unwrap_or(0)),
            dst_ip: parsed.dst_ip,
            dst_port,
            proto: parsed.proto,
            udp_kind,
            payload_len: parsed.payload.len(),
        }
    }
}

fn synthesize_reject_packet(parsed: &ParsedIpPacket<'_>) -> Option<Vec<u8>> {
    if parsed.proto == IpProtocol::Tcp {
        build_tcp_rst_response(parsed)
    } else {
        build_icmp_unreachable_response(parsed)
    }
}
