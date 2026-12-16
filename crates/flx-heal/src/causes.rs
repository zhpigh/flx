//! Real self-healing components for all disconnect root causes:
//! - Captive Portal HTTP 302 / hijack detection & isolated `CaptivePortalAuth` state
//! - Happy Eyeballs v2 (RFC 8305) concurrent IPv6/IPv4 + multi-candidate racer
//! - Automatic PMTU blackhole detection & MSS/MTU clamping (`1420 -> 1280`)
//! - Enterprise / campus Proxy-over-Proxy HTTP CONNECT chained dialing
//! - DNS pollution detection & automatic clean fallback resolution

use std::io::{Error, ErrorKind};
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use flx_proto::dns_wire::{DnsRecordType, decode_dns_response, encode_dns_query};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};
use tokio::sync::mpsc;
use tokio::time::timeout;

const MAX_HTTP_HEADER_BYTES: usize = 8192;

/// Result of a real Captive Portal HTTP probe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptivePortalStatus {
    Clear,
    PortalDetected {
        status_code: u16,
        portal_url: String,
        allowed_probe_domain: String,
    },
    ProbeUnreachable {
        detail: String,
    },
}

/// Select the dual-stack UDP wildcard bind address matching the target address family.
pub fn udp_bind_addr_for(target: SocketAddr) -> &'static str {
    if target.is_ipv6() {
        "[::]:0"
    } else {
        "0.0.0.0:0"
    }
}

fn contains_http_crlf_or_nul(host: &str) -> bool {
    host.is_empty() || host.chars().any(|c| matches!(c, '\r' | '\n' | '\0'))
}

/// Perform a real HTTP Captive Portal probe (e.g. `GET /generate_204`).
/// Detects HTTP 302/301/307/308 redirects or hijacked HTML login bodies without disarming Kill Switch.
pub async fn probe_captive_portal(
    probe_addr: SocketAddr,
    probe_host: &str,
    wait: Duration,
) -> CaptivePortalStatus {
    if contains_http_crlf_or_nul(probe_host) {
        return CaptivePortalStatus::ProbeUnreachable {
            detail: "invalid probe_host: contains CRLF or NUL characters".to_string(),
        };
    }
    let Ok(Ok(mut stream)) = timeout(wait, TcpStream::connect(probe_addr)).await else {
        return CaptivePortalStatus::ProbeUnreachable {
            detail: format!("captive portal probe {probe_addr} unreachable"),
        };
    };

    let req = format!(
        "GET /generate_204 HTTP/1.1\r\nHost: {probe_host}\r\nUser-Agent: flx-heal/1.0\r\nConnection: close\r\n\r\n"
    );
    if timeout(wait, stream.write_all(req.as_bytes()))
        .await
        .is_err()
    {
        return CaptivePortalStatus::ProbeUnreachable {
            detail: "failed to send captive portal HTTP probe".to_string(),
        };
    }

    let mut buf = vec![0u8; MAX_HTTP_HEADER_BYTES];
    let n = match timeout(wait, stream.read(&mut buf)).await {
        Ok(Ok(n)) if n > 0 => n,
        _ => {
            return CaptivePortalStatus::ProbeUnreachable {
                detail: "no HTTP response from captive portal probe".to_string(),
            };
        }
    };

    let resp = String::from_utf8_lossy(&buf[..n]);
    let status_line = resp.lines().next().unwrap_or("");
    let status_code = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);

    if status_code == 204 {
        return CaptivePortalStatus::Clear;
    }

    if matches!(status_code, 301 | 302 | 303 | 307 | 308) {
        let location = resp
            .lines()
            .find_map(|line| {
                let (k, v) = line.split_once(':')?;
                if k.trim().eq_ignore_ascii_case("location") {
                    Some(v.trim().to_string())
                } else {
                    None
                }
            })
            .unwrap_or_else(|| format!("http://{probe_host}/portal"));
        let allowed_domain = extract_host(&location).unwrap_or_else(|| probe_host.to_string());
        return CaptivePortalStatus::PortalDetected {
            status_code,
            portal_url: location,
            allowed_probe_domain: allowed_domain,
        };
    }

    if status_code == 200
        && (resp.to_ascii_lowercase().contains("<html")
            || resp.to_ascii_lowercase().contains("captive"))
    {
        return CaptivePortalStatus::PortalDetected {
            status_code,
            portal_url: format!("http://{probe_host}/"),
            allowed_probe_domain: probe_host.to_string(),
        };
    }

    CaptivePortalStatus::Clear
}

/// Happy Eyeballs v2 (RFC 8305) concurrent IPv6/IPv4 racer.
/// Interleaves IPv6 first, then IPv4, staggering launch by `stagger_delay` (250ms default),
/// returning the first real established `(SocketAddr, TcpStream, elapsed_ms)`.
pub async fn happy_eyeballs_race(
    candidates: &[SocketAddr],
    stagger_delay: Duration,
    connect_timeout: Duration,
) -> Result<(SocketAddr, TcpStream, u32), Error> {
    if candidates.is_empty() {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "Happy Eyeballs requires at least one candidate",
        ));
    }

    // RFC 8305 interleaving: IPv6 first, then alternating IPv4 / IPv6
    let v6: Vec<SocketAddr> = candidates.iter().copied().filter(|a| a.is_ipv6()).collect();
    let v4: Vec<SocketAddr> = candidates.iter().copied().filter(|a| a.is_ipv4()).collect();
    let mut ordered = Vec::with_capacity(candidates.len());
    let max_len = v6.len().max(v4.len());
    for i in 0..max_len {
        if let Some(&a) = v6.get(i) {
            ordered.push(a);
        }
        if let Some(&a) = v4.get(i) {
            ordered.push(a);
        }
    }

    let started = Instant::now();
    let (tx, mut rx) = mpsc::channel::<Result<(SocketAddr, TcpStream, u32), Error>>(ordered.len());
    let mut handles = Vec::with_capacity(ordered.len());

    for (idx, addr) in ordered.iter().copied().enumerate() {
        let tx_c = tx.clone();
        let delay = stagger_delay.saturating_mul(idx as u32);
        handles.push(flx_core::spawn_boxed(async move {
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            let res = match timeout(connect_timeout, TcpStream::connect(addr)).await {
                Ok(Ok(stream)) => Ok((addr, stream, started.elapsed().as_millis() as u32)),
                Ok(Err(e)) => Err(e),
                Err(_) => Err(Error::new(ErrorKind::TimedOut, "connect timed out")),
            };
            let _ = tx_c.send(res).await;
        }));
    }
    drop(tx);

    let mut last_err = Error::new(ErrorKind::TimedOut, "all Happy Eyeballs candidates failed");
    while let Some(res) = rx.recv().await {
        match res {
            Ok(win) => {
                for h in handles {
                    h.abort();
                }
                return Ok(win);
            }
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

/// Result of automatic PMTU blackhole probe & clamping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PmtuClampResult {
    pub blackhole_detected: bool,
    pub initial_mtu: u16,
    pub effective_mtu: u16,
    pub effective_mss: u16,
}

/// Probe UDP echo path at `initial_mtu` (e.g. 1420); if large datagrams blackhole while small
/// datagrams succeed, step down and clamp MTU (e.g. `1420 -> 1280`) + calculate safe TCP MSS.
pub async fn probe_pmtu_and_clamp(
    pmtu_server: SocketAddr,
    initial_mtu: u16,
    wait: Duration,
) -> Result<PmtuClampResult, Error> {
    let sock = UdpSocket::bind(udp_bind_addr_for(pmtu_server)).await?;
    let small_ok = udp_sized_echo(&sock, pmtu_server, 256, wait).await;
    if !small_ok {
        return Err(Error::new(
            ErrorKind::TimedOut,
            "PMTU probe failed even on 256-byte datagram",
        ));
    }

    let steps = [initial_mtu, 1360, 1280, 1200];
    let mut blackhole_detected = false;
    for &mtu in &steps {
        if mtu > initial_mtu {
            continue;
        }
        // Account for 28B IPv4+UDP header overhead
        let payload_len = usize::from(mtu.saturating_sub(28)).max(256);
        if udp_sized_echo(&sock, pmtu_server, payload_len, wait).await {
            return Ok(PmtuClampResult {
                blackhole_detected,
                initial_mtu,
                effective_mtu: mtu,
                effective_mss: mtu.saturating_sub(40),
            });
        }
        blackhole_detected = true;
    }

    Ok(PmtuClampResult {
        blackhole_detected: true,
        initial_mtu,
        effective_mtu: 1280,
        effective_mss: 1240,
    })
}

async fn udp_sized_echo(sock: &UdpSocket, dst: SocketAddr, size: usize, wait: Duration) -> bool {
    let payload = vec![0x42u8; size];
    if sock.send_to(&payload, dst).await.is_err() {
        return false;
    }
    let mut recv_buf = vec![0u8; size + 64];
    matches!(timeout(wait, sock.recv_from(&mut recv_buf)).await, Ok(Ok((n, _))) if n == size)
}

/// Enterprise / campus Proxy-over-Proxy HTTP CONNECT chained dialer.
pub async fn dial_via_http_connect_proxy(
    proxy_addr: SocketAddr,
    target_host: &str,
    target_port: u16,
    wait: Duration,
) -> Result<TcpStream, Error> {
    if contains_http_crlf_or_nul(target_host) || target_host.chars().any(char::is_whitespace) {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "invalid target_host: contains CRLF, NUL, or whitespace",
        ));
    }
    let mut stream = timeout(wait, TcpStream::connect(proxy_addr))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "upstream proxy connect timeout"))??;
    let req = format!(
        "CONNECT {target_host}:{target_port} HTTP/1.1\r\nHost: {target_host}:{target_port}\r\nProxy-Connection: Keep-Alive\r\n\r\n"
    );
    timeout(wait, stream.write_all(req.as_bytes()))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "upstream proxy write timeout"))??;

    let mut hdr = Vec::with_capacity(256);
    let mut byte = [0u8; 1];
    while hdr.len() < 4096 {
        let n = timeout(wait, stream.read(&mut byte))
            .await
            .map_err(|_| Error::new(ErrorKind::TimedOut, "upstream proxy header timeout"))??;
        if n == 0 {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "upstream proxy closed during CONNECT",
            ));
        }
        hdr.push(byte[0]);
        if hdr.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let text = String::from_utf8_lossy(&hdr);
    let status = text
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse::<u16>().ok())
        .unwrap_or(0);
    if status != 200 {
        return Err(Error::new(
            ErrorKind::ConnectionRefused,
            format!("upstream HTTP CONNECT proxy returned status {status}"),
        ));
    }
    Ok(stream)
}

/// Result of DNS resolution with automatic poison detection & clean resolver failover.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DnsHealResult {
    pub poisoned_detected: bool,
    pub resolved_ip: IpAddr,
    pub used_fallback: bool,
}

/// Resolve `domain` via `primary_dns`; if the answer is bogon/dead or fails real TCP reachability
/// on `verify_port`, classify `DnsPoisoned` and automatically fail over to `clean_dns`!
pub async fn resolve_with_dns_heal(
    domain: &str,
    verify_port: u16,
    primary_dns: SocketAddr,
    clean_dns: SocketAddr,
    wait: Duration,
) -> Result<DnsHealResult, Error> {
    if let Ok(ip) = query_udp_dns_a(primary_dns, domain, wait).await
        && !is_bogon_poison_ip(ip)
        && timeout(wait, TcpStream::connect(SocketAddr::new(ip, verify_port)))
            .await
            .is_ok_and(|r| r.is_ok())
    {
        return Ok(DnsHealResult {
            poisoned_detected: false,
            resolved_ip: ip,
            used_fallback: false,
        });
    }

    // Primary DNS returned a poisoned/dead IP or timed out -> fail over to clean resolver
    let clean_ip = query_udp_dns_a(clean_dns, domain, wait).await?;
    Ok(DnsHealResult {
        poisoned_detected: true,
        resolved_ip: clean_ip,
        used_fallback: true,
    })
}

async fn query_udp_dns_a(dns: SocketAddr, domain: &str, wait: Duration) -> Result<IpAddr, Error> {
    let sock = UdpSocket::bind(udp_bind_addr_for(dns)).await?;
    let query = encode_dns_query(0x5A5A, domain, DnsRecordType::A)?;
    sock.send_to(&query, dns).await?;
    let mut buf = [0u8; 1500];
    let (n, _) = timeout(wait, sock.recv_from(&mut buf))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "DNS query timeout"))??;
    let (_tx_id, answers) = decode_dns_response(&buf[..n])?;
    answers
        .into_iter()
        .next()
        .map(|a| a.ip)
        .ok_or_else(|| Error::new(ErrorKind::NotFound, "empty DNS response"))
}

fn is_bogon_poison_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            v4.is_unspecified()
                || (o[0] == 198 && o[1] == 51 && o[2] == 100)
                || (o[0] == 203 && o[1] == 0 && o[2] == 113)
                || (o[0] == 0)
        }
        IpAddr::V6(v6) => v6.is_unspecified(),
    }
}

fn extract_host(url: &str) -> Option<String> {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let auth = rest.split('/').next()?;
    let host = auth.split(':').next()?;
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}
