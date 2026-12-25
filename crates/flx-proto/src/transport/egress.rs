//! Pure-safe-Rust physical default-egress detection (Fake-IP TUN bypass) and RFC 8484 DoH fallback.
//!
//! When a transparent Fake-IP TUN proxy (e.g. Clash Verge / Mihomo / Surge using `198.18.0.0/15`)
//! captures the host's default route, unbound UDP `:53` queries are hijacked into Fake-IPs and
//! unbound TCP connects receive local 2 ms TUN SYN-ACKs before reaching the real remote server.
//! Binding probe sockets to the physical NIC's local IPv4 address bypasses the Fake-IP TUN using
//! 100% safe standard-library / Tokio socket APIs (`unsafe_code = "forbid"`, zero new crates).

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket as StdUdpSocket};
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
use std::time::{Duration, Instant};

use flx_core::is_fake_ip;
use rustls::pki_types::ServerName;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpSocket, TcpStream};
use tokio_rustls::TlsConnector;

use super::bootstrap_dns_wire::{
    encode_dns_query, is_safe_bootstrap_ip, parse_dns_response, push_unique_ip,
};
use super::{TlsConfig, build_tls_client_config};
use crate::addr::fill_random;

const EGRESS_CACHE_TTL: Duration = Duration::from_secs(15);
const MAX_DOH_RESPONSE_BYTES: usize = 16 * 1024;

#[derive(Debug, Clone, Copy)]
struct CachedEgress {
    ip: Option<Ipv4Addr>,
    expires_at: Instant,
}

fn egress_cache() -> &'static StdMutex<Option<CachedEgress>> {
    static CACHE: OnceLock<StdMutex<Option<CachedEgress>>> = OnceLock::new();
    CACHE.get_or_init(|| StdMutex::new(None))
}

/// Detect whether a Fake-IP TUN (`198.18.0.0/15`) currently intercepts the host's default IPv4 route,
/// and if so return the underlying physical NIC's IPv4 address (cached for 15 s).
///
/// Returns `None` with zero subprocesses whenever no Fake-IP TUN is active.
pub fn detect_physical_egress_v4() -> Option<Ipv4Addr> {
    let now = Instant::now();
    if let Ok(guard) = egress_cache().lock()
        && let Some(entry) = *guard
        && now < entry.expires_at
    {
        return entry.ip;
    }

    let detected = probe_physical_egress_v4_uncached();
    if let Ok(mut guard) = egress_cache().lock() {
        *guard = Some(CachedEgress {
            ip: detected,
            expires_at: now + EGRESS_CACHE_TTL,
        });
    }
    detected
}

/// Clear the cached physical egress IPv4 (e.g. after bind error or network wake).
pub fn invalidate_physical_egress_cache() {
    if let Ok(mut guard) = egress_cache().lock() {
        *guard = None;
    }
}

/// Returns `true` when the OS routes public IPv4 traffic (`1.1.1.1:53`) through a Fake-IP TUN
/// (`198.18.0.0/15`) without sending a single packet.
pub fn is_fake_ip_tun_default_route() -> bool {
    let Ok(sock) = StdUdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else {
        return false;
    };
    let probe_dst = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)), 53);
    if sock.connect(probe_dst).is_err() {
        return false;
    }
    sock.local_addr().is_ok_and(|sa| is_fake_ip(sa.ip()))
}

fn probe_physical_egress_v4_uncached() -> Option<Ipv4Addr> {
    if !is_fake_ip_tun_default_route() {
        return None;
    }
    discover_physical_nic_ipv4()
}

fn source_ipv4_for_gateway(gw: Ipv4Addr) -> Option<Ipv4Addr> {
    let sock = StdUdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    sock.connect(SocketAddr::new(IpAddr::V4(gw), 53)).ok()?;
    match sock.local_addr().ok()?.ip() {
        IpAddr::V4(v4)
            if !v4.is_loopback() && !v4.is_unspecified() && !is_fake_ip(IpAddr::V4(v4)) =>
        {
            Some(v4)
        }
        _ => None,
    }
}

#[cfg(target_os = "macos")]
fn discover_physical_nic_ipv4() -> Option<Ipv4Addr> {
    use std::process::Command;

    let out = Command::new("/sbin/route")
        .args(["-n", "get", "default"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut gateway: Option<Ipv4Addr> = None;
    let mut iface: Option<String> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("gateway:") {
            if let Ok(ip) = rest.trim().parse::<Ipv4Addr>() {
                gateway = Some(ip);
            }
        } else if let Some(rest) = trimmed.strip_prefix("interface:") {
            let name = rest.trim();
            if !name.is_empty() && !name.starts_with("utun") && !name.starts_with("lo") {
                iface = Some(name.to_string());
            }
        }
    }
    if let Some(gw) = gateway
        && !is_fake_ip(IpAddr::V4(gw))
        && let Some(src) = source_ipv4_for_gateway(gw)
    {
        return Some(src);
    }
    if let Some(ifname) = iface {
        let ip_out = Command::new("/usr/sbin/ipconfig")
            .args(["getifaddr", &ifname])
            .output()
            .ok()?;
        if ip_out.status.success() {
            let raw = String::from_utf8_lossy(&ip_out.stdout);
            if let Ok(v4) = raw.trim().parse::<Ipv4Addr>()
                && !v4.is_loopback()
                && !v4.is_unspecified()
                && !is_fake_ip(IpAddr::V4(v4))
            {
                return Some(v4);
            }
        }
    }
    None
}

#[cfg(target_os = "linux")]
fn discover_physical_nic_ipv4() -> Option<Ipv4Addr> {
    let table = std::fs::read_to_string("/proc/net/route").ok()?;
    for line in table.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 3 {
            continue;
        }
        let iface = cols[0];
        if iface.starts_with("tun") || iface.starts_with("utun") || iface == "lo" {
            continue;
        }
        if cols[1] != "00000000" {
            continue;
        }
        if let Ok(gw_le) = u32::from_str_radix(cols[2], 16) {
            let gw = Ipv4Addr::from(gw_le.to_le_bytes());
            if !gw.is_unspecified()
                && !is_fake_ip(IpAddr::V4(gw))
                && let Some(src) = source_ipv4_for_gateway(gw)
            {
                return Some(src);
            }
        }
    }
    None
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn discover_physical_nic_ipv4() -> Option<Ipv4Addr> {
    None
}

/// Connect TCP to `target`, optionally binding to `phys_bind_v4` for non-loopback non-Fake-IP IPv4
/// destinations so probes bypass transparent Fake-IP TUN interception and measure real latency.
pub async fn connect_tcp_direct(
    target: SocketAddr,
    phys_bind_v4: Option<Ipv4Addr>,
) -> io::Result<TcpStream> {
    if target.is_ipv4()
        && !target.ip().is_loopback()
        && !is_fake_ip(target.ip())
        && let Some(local_v4) = phys_bind_v4
    {
        let sock = TcpSocket::new_v4()?;
        match sock.bind(SocketAddr::new(IpAddr::V4(local_v4), 0)) {
            Ok(()) => return sock.connect(target).await,
            Err(_) => invalidate_physical_egress_cache(),
        }
    }
    TcpStream::connect(target).await
}

/// Concurrent RFC 8484 DNS-over-HTTPS fallback (`223.5.5.5:443` & `1.1.1.1:443`) using pure Rust
/// `tokio-rustls` + existing RFC-1035 wire codec. Strictly filters answers via `is_safe_bootstrap_ip`.
pub async fn query_doh_dns(
    domain: &str,
    qtype: u16,
    timeout: Duration,
    phys_bind_v4: Option<Ipv4Addr>,
) -> Vec<IpAddr> {
    const DOH_ENDPOINTS: &[(Ipv4Addr, &str, &str)] = &[
        (Ipv4Addr::new(223, 5, 5, 5), "dns.alidns.com", "/dns-query"),
        (
            Ipv4Addr::new(1, 1, 1, 1),
            "cloudflare-dns.com",
            "/dns-query",
        ),
    ];
    let mut receivers = Vec::with_capacity(DOH_ENDPOINTS.len());
    for &(ip, sni, path) in DOH_ENDPOINTS {
        let dom = domain.to_string();
        let (tx, rx) = tokio::sync::oneshot::channel();
        flx_core::spawn_boxed(async move {
            let ips = query_single_doh(ip, sni, path, &dom, qtype, timeout, phys_bind_v4).await;
            let _ = tx.send(ips);
        });
        receivers.push(rx);
    }
    let mut merged = Vec::new();
    for rx in receivers {
        if let Ok(ips) = rx.await {
            for ip in ips {
                push_unique_ip(&mut merged, ip);
            }
        }
    }
    merged
}

async fn query_single_doh(
    server_ip: Ipv4Addr,
    sni: &str,
    path: &str,
    domain: &str,
    qtype: u16,
    timeout: Duration,
    phys_bind_v4: Option<Ipv4Addr>,
) -> Vec<IpAddr> {
    let mut rand_id = [0u8; 2];
    if fill_random(&mut rand_id).is_err() {
        return Vec::new();
    }
    let txid = u16::from_be_bytes(rand_id);
    let Ok(wire_query) = encode_dns_query(domain, qtype, txid) else {
        return Vec::new();
    };
    let tls_cfg = TlsConfig::new(sni);
    let Ok(client_cfg) = build_tls_client_config(&tls_cfg) else {
        return Vec::new();
    };
    let Ok(server_name) = ServerName::try_from(sni.to_string()) else {
        return Vec::new();
    };
    let connector = TlsConnector::from(Arc::new(client_cfg));
    let target = SocketAddr::new(IpAddr::V4(server_ip), 443);

    let work = async {
        let tcp = connect_tcp_direct(target, phys_bind_v4).await.ok()?;
        let mut tls = connector.connect(server_name, tcp).await.ok()?;
        let header = format!(
            "POST {path} HTTP/1.1\r\nHost: {sni}\r\nContent-Type: application/dns-message\r\nAccept: application/dns-message\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            wire_query.len()
        );
        tls.write_all(header.as_bytes()).await.ok()?;
        tls.write_all(&wire_query).await.ok()?;
        tls.flush().await.ok()?;

        let mut resp = Vec::with_capacity(512);
        let mut limited = tls.take(MAX_DOH_RESPONSE_BYTES as u64);
        let _ = limited.read_to_end(&mut resp).await;
        parse_doh_http_body(&resp, txid)
    };

    tokio::time::timeout(timeout, work)
        .await
        .ok()
        .flatten()
        .unwrap_or_default()
}

fn parse_doh_http_body(resp: &[u8], expected_txid: u16) -> Option<Vec<IpAddr>> {
    let sep = resp.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&resp[..sep]).ok()?;
    let status_line = head.lines().next()?;
    let status_code: u16 = status_line.split_whitespace().nth(1)?.parse().ok()?;
    if status_code != 200 {
        return None;
    }
    let body = &resp[sep + 4..];
    let parsed = parse_dns_response(body, expected_txid).ok()?;
    Some(
        parsed
            .into_iter()
            .filter(|ip| is_safe_bootstrap_ip(*ip))
            .collect(),
    )
}
