//! Pure-Rust zero-dependency RFC-1035 UDP DNS wire codec and SSRF/domain scope filters.

use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use tokio::net::UdpSocket;

use crate::addr::fill_random;

pub const DNS_TYPE_A: u16 = 1;
pub const DNS_TYPE_CNAME: u16 = 5;
pub const DNS_TYPE_AAAA: u16 = 28;
const DNS_CLASS_IN: u16 = 1;
const MAX_DNS_JUMPS: usize = 32;

/// Returns `true` only for multi-label public domains (skips IP literals, `localhost`,
/// `*.local`, `*.internal`, `*.home.arpa`, `*.invalid`, and single-label hosts).
pub fn is_public_domain(host: &str) -> bool {
    let norm = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if norm.is_empty() || !norm.contains('.') || norm.parse::<IpAddr>().is_ok() {
        return false;
    }
    !(norm == "localhost"
        || norm.ends_with(".localhost")
        || norm.ends_with(".local")
        || norm.ends_with(".internal")
        || norm.ends_with(".home.arpa")
        || norm.ends_with(".invalid"))
}

/// SSRF / DNS-rebinding guard for external Bootstrap DNS responses (aligned with `sub_parse.rs`).
/// Unconditionally rejects loopback, `0.0.0.0/8`, RFC 1918 (`10/8`, `172.16/12`, `192.168/16`),
/// CGNAT `100.64/10`, link-local (`169.254/16`, `fe80::/10`), Fake-IP `198.18/15`, reserved `240/4`,
/// broadcast, multicast, IPv6 ULA `fc00::/7`, site-local `fec0::/10`, and IPv4-mapped equivalents.
pub fn is_safe_bootstrap_ip(ip: IpAddr) -> bool {
    let effective = match ip {
        IpAddr::V6(v6) => {
            if v6.is_loopback()
                || v6.is_unspecified()
                || flx_core::host::is_nat64_v6(v6)
                || flx_core::host::is_ipv4_compat_v6(v6)
            {
                return false;
            }
            if let Some(v4) = v6.to_ipv4_mapped() {
                IpAddr::V4(v4)
            } else {
                IpAddr::V6(v6)
            }
        }
        IpAddr::V4(v4) => IpAddr::V4(v4),
    };

    match effective {
        IpAddr::V4(v4) => is_safe_ipv4(v4),
        IpAddr::V6(v6) => {
            let seg0 = v6.segments()[0];
            let is_ula = (seg0 & 0xfe00) == 0xfc00;
            let is_link_local = (seg0 & 0xffc0) == 0xfe80;
            let is_site_local = (seg0 & 0xffc0) == 0xfec0;
            !(v6.is_multicast() || is_ula || is_link_local || is_site_local)
        }
    }
}

fn is_safe_ipv4(v4: Ipv4Addr) -> bool {
    let oct = v4.octets();
    let is_this_net = oct[0] == 0;
    let is_cgnat = oct[0] == 100 && (oct[1] & 0xc0) == 64;
    let is_benchmark_fakeip = oct[0] == 198 && (oct[1] == 18 || oct[1] == 19);
    let is_reserved = oct[0] >= 240;
    !(is_this_net
        || v4.is_loopback()
        || v4.is_private()
        || is_cgnat
        || v4.is_link_local()
        || is_benchmark_fakeip
        || v4.is_broadcast()
        || v4.is_multicast()
        || is_reserved)
}

/// Build an RFC-1035 standard recursive UDP DNS query packet (`RD=1`, `QDCOUNT=1`).
pub fn encode_dns_query(domain: &str, qtype: u16, txid: u16) -> std::io::Result<Vec<u8>> {
    let trimmed = domain.trim().trim_end_matches('.');
    if trimmed.is_empty() || trimmed.len() > 253 {
        return Err(Error::new(ErrorKind::InvalidInput, "invalid DNS domain"));
    }
    let mut pkt = Vec::with_capacity(12 + trimmed.len() + 6);
    pkt.extend_from_slice(&txid.to_be_bytes());
    pkt.extend_from_slice(&0x0100u16.to_be_bytes()); // Standard query, RD=1
    pkt.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT=1
    pkt.extend_from_slice(&0u16.to_be_bytes()); // ANCOUNT=0
    pkt.extend_from_slice(&0u16.to_be_bytes()); // NSCOUNT=0
    pkt.extend_from_slice(&0u16.to_be_bytes()); // ARCOUNT=0
    for label in trimmed.split('.') {
        let bytes = label.as_bytes();
        if bytes.is_empty() || bytes.len() > 63 {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "invalid DNS label length",
            ));
        }
        pkt.push(bytes.len() as u8);
        pkt.extend_from_slice(bytes);
    }
    pkt.push(0);
    pkt.extend_from_slice(&qtype.to_be_bytes());
    pkt.extend_from_slice(&DNS_CLASS_IN.to_be_bytes());
    Ok(pkt)
}

/// Parse an RFC-1035 DNS response packet, safely traversing compression pointers and CNAME records,
/// returning all deduplicated `A` and `AAAA` IP addresses from the Answer section.
pub fn parse_dns_response(pkt: &[u8], expected_txid: u16) -> std::io::Result<Vec<IpAddr>> {
    if pkt.len() < 12 {
        return Err(Error::new(
            ErrorKind::UnexpectedEof,
            "truncated DNS response header",
        ));
    }
    let txid = u16::from_be_bytes([pkt[0], pkt[1]]);
    if txid != expected_txid {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "DNS response transaction ID mismatch",
        ));
    }
    let flags = u16::from_be_bytes([pkt[2], pkt[3]]);
    if (flags & 0x8000) == 0 {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "DNS packet is not a response",
        ));
    }
    if (flags & 0x000f) != 0 {
        return Ok(Vec::new());
    }
    let qdcount = u16::from_be_bytes([pkt[4], pkt[5]]) as usize;
    let ancount = u16::from_be_bytes([pkt[6], pkt[7]]) as usize;

    let mut off = 12usize;
    for _ in 0..qdcount {
        skip_dns_name(pkt, &mut off)?;
        off = off
            .checked_add(4)
            .filter(|&end| end <= pkt.len())
            .ok_or_else(|| Error::new(ErrorKind::UnexpectedEof, "truncated DNS question"))?;
    }

    let mut ips = Vec::new();
    for _ in 0..ancount {
        skip_dns_name(pkt, &mut off)?;
        if off + 10 > pkt.len() {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated DNS answer header",
            ));
        }
        let rtype = u16::from_be_bytes([pkt[off], pkt[off + 1]]);
        let rclass = u16::from_be_bytes([pkt[off + 2], pkt[off + 3]]);
        let rdlength = u16::from_be_bytes([pkt[off + 8], pkt[off + 9]]) as usize;
        off += 10;
        let rdata_end = off
            .checked_add(rdlength)
            .filter(|&end| end <= pkt.len())
            .ok_or_else(|| Error::new(ErrorKind::UnexpectedEof, "truncated DNS rdata"))?;
        if rclass == DNS_CLASS_IN {
            if rtype == DNS_TYPE_A && rdlength == 4 {
                let ip = IpAddr::V4(Ipv4Addr::new(
                    pkt[off],
                    pkt[off + 1],
                    pkt[off + 2],
                    pkt[off + 3],
                ));
                push_unique_ip(&mut ips, ip);
            } else if rtype == DNS_TYPE_AAAA && rdlength == 16 {
                let mut raw = [0u8; 16];
                raw.copy_from_slice(&pkt[off..rdata_end]);
                push_unique_ip(&mut ips, IpAddr::V6(Ipv6Addr::from(raw)));
            }
        }
        off = rdata_end;
    }
    Ok(ips)
}

fn skip_dns_name(pkt: &[u8], off: &mut usize) -> std::io::Result<()> {
    let mut cur = *off;
    let mut jumped = false;
    let mut jumps = 0usize;
    loop {
        if cur >= pkt.len() {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated DNS domain name",
            ));
        }
        let len = pkt[cur];
        if len == 0 {
            if !jumped {
                *off = cur + 1;
            }
            return Ok(());
        }
        if (len & 0xc0) == 0xc0 {
            if cur + 1 >= pkt.len() {
                return Err(Error::new(
                    ErrorKind::UnexpectedEof,
                    "truncated DNS compression pointer",
                ));
            }
            jumps += 1;
            if jumps > MAX_DNS_JUMPS {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    "DNS compression pointer loop",
                ));
            }
            if !jumped {
                *off = cur + 2;
                jumped = true;
            }
            let ptr = (((len & 0x3f) as usize) << 8) | (pkt[cur + 1] as usize);
            if ptr >= pkt.len() {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    "DNS compression pointer out of bounds",
                ));
            }
            cur = ptr;
        } else if (len & 0xc0) != 0 {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "invalid DNS label type bits",
            ));
        } else {
            cur = cur
                .checked_add(1 + len as usize)
                .filter(|&end| end <= pkt.len())
                .ok_or_else(|| Error::new(ErrorKind::UnexpectedEof, "truncated DNS label"))?;
        }
    }
}

/// Send one RFC-1035 UDP query to `server` within `timeout`, returning SSRF-filtered IPs.
pub async fn query_udp_dns(
    server: SocketAddr,
    domain: &str,
    qtype: u16,
    timeout: Duration,
) -> Vec<IpAddr> {
    let mut rand_id = [0u8; 2];
    if fill_random(&mut rand_id).is_err() {
        return Vec::new();
    }
    let txid = u16::from_be_bytes(rand_id);
    let Ok(query) = encode_dns_query(domain, qtype, txid) else {
        return Vec::new();
    };
    let bind_addr: SocketAddr = if server.is_ipv6() {
        ([0u16; 8], 0).into()
    } else {
        ([0, 0, 0, 0], 0).into()
    };
    let work = async {
        let sock = UdpSocket::bind(bind_addr).await.ok()?;
        sock.connect(server).await.ok()?;
        sock.send(&query).await.ok()?;
        let mut buf = [0u8; 1500];
        let n = sock.recv(&mut buf).await.ok()?;
        let parsed = parse_dns_response(&buf[..n], txid).ok()?;
        Some(
            parsed
                .into_iter()
                .filter(|ip| is_safe_bootstrap_ip(*ip))
                .collect::<Vec<_>>(),
        )
    };
    tokio::time::timeout(timeout, work)
        .await
        .ok()
        .flatten()
        .unwrap_or_default()
}

pub(crate) fn push_unique_ip(vec: &mut Vec<IpAddr>, ip: IpAddr) {
    if !vec.contains(&ip) {
        vec.push(ip);
    }
}
