//! Bounded IPv4/IPv6 TCP session tracking & checksum-valid TCP packet builders for TUN (0 `unsafe`).

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use serde::Serialize;

use crate::tun_packet::{rfc1071_checksum, transport_checksum};

pub const MAX_TUN_TCP_SESSIONS: usize = 4_096;

/// Lifecycle state of a transparent TUN TCP session (RSI #06 Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TunTcpState {
    SynReceived,
    Established,
    FinWait,
    Closed,
}

/// Active transparent IPv4/IPv6 TCP flow tracked inside `TunTcpSessionTable` (RSI #06).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TunTcpSession {
    pub src: SocketAddr,
    pub dst: SocketAddr,
    pub outbound: String,
    pub matched_rule: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_domain: Option<String>,
    pub state: TunTcpState,
    pub is_ipv6: bool,
    pub packets: u64,
    pub bytes: u64,
    pub last_active_ms: u64,
}

/// Bounded TCP connection table with FIN/RST teardown, half-open pruning, and oldest eviction.
#[derive(Debug, Clone, Default)]
pub struct TunTcpSessionTable {
    sessions: HashMap<(SocketAddr, SocketAddr), TunTcpSession>,
    max_sessions: usize,
}

impl TunTcpSessionTable {
    pub fn with_capacity(max_sessions: usize) -> Self {
        Self {
            sessions: HashMap::new(),
            max_sessions: max_sessions.clamp(16, MAX_TUN_TCP_SESSIONS),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn record_packet(
        &mut self,
        src: SocketAddr,
        dst: SocketAddr,
        outbound: &str,
        matched_rule: &str,
        resolved_domain: Option<String>,
        tcp_flags: u8,
        payload_len: usize,
        now_ms: u64,
    ) {
        let cap = if self.max_sessions == 0 {
            MAX_TUN_TCP_SESSIONS
        } else {
            self.max_sessions
        };
        let is_rst = (tcp_flags & 0x04) != 0;
        let is_fin = (tcp_flags & 0x01) != 0;
        let is_syn_only = (tcp_flags & 0x02) != 0 && (tcp_flags & 0x10) == 0;
        let next_state = if is_rst {
            TunTcpState::Closed
        } else if is_fin {
            TunTcpState::FinWait
        } else if is_syn_only {
            TunTcpState::SynReceived
        } else {
            TunTcpState::Established
        };

        let key = (src, dst);
        if is_rst {
            self.sessions.remove(&key);
            return;
        }
        if let Some(existing) = self.sessions.get_mut(&key) {
            existing.packets = existing.packets.saturating_add(1);
            existing.bytes = existing.bytes.saturating_add(payload_len as u64);
            existing.last_active_ms = now_ms;
            existing.state = next_state;
            return;
        }
        if self.sessions.len() >= cap
            && let Some(oldest) = self
                .sessions
                .iter()
                .min_by_key(|(_, v)| v.last_active_ms)
                .map(|(k, _)| *k)
        {
            self.sessions.remove(&oldest);
        }
        self.sessions.insert(
            key,
            TunTcpSession {
                src,
                dst,
                outbound: outbound.to_string(),
                matched_rule: matched_rule.to_string(),
                resolved_domain,
                state: next_state,
                is_ipv6: dst.is_ipv6(),
                packets: 1,
                bytes: payload_len as u64,
                last_active_ms: now_ms,
            },
        );
    }

    /// Reclaim closed, half-open, FIN-wait, and idle TCP sessions to prevent FD/memory leaks.
    pub fn prune_idle(
        &mut self,
        now_ms: u64,
        established_ttl_ms: u64,
        half_open_ttl_ms: u64,
    ) -> usize {
        let before = self.sessions.len();
        self.sessions.retain(|_, s| {
            let idle = now_ms.saturating_sub(s.last_active_ms);
            match s.state {
                TunTcpState::Closed => false,
                TunTcpState::SynReceived | TunTcpState::FinWait => idle <= half_open_ttl_ms,
                TunTcpState::Established => idle <= established_ttl_ms,
            }
        });
        before - self.sessions.len()
    }

    pub fn len(&self) -> usize {
        self.sessions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    pub fn get(&self, src: SocketAddr, dst: SocketAddr) -> Option<&TunTcpSession> {
        self.sessions.get(&(src, dst))
    }
}

/// Construct a checksum-valid IPv4 TCP packet (RFC 791 + RFC 793).
#[allow(clippy::too_many_arguments)]
pub fn build_ipv4_tcp_packet(
    src: Ipv4Addr,
    dst: Ipv4Addr,
    src_port: u16,
    dst_port: u16,
    seq: u32,
    ack: u32,
    flags: u8,
    payload: &[u8],
) -> Vec<u8> {
    let tcp = build_tcp_segment(
        IpAddr::V4(src),
        IpAddr::V4(dst),
        src_port,
        dst_port,
        seq,
        ack,
        flags,
        payload,
    );
    let total_len = (20 + tcp.len()) as u16;
    let mut pkt = Vec::with_capacity(total_len as usize);
    pkt.extend_from_slice(&[0x45, 0x00]);
    pkt.extend_from_slice(&total_len.to_be_bytes());
    pkt.extend_from_slice(&[0x00, 0x00, 0x40, 0x00, 64, 6, 0x00, 0x00]);
    pkt.extend_from_slice(&src.octets());
    pkt.extend_from_slice(&dst.octets());
    let ck = rfc1071_checksum(&pkt[..20]);
    pkt[10..12].copy_from_slice(&ck.to_be_bytes());
    pkt.extend_from_slice(&tcp);
    pkt
}

/// Construct a checksum-valid IPv6 TCP packet (RFC 8200 + RFC 793).
#[allow(clippy::too_many_arguments)]
pub fn build_ipv6_tcp_packet(
    src: Ipv6Addr,
    dst: Ipv6Addr,
    src_port: u16,
    dst_port: u16,
    seq: u32,
    ack: u32,
    flags: u8,
    payload: &[u8],
) -> Vec<u8> {
    let tcp = build_tcp_segment(
        IpAddr::V6(src),
        IpAddr::V6(dst),
        src_port,
        dst_port,
        seq,
        ack,
        flags,
        payload,
    );
    let mut pkt = Vec::with_capacity(40 + tcp.len());
    pkt.extend_from_slice(&[0x60, 0x00, 0x00, 0x00]);
    pkt.extend_from_slice(&(tcp.len() as u16).to_be_bytes());
    pkt.extend_from_slice(&[6, 64]);
    pkt.extend_from_slice(&src.octets());
    pkt.extend_from_slice(&dst.octets());
    pkt.extend_from_slice(&tcp);
    pkt
}

#[allow(clippy::too_many_arguments)]
fn build_tcp_segment(
    src: IpAddr,
    dst: IpAddr,
    src_port: u16,
    dst_port: u16,
    seq: u32,
    ack: u32,
    flags: u8,
    payload: &[u8],
) -> Vec<u8> {
    let mut tcp = Vec::with_capacity(20 + payload.len());
    tcp.extend_from_slice(&src_port.to_be_bytes());
    tcp.extend_from_slice(&dst_port.to_be_bytes());
    tcp.extend_from_slice(&seq.to_be_bytes());
    tcp.extend_from_slice(&ack.to_be_bytes());
    tcp.extend_from_slice(&[0x50, flags, 0xFF, 0xFF, 0x00, 0x00, 0x00, 0x00]);
    tcp.extend_from_slice(payload);
    let ck = transport_checksum(src, dst, 6, &tcp);
    tcp[16..18].copy_from_slice(&ck.to_be_bytes());
    tcp
}

pub(crate) fn build_tcp_reply_packet(
    req_src: SocketAddr,
    req_dst: SocketAddr,
    seq: u32,
    ack: u32,
    payload: &[u8],
) -> Option<Vec<u8>> {
    match (req_dst.ip(), req_src.ip()) {
        (IpAddr::V4(s), IpAddr::V4(d)) => Some(build_ipv4_tcp_packet(
            s,
            d,
            req_dst.port(),
            req_src.port(),
            seq,
            ack,
            0x18,
            payload,
        )),
        (IpAddr::V6(s), IpAddr::V6(d)) => Some(build_ipv6_tcp_packet(
            s,
            d,
            req_dst.port(),
            req_src.port(),
            seq,
            ack,
            0x18,
            payload,
        )),
        _ => None,
    }
}
