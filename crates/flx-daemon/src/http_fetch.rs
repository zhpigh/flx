//! Clean UDP `BootstrapResolver` DNS resolution with SSRF & Fake-IP filtering.

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use flx_core::GuardrailError;
use flx_proto::BootstrapResolver;
use tokio::net::lookup_host;

pub use crate::sub_fetch::{FetchedHttpBytes, fetch_bytes_hardened};
use crate::sub_parse::{is_allowed_subscription_ip, is_fake_ip};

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
    if let Ok(ip) = trimmed.parse::<IpAddr>() {
        if !is_allowed_subscription_ip(ip, allow_loopback) {
            return Err(GuardrailError::sub_ssrf_blocked(
                trimmed,
                "SSRF guard blocked non-global subscription IP",
            ));
        }
        return Ok(vec![ip]);
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower == "localhost" || lower.ends_with(".localhost") {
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

    if let Some(cached) = resolver.preferred_ip(trimmed)
        && is_allowed_subscription_ip(cached, allow_loopback)
    {
        valid_ips.push(cached);
    }

    // 1. Direct clean UDP Bootstrap DNS (223.5.5.5 / 119.29.29.29) — immune to host Fake-IP.
    for ip in resolver.query_bootstrap(trimmed).await {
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
            tokio::time::timeout(SYSTEM_DNS_FALLBACK_TIMEOUT, lookup_host((trimmed, port))).await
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
