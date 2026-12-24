//! Clean UDP `BootstrapResolver` DNS resolution with SSRF & Fake-IP filtering.

use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use flx_core::GuardrailError;
use flx_proto::BootstrapResolver;
use tokio::net::lookup_host;

pub use crate::sub_fetch::{FetchedHttpBytes, fetch_bytes_hardened};

/// Returns `true` ONLY for globally routable unicast IPs (or loopback when `allow_loopback == true`).
/// Unconditionally rejects private, CGNAT, link-local, ULA, Fake-IP, IPv4-compat, NAT64, SIIT,
/// 6to4, Teredo, Discard, Benchmark, Doc, ORCHID, and reserved IPs.
pub(crate) fn is_allowed_subscription_ip(ip: IpAddr, allow_loopback: bool) -> bool {
    match ip {
        IpAddr::V4(v4) => is_allowed_subscription_v4(v4, allow_loopback),
        IpAddr::V6(v6) => {
            if v6.is_loopback() {
                return allow_loopback;
            }
            if let Some(v4) = v6.to_ipv4_mapped() {
                is_allowed_subscription_v4(v4, allow_loopback)
            } else {
                !flx_core::host::is_non_global_ipv6(v6)
            }
        }
    }
}

fn is_allowed_subscription_v4(v4: Ipv4Addr, allow_loopback: bool) -> bool {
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

/// Outcome of SSRF-validated DNS resolution for subscription/ruleset HTTP fetches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SubDnsOutcome {
    /// Clean globally routable IPs (or loopback when explicitly allowed) safe to pin via `--resolve`.
    PinnedIps(Vec<IpAddr>),
    /// Valid external public hostname resolved to RFC2544 Fake-IP (`198.18.0.0/15`), indicating
    /// an active transparent local Fake-IP TUN proxy (e.g. Clash Verge / Mihomo / Surge).
    FakeIpTransparent(IpAddr),
}

/// Returns `true` ONLY for non-IP external public hostnames (rejects literal IPs, single-label
/// hosts, loopback hostnames, and local/private suffixes `.local`/`.localhost`/`.internal`/`.lan`/`.home.arpa`/`.flx`).
pub(crate) fn is_public_external_hostname(host: &str) -> bool {
    let canonical = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if canonical.is_empty()
        || !canonical.contains('.')
        || canonical.parse::<IpAddr>().is_ok()
        || flx_core::host::is_loopback_hostname(&canonical)
    {
        return false;
    }
    const FORBIDDEN_SUFFIXES: &[&str] = &[
        ".local",
        ".localhost",
        ".internal",
        ".lan",
        ".home.arpa",
        ".flx",
    ];
    !FORBIDDEN_SUFFIXES
        .iter()
        .any(|suf| canonical.ends_with(suf))
}

/// Pure SSRF & Fake-IP classifier for DNS answers returned for `host`.
pub(crate) fn classify_resolved_sub_ips(
    host: &str,
    resolved: &[IpAddr],
    allow_loopback: bool,
) -> Result<SubDnsOutcome, GuardrailError> {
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
        return Ok(SubDnsOutcome::PinnedIps(vec![ip]));
    }
    if flx_core::host::is_loopback_hostname(canonical) {
        if !allow_loopback {
            return Err(GuardrailError::sub_ssrf_blocked(
                trimmed,
                "SSRF guard blocked loopback/localhost subscription host",
            ));
        }
        return Ok(SubDnsOutcome::PinnedIps(vec![IpAddr::V4(
            Ipv4Addr::LOCALHOST,
        )]));
    }

    let mut valid_ips: Vec<IpAddr> = Vec::new();
    let mut first_fakeip: Option<IpAddr> = None;
    let mut saw_non_fakeip_blocked = false;
    for &ip in resolved {
        if is_allowed_subscription_ip(ip, allow_loopback) {
            if !valid_ips.contains(&ip) && valid_ips.len() < 4 {
                valid_ips.push(ip);
            }
        } else if is_fake_ip(ip) {
            if first_fakeip.is_none() {
                first_fakeip = Some(ip);
            }
        } else {
            saw_non_fakeip_blocked = true;
        }
    }

    if !valid_ips.is_empty() {
        return Ok(SubDnsOutcome::PinnedIps(valid_ips));
    }
    if saw_non_fakeip_blocked {
        return Err(GuardrailError::sub_ssrf_blocked(
            trimmed,
            "SSRF guard blocked DNS-resolved non-global IP",
        ));
    }
    if let Some(fake_ip) = first_fakeip
        && is_public_external_hostname(canonical)
    {
        return Ok(SubDnsOutcome::FakeIpTransparent(fake_ip));
    }
    Err(GuardrailError::sub_dns_failed(
        trimmed,
        "DNS resolution failed or returned no routable public IP",
    ))
}

/// Resolve subscription endpoint with strict SSRF protection + transparent Fake-IP recognition
/// for valid public external hostnames when a local TUN proxy intercepts DNS with `198.18.0.0/15`.
pub(crate) async fn resolve_subscription_endpoint(
    host: &str,
    port: u16,
    allow_loopback: bool,
    resolver: &BootstrapResolver,
) -> Result<SubDnsOutcome, GuardrailError> {
    let trimmed = host.trim();
    let canonical = trimmed.trim_end_matches('.');
    if canonical.is_empty()
        || canonical.parse::<IpAddr>().is_ok()
        || flx_core::host::is_loopback_hostname(canonical)
    {
        return classify_resolved_sub_ips(trimmed, &[], allow_loopback);
    }

    let mut gathered: Vec<IpAddr> = Vec::new();
    if let Some(cached) = resolver.preferred_ip(canonical) {
        gathered.push(cached);
    }
    for ip in resolver.query_bootstrap(canonical).await {
        if !gathered.contains(&ip) {
            gathered.push(ip);
        }
    }
    let has_clean_public = gathered
        .iter()
        .any(|&ip| is_allowed_subscription_ip(ip, allow_loopback));
    if !has_clean_public
        && let Ok(Ok(addrs)) =
            tokio::time::timeout(SYSTEM_DNS_FALLBACK_TIMEOUT, lookup_host((canonical, port))).await
    {
        for sa in addrs {
            let ip = sa.ip();
            if !gathered.contains(&ip) {
                gathered.push(ip);
            }
        }
    }
    classify_resolved_sub_ips(trimmed, &gathered, allow_loopback)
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

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};

    use super::{SubDnsOutcome, classify_resolved_sub_ips};
    use crate::sub_parse::validate_sub_url;

    #[test]
    fn literal_fakeip_and_private_ssrf_urls_remain_strictly_blocked() {
        for blocked in [
            "https://198.18.0.1/sub",
            "https://198.19.255.254/sub",
            "http://127.0.0.1/sub",
            "http://localhost/sub",
            "http://169.254.169.254/latest/meta-data",
            "http://10.0.0.1/sub",
            "http://100.64.0.1/sub",
        ] {
            assert!(
                validate_sub_url(blocked, false).is_err(),
                "expected SSRF block for {blocked}"
            );
        }
        for host in [
            "198.18.0.1",
            "127.0.0.1",
            "localhost",
            "169.254.169.254",
            "10.0.0.1",
        ] {
            assert!(classify_resolved_sub_ips(host, &[], false).is_err());
        }
    }

    #[test]
    fn external_hostname_resolving_to_fakeip_is_allowed_while_local_or_mixed_ssrf_stays_blocked() {
        let fake_ip = IpAddr::V4(Ipv4Addr::new(198, 18, 0, 34));
        let ok = classify_resolved_sub_ips("sub.airport.example", &[fake_ip], false).unwrap();
        assert_eq!(ok, SubDnsOutcome::FakeIpTransparent(fake_ip));

        for bad_host in ["router.local", "api.internal", "svc.localhost", "intranet"] {
            assert!(classify_resolved_sub_ips(bad_host, &[fake_ip], false).is_err());
        }
        let priv_ip = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1));
        assert!(
            classify_resolved_sub_ips("sub.airport.example", &[fake_ip, priv_ip], false).is_err()
        );
    }
}
