//! Zero-dependency pure-Rust RFC 5389 STUN cluster client, NAT type classifier,
//! RFC 6886 NAT-PMP / UPnP SSDP port-mapping probe, and bidirectional UDP hole puncher.

use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::net::UdpSocket;
use tokio::time::timeout;

use crate::nat::{
    DiscoFrame, NatPortMapping, NatPortMappingProto, STUN_BINDING_SUCCESS, StunPacket,
};

/// Public STUN endpoint descriptor inside the built-in multi-region global cluster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StunServerSpec {
    pub host: &'static str,
    pub port: u16,
    pub region: &'static str,
}

/// Built-in multi-region free public STUN clusters (zero user configuration required).
pub const DEFAULT_PUBLIC_STUN_SERVERS: &[StunServerSpec] = &[
    StunServerSpec {
        host: "stun.cloudflare.com",
        port: 3478,
        region: "global-anycast",
    },
    StunServerSpec {
        host: "stun.l.google.com",
        port: 19302,
        region: "global-us",
    },
    StunServerSpec {
        host: "stun1.l.google.com",
        port: 19302,
        region: "global-eu",
    },
    StunServerSpec {
        host: "global.stun.twilio.com",
        port: 3478,
        region: "global-multi",
    },
    StunServerSpec {
        host: "stun.nextcloud.com",
        port: 443,
        region: "eu-443",
    },
    StunServerSpec {
        host: "stun.miwifi.com",
        port: 3478,
        region: "asia-cn",
    },
];

/// Classified NAT mapping behavior derived from multi-server STUN probing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NatType {
    OpenInternet,
    FullOrRestrictedCone,
    Symmetric,
    UdpBlocked,
    #[default]
    Unknown,
}

impl NatType {
    pub const fn supports_udp_hole_punch(self) -> bool {
        matches!(self, Self::OpenInternet | Self::FullOrRestrictedCone)
    }
}

/// Aggregated STUN cluster probe report (never fabricates addresses without verified STUN replies).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StunProbeReport {
    pub local_addr: SocketAddr,
    pub reflexive_addrs: Vec<SocketAddr>,
    pub nat_type: NatType,
    pub probes_attempted: usize,
    pub probes_succeeded: usize,
    pub best_rtt_ms: Option<u32>,
}

/// Probe multiple STUN servers from the SAME `UdpSocket` to discover reflexive address(es)
/// and classify `NatType` (`OpenInternet` / `FullOrRestrictedCone` / `Symmetric` / `UdpBlocked`).
pub async fn probe_stun_cluster(
    sock: &UdpSocket,
    servers: &[SocketAddr],
    timeout_per_probe: Duration,
) -> StunProbeReport {
    let local_addr = sock
        .local_addr()
        .unwrap_or_else(|_| SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0));
    let mut reflexive_addrs = Vec::new();
    let mut best_rtt: Option<u32> = None;
    let mut probes_succeeded = 0usize;

    for &srv in servers {
        let started = Instant::now();
        if let Ok(mapped) = probe_stun_filtered(sock, srv, timeout_per_probe).await {
            let rtt = started.elapsed().as_millis() as u32;
            best_rtt = Some(best_rtt.map_or(rtt, |prev| prev.min(rtt)));
            probes_succeeded += 1;
            if !reflexive_addrs.contains(&mapped) {
                reflexive_addrs.push(mapped);
            }
        }
    }

    let nat_type = classify_nat_type(
        local_addr,
        &reflexive_addrs,
        probes_succeeded,
        servers.len(),
    );
    StunProbeReport {
        local_addr,
        reflexive_addrs,
        nat_type,
        probes_attempted: servers.len(),
        probes_succeeded,
        best_rtt_ms: best_rtt,
    }
}

/// RFC 5389 STUN probe resilient to concurrent non-STUN UDP traffic (e.g. incoming Disco Pings)
/// arriving on the same multiplexed UDP socket.
async fn probe_stun_filtered(
    sock: &UdpSocket,
    stun_server: SocketAddr,
    wait: Duration,
) -> Result<SocketAddr, Error> {
    let mut tx_id = [0u8; 12];
    getrandom::fill(&mut tx_id).map_err(|_| Error::other("csprng failure"))?;
    let req = StunPacket::binding_request(tx_id).encode();
    sock.send_to(&req, stun_server).await?;
    let deadline = Instant::now() + wait;
    let mut buf = [0u8; 1500];
    while let Some(rem) = deadline.checked_duration_since(Instant::now()) {
        let (n, _) = timeout(rem, sock.recv_from(&mut buf))
            .await
            .map_err(|_| Error::new(ErrorKind::TimedOut, "STUN probe timed out"))??;
        if let Ok(resp) = StunPacket::decode(&buf[..n])
            && resp.msg_type == STUN_BINDING_SUCCESS
            && resp.transaction_id == tx_id
            && let Some(addr) = resp.xor_mapped_addr
        {
            return Ok(addr);
        }
    }
    Err(Error::new(ErrorKind::TimedOut, "STUN probe timed out"))
}

/// Pure classifier for multi-STUN reflexive observations.
pub fn classify_nat_type(
    local_addr: SocketAddr,
    reflexive_addrs: &[SocketAddr],
    probes_succeeded: usize,
    probes_attempted: usize,
) -> NatType {
    if probes_attempted == 0 {
        return NatType::Unknown;
    }
    if probes_succeeded == 0 || reflexive_addrs.is_empty() {
        return NatType::UdpBlocked;
    }
    if reflexive_addrs.len() >= 2 {
        return NatType::Symmetric;
    }
    let mapped = reflexive_addrs[0];
    if mapped == local_addr && is_globally_routable_ip(mapped.ip()) {
        return NatType::OpenInternet;
    }
    NatType::FullOrRestrictedCone
}

/// Returns true if `ip` is globally routable (excludes loopback, RFC1918, CGNAT, link-local, ULA).
pub fn is_globally_routable_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            let cgnat = o[0] == 100 && (o[1] & 0xc0) == 64;
            !(v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_multicast()
                || v4.is_broadcast()
                || cgnat
                || o[0] == 0
                || o[0] >= 240)
        }
        IpAddr::V6(v6) => {
            let s0 = v6.segments()[0];
            let ula = (s0 & 0xfe00) == 0xfc00;
            let link_local = (s0 & 0xffc0) == 0xfe80;
            !(v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() || ula || link_local)
        }
    }
}

/// Bidirectional UDP hole-punching coordinator using `DiscoFrame::Ping` / `DiscoFrame::Pong`.
/// Concurrently sends Ping bursts to all peer candidates AND replies Pong to incoming peer Pings
/// so both NATed peers open their stateful UDP pinholes simultaneously.
pub async fn coordinate_udp_hole_punch(
    sock: &UdpSocket,
    peer_candidates: &[SocketAddr],
    sender_tag: [u8; 8],
    rounds: usize,
    interval: Duration,
) -> Result<(SocketAddr, u32), Error> {
    if peer_candidates.is_empty() {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "no peer UDP candidates for hole punch",
        ));
    }
    let mut nonce = [0u8; 8];
    getrandom::fill(&mut nonce).map_err(|_| Error::other("csprng failure"))?;
    let ping_bytes = DiscoFrame::Ping { nonce, sender_tag }.encode();
    let started = Instant::now();
    let mut buf = [0u8; 256];
    let rounds = rounds.clamp(1, 20);

    let mut replied_to_peer = false;
    for _ in 0..rounds {
        for &cand in peer_candidates {
            let _ = sock.send_to(&ping_bytes, cand).await;
        }
        let round_deadline = Instant::now() + interval;
        while let Some(rem) = round_deadline.checked_duration_since(Instant::now()) {
            match timeout(rem, sock.recv_from(&mut buf)).await {
                Ok(Ok((n, src))) => match DiscoFrame::decode(&buf[..n]) {
                    Ok(DiscoFrame::Ping {
                        nonce: peer_nonce, ..
                    }) => {
                        let pong = DiscoFrame::Pong {
                            nonce: peer_nonce,
                            responder_tag: sender_tag,
                        }
                        .encode();
                        let _ = sock.send_to(&pong, src).await;
                        let _ = sock.send_to(&ping_bytes, src).await;
                        replied_to_peer = true;
                    }
                    Ok(DiscoFrame::Pong {
                        nonce: reply_nonce, ..
                    }) if reply_nonce == nonce => {
                        let rtt = started.elapsed().as_millis() as u32;
                        if !replied_to_peer {
                            let grace = Instant::now() + interval.max(Duration::from_millis(50));
                            while let Some(grem) = grace.checked_duration_since(Instant::now()) {
                                match timeout(grem, sock.recv_from(&mut buf)).await {
                                    Ok(Ok((pn, psrc))) => {
                                        if let Ok(DiscoFrame::Ping {
                                            nonce: peer_nonce, ..
                                        }) = DiscoFrame::decode(&buf[..pn])
                                        {
                                            let pong = DiscoFrame::Pong {
                                                nonce: peer_nonce,
                                                responder_tag: sender_tag,
                                            }
                                            .encode();
                                            let _ = sock.send_to(&pong, psrc).await;
                                            break;
                                        }
                                    }
                                    _ => break,
                                }
                            }
                        }
                        return Ok((src, rtt));
                    }
                    _ => {}
                },
                Ok(Err(e)) => return Err(e),
                Err(_) => break,
            }
        }
    }
    Err(Error::new(
        ErrorKind::TimedOut,
        "bidirectional UDP hole punch timed out",
    ))
}

/// RFC 6886 NAT-PMP UDP mapping request (12 bytes: ver=0, op=1 UDP, reserved=0, internal, ext, lifetime).
pub fn encode_nat_pmp_udp_request(
    internal_port: u16,
    suggested_ext: u16,
    lifetime_secs: u32,
) -> [u8; 12] {
    let mut out = [0u8; 12];
    out[0] = 0; // version 0
    out[1] = 1; // opcode 1 = Map UDP
    out[4..6].copy_from_slice(&internal_port.to_be_bytes());
    out[6..8].copy_from_slice(&suggested_ext.to_be_bytes());
    out[8..12].copy_from_slice(&lifetime_secs.to_be_bytes());
    out
}

/// Decode a 16-byte RFC 6886 NAT-PMP UDP mapping response into `NatPortMapping`.
pub fn decode_nat_pmp_udp_response(buf: &[u8]) -> Result<NatPortMapping, Error> {
    if buf.len() < 16 {
        return Err(Error::new(
            ErrorKind::UnexpectedEof,
            "truncated NAT-PMP response",
        ));
    }
    if buf[0] != 0 || buf[1] != 129 {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "unexpected NAT-PMP version/opcode",
        ));
    }
    let result_code = u16::from_be_bytes([buf[2], buf[3]]);
    if result_code != 0 {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            format!("NAT-PMP gateway returned error code {result_code}"),
        ));
    }
    let internal_port = u16::from_be_bytes([buf[8], buf[9]]);
    let external_port = u16::from_be_bytes([buf[10], buf[11]]);
    let lease_secs = u32::from_be_bytes([buf[12], buf[13], buf[14], buf[15]]);
    if external_port == 0 {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "NAT-PMP external port is 0",
        ));
    }
    Ok(NatPortMapping {
        protocol: NatPortMappingProto::NatPmp,
        internal_port,
        external_port,
        lease_secs,
    })
}

/// Send a real RFC 6886 NAT-PMP UDP mapping probe to `gateway_addr` and parse the response.
pub async fn probe_nat_pmp_mapping(
    gateway_addr: SocketAddr,
    internal_port: u16,
    lease_secs: u32,
    wait: Duration,
) -> Result<NatPortMapping, Error> {
    let bind = if gateway_addr.is_ipv6() {
        "[::]:0"
    } else {
        "0.0.0.0:0"
    };
    let sock = UdpSocket::bind(bind).await?;
    let req = encode_nat_pmp_udp_request(internal_port, internal_port, lease_secs);
    sock.send_to(&req, gateway_addr).await?;
    let mut buf = [0u8; 64];
    let (n, _) = timeout(wait, sock.recv_from(&mut buf))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "NAT-PMP probe timed out"))??;
    decode_nat_pmp_udp_response(&buf[..n])
}

/// Build an RFC/UPnP IGD SSDP `M-SEARCH` datagram for router gateway discovery.
pub fn build_upnp_ssdp_msearch() -> &'static [u8] {
    concat!(
        "M-SEARCH * HTTP/1.1\r\n",
        "HOST: 239.255.255.250:1900\r\n",
        "MAN: \"ssdp:discover\"\r\n",
        "MX: 2\r\n",
        "ST: urn:schemas-upnp-org:device:InternetGatewayDevice:1\r\n\r\n"
    )
    .as_bytes()
}
