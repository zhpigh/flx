//! Zero-VPS local interface discovery (physical non-TUN IPv4 bypassing Clash Fake-IP
//! `198.18.0.0/15` + global IPv6 `2000::/3`), parallel RFC 5389 public STUN probing,
//! and encrypted rendezvous announcement payloads (0 `unsafe`).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tokio::net::{UdpSocket, lookup_host};
use tokio::time::timeout;

use crate::nat::{STUN_BINDING_SUCCESS, StunPacket};
use crate::stun_client::{NatType, StunProbeReport, classify_nat_type};

/// Default Zero-VPS public STUN servers (China-fast + global anycast, zero user config).
pub const DEFAULT_ZERO_VPS_STUN_SERVERS: &[(&str, u16)] = &[
    ("stun.miwifi.com", 3478),
    ("stun.cloudflare.com", 3478),
    ("stun.l.google.com", 19302),
    ("stun.sipgate.net", 3478),
];

/// Encrypted peer endpoint announcement exchanged via `<circle_topic>/rv`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RendezvousAnnouncement {
    pub node_id: String,
    pub virtual_ip: Ipv4Addr,
    pub lan_v4: Option<SocketAddr>,
    pub srflx_v4: Option<SocketAddr>,
    pub global_v6: Option<SocketAddr>,
    pub nat_type: NatType,
    pub ts_ms: u64,
}

impl RendezvousAnnouncement {
    pub fn encode(&self) -> Vec<u8> {
        let id = self.node_id.as_bytes();
        let id_len = id.len().min(u16::MAX as usize) as u16;
        let mut out = Vec::with_capacity(48 + usize::from(id_len));
        out.extend_from_slice(&id_len.to_be_bytes());
        out.extend_from_slice(&id[..usize::from(id_len)]);
        out.extend_from_slice(&self.virtual_ip.octets());
        let nat = match self.nat_type {
            NatType::OpenInternet => 1u8,
            NatType::FullOrRestrictedCone => 2,
            NatType::Symmetric => 3,
            NatType::UdpBlocked => 4,
            NatType::Unknown => 0,
        };
        out.push(nat);
        out.extend_from_slice(&self.ts_ms.to_be_bytes());
        push_opt_v4(&mut out, self.lan_v4);
        push_opt_v4(&mut out, self.srflx_v4);
        match self.global_v6 {
            Some(SocketAddr::V6(v6)) => {
                out.push(1);
                out.extend_from_slice(&v6.ip().octets());
                out.extend_from_slice(&v6.port().to_be_bytes());
            }
            _ => out.push(0),
        }
        out
    }

    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < 15 {
            return None;
        }
        let id_len = usize::from(u16::from_be_bytes([raw[0], raw[1]]));
        let mut pos = 2 + id_len;
        if raw.len() < pos + 13 {
            return None;
        }
        let node_id = std::str::from_utf8(&raw[2..pos]).ok()?.to_string();
        let virtual_ip = Ipv4Addr::new(raw[pos], raw[pos + 1], raw[pos + 2], raw[pos + 3]);
        pos += 4;
        let nat_type = match raw[pos] {
            1 => NatType::OpenInternet,
            2 => NatType::FullOrRestrictedCone,
            3 => NatType::Symmetric,
            4 => NatType::UdpBlocked,
            _ => NatType::Unknown,
        };
        pos += 1;
        let ts_ms = u64::from_be_bytes(raw[pos..pos + 8].try_into().ok()?);
        pos += 8;
        let lan_v4 = read_opt_v4(raw, &mut pos)?;
        let srflx_v4 = read_opt_v4(raw, &mut pos)?;
        let has_v6 = *raw.get(pos)?;
        pos += 1;
        let global_v6 = if has_v6 != 0 {
            let ip_bytes: [u8; 16] = raw.get(pos..pos + 16)?.try_into().ok()?;
            let port = u16::from_be_bytes([*raw.get(pos + 16)?, *raw.get(pos + 17)?]);
            Some(SocketAddr::new(IpAddr::V6(Ipv6Addr::from(ip_bytes)), port))
        } else {
            None
        };
        Some(Self {
            node_id,
            virtual_ip,
            lan_v4,
            srflx_v4,
            global_v6,
            nat_type,
            ts_ms,
        })
    }
}

fn push_opt_v4(out: &mut Vec<u8>, addr: Option<SocketAddr>) {
    match addr {
        Some(SocketAddr::V4(v4)) => {
            out.push(1);
            out.extend_from_slice(&v4.ip().octets());
            out.extend_from_slice(&v4.port().to_be_bytes());
        }
        _ => out.push(0),
    }
}

fn read_opt_v4(raw: &[u8], pos: &mut usize) -> Option<Option<SocketAddr>> {
    let flag = *raw.get(*pos)?;
    *pos += 1;
    if flag == 0 {
        return Some(None);
    }
    let s = raw.get(*pos..*pos + 6)?;
    *pos += 6;
    let ip = Ipv4Addr::new(s[0], s[1], s[2], s[3]);
    let port = u16::from_be_bytes([s[4], s[5]]);
    Some(Some(SocketAddr::new(IpAddr::V4(ip), port)))
}

/// Authenticated direct UDP hole-punch frame (`FLX_PUNCH`) wrapped inside AEAD.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PunchProbePayload {
    pub sender_node_id: String,
    pub nonce: [u8; 8],
}

impl PunchProbePayload {
    pub fn encode(&self) -> Vec<u8> {
        let id = self.sender_node_id.as_bytes();
        let len = id.len().min(u16::MAX as usize) as u16;
        let mut out = Vec::with_capacity(2 + usize::from(len) + 8);
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(&id[..usize::from(len)]);
        out.extend_from_slice(&self.nonce);
        out
    }

    pub fn decode(raw: &[u8]) -> Option<Self> {
        if raw.len() < 10 {
            return None;
        }
        let len = usize::from(u16::from_be_bytes([raw[0], raw[1]]));
        if raw.len() < 2 + len + 8 {
            return None;
        }
        let sender_node_id = std::str::from_utf8(&raw[2..2 + len]).ok()?.to_string();
        let mut nonce = [0u8; 8];
        nonce.copy_from_slice(&raw[2 + len..2 + len + 8]);
        Some(Self {
            sender_node_id,
            nonce,
        })
    }
}

/// Returns true if `ip` is a Clash/proxy Fake-IP (`198.18.0.0/15`) or CGNAT mesh VIP (`100.64.0.0/10`).
pub const fn is_virtual_tun_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    let fake_ip = o[0] == 198 && (o[1] == 18 || o[1] == 19);
    let cgnat = o[0] == 100 && (o[1] & 0xc0) == 64;
    fake_ip || cgnat
}

/// Returns true if `ip` is a global unicast IPv6 address (`2000::/3`).
pub const fn is_global_unicast_ipv6(ip: Ipv6Addr) -> bool {
    (ip.segments()[0] & 0xe000) == 0x2000
}

/// Discover the host's physical non-TUN egress IPv4 address (e.g. `192.168.31.3` on macOS `en0`),
/// strictly skipping Clash Fake-IP `198.18.0.0/15`, CGNAT `100.64.0.0/10`, loopback, and link-local
/// so STUN sees the real WAN NAT mapping instead of a local proxy TUN.
pub fn discover_physical_ipv4() -> Option<Ipv4Addr> {
    const PROBE_DESTS: &[&str] = &[
        "223.5.5.5:53",
        "119.29.29.29:53",
        "1.1.1.1:53",
        "192.168.31.1:53",
        "192.168.1.1:53",
        "10.0.0.1:53",
    ];
    for dest in PROBE_DESTS {
        let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") else {
            continue;
        };
        if sock.connect(dest).is_ok()
            && let Ok(SocketAddr::V4(local)) = sock.local_addr()
        {
            let ip = *local.ip();
            if !ip.is_unspecified()
                && !ip.is_loopback()
                && !ip.is_link_local()
                && !is_virtual_tun_ipv4(ip)
            {
                return Some(ip);
            }
        }
    }
    None
}

/// Discover a global non-link-local IPv6 address (`2000::/3`) if the host has public IPv6 connectivity.
pub fn discover_global_ipv6() -> Option<Ipv6Addr> {
    const PROBE_DESTS: &[&str] = &["[2400:3200::1]:53", "[2606:4700:4700::1111]:53"];
    for dest in PROBE_DESTS {
        let Ok(sock) = std::net::UdpSocket::bind("[::]:0") else {
            continue;
        };
        if sock.connect(dest).is_ok()
            && let Ok(SocketAddr::V6(local)) = sock.local_addr()
            && is_global_unicast_ipv6(*local.ip())
        {
            return Some(*local.ip());
        }
    }
    None
}

/// Probe public RFC 5389 STUN servers in parallel from the SAME `UdpSocket`, skipping any DNS
/// results in Clash Fake-IP (`198.18.0.0/15`), and return observed reflexive WAN endpoints + NAT type.
pub async fn probe_public_stun_parallel(
    sock: &UdpSocket,
    servers: &[(String, u16)],
    wait: Duration,
) -> StunProbeReport {
    let local_addr = sock
        .local_addr()
        .unwrap_or_else(|_| SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0));
    if servers.is_empty() {
        return StunProbeReport {
            local_addr,
            reflexive_addrs: Vec::new(),
            nat_type: NatType::Unknown,
            probes_attempted: 0,
            probes_succeeded: 0,
            best_rtt_ms: None,
        };
    }

    let resolve_budget = (wait / 2).max(Duration::from_millis(250));
    let mut resolved = Vec::new();
    for (host, port) in servers {
        if let Ok(Ok(iter)) = timeout(resolve_budget, lookup_host((host.as_str(), *port))).await {
            for addr in iter {
                if let SocketAddr::V4(v4) = addr
                    && !is_virtual_tun_ipv4(*v4.ip())
                {
                    resolved.push(SocketAddr::V4(v4));
                    break;
                }
            }
        }
    }

    let mut tx_ids: Vec<([u8; 12], Instant)> = Vec::with_capacity(resolved.len());
    for &srv in &resolved {
        let mut tx_id = [0u8; 12];
        if getrandom::fill(&mut tx_id).is_err() {
            continue;
        }
        let req = StunPacket::binding_request(tx_id).encode();
        if sock.send_to(&req, srv).await.is_ok() {
            tx_ids.push((tx_id, Instant::now()));
        }
    }

    let attempted = tx_ids.len();
    let mut reflexive_addrs = Vec::new();
    let mut best_rtt: Option<u32> = None;
    let mut succeeded = 0usize;
    let deadline = Instant::now() + wait;
    let mut buf = [0u8; 1500];

    while !tx_ids.is_empty() {
        let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
            break;
        };
        match timeout(rem, sock.recv_from(&mut buf)).await {
            Ok(Ok((n, _))) => {
                if let Ok(resp) = StunPacket::decode(&buf[..n])
                    && resp.msg_type == STUN_BINDING_SUCCESS
                    && let Some(pos) = tx_ids.iter().position(|(id, _)| id == &resp.transaction_id)
                {
                    let (_, sent_at) = tx_ids.remove(pos);
                    if let Some(mapped) = resp.xor_mapped_addr {
                        let rtt = sent_at.elapsed().as_millis().min(u32::MAX as u128) as u32;
                        best_rtt = Some(best_rtt.map_or(rtt, |prev| prev.min(rtt)));
                        succeeded += 1;
                        if !reflexive_addrs.contains(&mapped) {
                            reflexive_addrs.push(mapped);
                        }
                    }
                }
            }
            _ => break,
        }
    }

    let nat_type = classify_nat_type(local_addr, &reflexive_addrs, succeeded, attempted);
    StunProbeReport {
        local_addr,
        reflexive_addrs,
        nat_type,
        probes_attempted: attempted,
        probes_succeeded: succeeded,
        best_rtt_ms: best_rtt,
    }
}

pub fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
