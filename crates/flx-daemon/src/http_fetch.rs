//! Clean UDP `BootstrapResolver` DNS resolution with SSRF & Fake-IP filtering.

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use flx_core::GuardrailError;
use flx_proto::BootstrapResolver;
use tokio::net::lookup_host;

pub use crate::sub_fetch::{FetchedHttpBytes, fetch_bytes_hardened};

/// Returns `true` ONLY for globally routable unicast IPs (or loopback when `allow_loopback == true`).
/// Unconditionally rejects private, CGNAT, link-local, ULA, Fake-IP, IPv4-compat, NAT64, and reserved IPs.
pub(crate) fn is_allowed_subscription_ip(ip: IpAddr, allow_loopback: bool) -> bool {
    let effective = match ip {
        IpAddr::V6(v6) => {
            if v6.is_loopback() {
                return allow_loopback;
            }
            if v6.is_unspecified() {
                return false;
            }
            if let Some(v4) = v6.to_ipv4_mapped() {
                IpAddr::V4(v4)
            } else {
                if flx_core::host::is_ipv4_compat_v6(v6) || flx_core::host::is_nat64_v6(v6) {
                    return false;
                }
                IpAddr::V6(v6)
            }
        }
        IpAddr::V4(v4) => IpAddr::V4(v4),
    };
    match effective {
        IpAddr::V4(v4) => {
            if v4.is_loopback() {
                return allow_loopback;
            }
            let oct = v4.octets();
            let is_this_net = oct[0] == 0;
            let is_cgnat = oct[0] == 100 && (oct[1] & 0xc0) == 64;
            let is_benchmark_fakeip = oct[0] == 198 && (oct[1] == 18 || oct[1] == 19);
            let is_reserved = oct[0] >= 240;
            !(is_this_net
                || v4.is_private()
                || is_cgnat
                || v4.is_link_local()
                || is_benchmark_fakeip
                || v4.is_multicast()
                || v4.is_broadcast()
                || is_reserved)
        }
        IpAddr::V6(v6) => {
            let seg0 = v6.segments()[0];
            let is_ula = (seg0 & 0xfe00) == 0xfc00;
            let is_link_local = (seg0 & 0xffc0) == 0xfe80;
            let is_site_local = (seg0 & 0xffc0) == 0xfec0;
            !(v6.is_multicast() || is_ula || is_link_local || is_site_local)
        }
    }
}

pub(crate) fn is_fake_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let oct = v4.octets();
            oct[0] == 198 && (oct[1] == 18 || oct[1] == 19)
        }
        IpAddr::V6(v6) => v6.to_ipv4_mapped().is_some_and(|v4| {
            let oct = v4.octets();
            oct[0] == 198 && (oct[1] == 18 || oct[1] == 19)
        }),
    }
}

const SYSTEM_DNS_FALLBACK_TIMEOUT: Duration = Duration::from_secs(3);

/// Resolve and SSRF-validate public IPs for `host` via clean `BootstrapResolver` first
/// (bypassing local Fake-IP `198.18.0.0/15` and poisoned OS resolvers), falling back to
/// SSRF-filtered system `lookup_host` only if Bootstrap DNS returns no clean addresses.
pub async fn resolve_subscription_ips_with_resolver(
    host: &str,
    port: u16,
    allow_loopback: bool,
    resolver: &BootstrapResolver,
) -> Result<Vec<IpAddr>, GuardrailError> {
    let trimmed = host.trim();
    let canonical = trimmed.trim_end_matches('.');
    if canonical.is_empty() {
        return Err(GuardrailError::sub_ssrf_blocked(
            trimmed,
            "SSRF guard blocked empty subscription host",
        ));
    }
    if let Ok(ip) = canonical.parse::<IpAddr>() {
        if !is_allowed_subscription_ip(ip, allow_loopback) {
            return Err(GuardrailError::sub_ssrf_blocked(
                trimmed,
                "SSRF guard blocked non-global subscription IP",
            ));
        }
        return Ok(vec![ip]);
    }

    if flx_core::host::is_loopback_hostname(canonical) {
        if !allow_loopback {
            return Err(GuardrailError::sub_ssrf_blocked(
                trimmed,
                "SSRF guard blocked loopback/localhost subscription host",
            ));
        }
        return Ok(vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]);
    }

    let mut valid_ips: Vec<IpAddr> = Vec::new();
    let mut saw_non_fakeip_blocked = false;

    if let Some(cached) = resolver.preferred_ip(canonical)
        && is_allowed_subscription_ip(cached, allow_loopback)
    {
        valid_ips.push(cached);
    }

    // 1. Direct clean UDP Bootstrap DNS (223.5.5.5 / 119.29.29.29) — immune to host Fake-IP.
    for ip in resolver.query_bootstrap(canonical).await {
        if is_allowed_subscription_ip(ip, allow_loopback) {
            if !valid_ips.contains(&ip) && valid_ips.len() < 4 {
                valid_ips.push(ip);
            }
        } else if !is_fake_ip(ip) {
            saw_non_fakeip_blocked = true;
        }
    }

    // 2. Only fall back to OS lookup_host if Bootstrap DNS returned zero clean public IPs.
    if valid_ips.is_empty()
        && let Ok(Ok(addrs)) =
            tokio::time::timeout(SYSTEM_DNS_FALLBACK_TIMEOUT, lookup_host((canonical, port))).await
    {
        for sa in addrs {
            let ip = sa.ip();
            if is_allowed_subscription_ip(ip, allow_loopback) {
                if !valid_ips.contains(&ip) && valid_ips.len() < 4 {
                    valid_ips.push(ip);
                }
            } else if !is_fake_ip(ip) {
                saw_non_fakeip_blocked = true;
            }
        }
    }

    if !valid_ips.is_empty() {
        return Ok(valid_ips);
    }
    if saw_non_fakeip_blocked {
        return Err(GuardrailError::sub_ssrf_blocked(
            trimmed,
            "SSRF guard blocked DNS-resolved non-global IP",
        ));
    }
    Err(GuardrailError::sub_dns_failed(
        trimmed,
        "DNS resolution failed or returned no routable public IP",
    ))
}
