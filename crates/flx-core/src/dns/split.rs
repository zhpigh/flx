//! Wave 73 & Wave 83A split-DNS cache maintenance, mode-aware anti-leak routing
//! (`Rule` / `Global` / `Direct`), and anti-poisoning inspection on [`UnifiedDnsEngine`].

use std::net::{IpAddr, Ipv4Addr};

use crate::RoutingMode;
use crate::dns::cache::{
    is_magic_flx_domain, is_mesh_domain, is_private_bypass_suffix, normalize_dns_host,
};
use crate::dns::engine::UnifiedDnsEngine;
use crate::dns::types::{DnsResolutionSource, DnsResolveOutcome, DnsUpstreamRoute};
use crate::dns::watchdog::DnsAnomalyKind;
use crate::safety::GuardrailError;

impl UnifiedDnsEngine {
    /// Classify a canonical host under an explicit [`RoutingMode`] (`Rule` / `Global` / `Direct`)
    /// with strict zero-DNS-leak guarantees:
    /// - Private Mesh (`*.flx.mesh`), custom intranet, and loopback/local suffixes NEVER leak or get hijacked.
    /// - `Rule`: domestic/sensitive -> `ChinaDirect` (local DNS), overseas/proxy -> `OverseasSecure` (encrypted remote DNS).
    /// - `Global`: all public domains -> `OverseasSecure` (encrypted remote DNS, zero local ISP leak).
    /// - `Direct`: all public domains -> `ChinaDirect` (local direct DNS, zero Fake-IP hijack).
    pub fn classify_domain_for_mode(
        &self,
        canonical_host: &str,
        mode: RoutingMode,
    ) -> (DnsUpstreamRoute, Option<&'static str>) {
        let (base_route, pack) = self.classify_domain(canonical_host);
        if matches!(
            base_route,
            DnsUpstreamRoute::LocalPrivate | DnsUpstreamRoute::BypassLoopback
        ) {
            return (base_route, pack);
        }
        match mode {
            RoutingMode::Rule => (base_route, pack),
            RoutingMode::Global => (DnsUpstreamRoute::OverseasSecure, pack),
            RoutingMode::Direct => (DnsUpstreamRoute::ChinaDirect, pack),
        }
    }

    /// Resolve a domain or IP under an explicit [`RoutingMode`] (`Rule` / `Global` / `Direct`).
    #[inline(never)]
    pub fn resolve_for_mode(
        &self,
        raw_query: &str,
        mode: RoutingMode,
    ) -> Result<DnsResolveOutcome, GuardrailError> {
        let canonical = normalize_dns_host(raw_query)?;
        let mut st = self
            .state
            .write()
            .map_err(|_| GuardrailError::invalid_argument("dns", "dns engine lock poisoned"))?;
        st.total_queries = st.total_queries.saturating_add(1);

        if let Ok(ip) = canonical.parse::<IpAddr>() {
            let is_fake = matches!(ip, IpAddr::V4(v4) if st.fake_ip_pool.contains(v4));
            let r = if ip.is_loopback() {
                DnsUpstreamRoute::BypassLoopback
            } else {
                DnsUpstreamRoute::LocalPrivate
            };
            st.private_hits = st.private_hits.saturating_add(1);
            return Ok(DnsResolveOutcome::local_hit(
                raw_query,
                canonical,
                DnsResolutionSource::IpLiteral,
                r,
                ip,
                is_fake,
                0,
            ));
        }
        if is_mesh_domain(&canonical) {
            let Some(&ip) = st.private.mesh.get(&canonical) else {
                return Err(GuardrailError::not_found(&canonical));
            };
            st.private_hits = st.private_hits.saturating_add(1);
            return Ok(DnsResolveOutcome::local_hit(
                raw_query,
                canonical,
                DnsResolutionSource::MeshPrivate,
                DnsUpstreamRoute::LocalPrivate,
                ip,
                false,
                self.config.default_ttl_secs,
            ));
        }
        if let Some(&ip) = st.private.custom.get(&canonical) {
            st.private_hits = st.private_hits.saturating_add(1);
            return Ok(DnsResolveOutcome::local_hit(
                raw_query,
                canonical,
                DnsResolutionSource::CustomRecord,
                DnsUpstreamRoute::LocalPrivate,
                ip,
                false,
                self.config.default_ttl_secs,
            ));
        }
        if canonical == "localhost" || canonical.ends_with(".localhost") {
            st.private_hits = st.private_hits.saturating_add(1);
            return Ok(DnsResolveOutcome::local_hit(
                raw_query,
                canonical,
                DnsResolutionSource::Loopback,
                DnsUpstreamRoute::BypassLoopback,
                IpAddr::V4(Ipv4Addr::LOCALHOST),
                false,
                0,
            ));
        }

        if is_private_bypass_suffix(&canonical) || is_magic_flx_domain(&canonical) {
            return Err(GuardrailError::not_found(&canonical));
        }

        let (route, matched_pack) = self.classify_domain_for_mode(&canonical, mode);
        if let Some(cached) = st.cache.get_fresh(&canonical)
            && cached.route == route
        {
            st.cache_hits = st.cache_hits.saturating_add(1);
            return Ok(DnsResolveOutcome::new(
                raw_query,
                canonical,
                DnsResolutionSource::CacheHit,
                cached.route,
            )
            .with_ip(Some(cached.ip))
            .with_upstreams(self.upstreams_for_route(cached.route))
            .with_flags(false, true, cached.ttl_secs)
            .with_service_pack(cached.matched_service_pack));
        }

        st.cache_misses = st.cache_misses.saturating_add(1);
        match route {
            DnsUpstreamRoute::ChinaDirect => {
                st.china_direct_queries = st.china_direct_queries.saturating_add(1);
                Ok(DnsResolveOutcome::new(
                    raw_query,
                    canonical,
                    DnsResolutionSource::DirectUpstream,
                    DnsUpstreamRoute::ChinaDirect,
                )
                .with_upstreams(self.upstreams_for_route(DnsUpstreamRoute::ChinaDirect))
                .with_flags(false, false, self.config.default_ttl_secs)
                .with_service_pack(matched_pack.map(str::to_string)))
            }
            _ => {
                st.overseas_queries = st.overseas_queries.saturating_add(1);
                let (ip, source, fake_ip) = if self.config.fake_ip_enabled {
                    (
                        Some(IpAddr::V4(st.fake_ip_pool.allocate(&canonical))),
                        DnsResolutionSource::FakeIp,
                        true,
                    )
                } else {
                    (None, DnsResolutionSource::SecureUpstream, false)
                };
                Ok(DnsResolveOutcome::new(
                    raw_query,
                    canonical,
                    source,
                    DnsUpstreamRoute::OverseasSecure,
                )
                .with_ip(ip)
                .with_upstreams(self.upstreams_for_route(DnsUpstreamRoute::OverseasSecure))
                .with_flags(fake_ip, false, self.config.default_ttl_secs)
                .with_service_pack(matched_pack.map(str::to_string)))
            }
        }
    }

    /// Evict expired response cache entries and return the number evicted.
    pub fn purge_expired_cache(&self) -> u64 {
        self.state
            .write()
            .map(|mut st| st.cache.purge_expired())
            .unwrap_or(0)
    }

    /// Flush a single normalized domain entry from the bounded DNS response cache.
    pub fn flush_cache_domain(&self, domain: &str) -> Result<usize, GuardrailError> {
        let canonical = normalize_dns_host(domain)?;
        if let Ok(mut st) = self.state.write() {
            let removed = st.cache.remove_domain(&canonical);
            st.cache_flushes = st.cache_flushes.saturating_add(1);
            return Ok(removed);
        }
        Ok(0)
    }

    /// Flush all cached entries matching `suffix` or `*.<suffix>` (e.g. a circle's `.flx` suffix).
    pub fn flush_cache_suffix(&self, suffix: &str) -> usize {
        let canonical = suffix.trim().trim_matches('.').to_ascii_lowercase();
        if canonical.is_empty() {
            return 0;
        }
        if let Ok(mut st) = self.state.write() {
            let removed = st.cache.remove_suffix(&canonical);
            st.cache_flushes = st.cache_flushes.saturating_add(1);
            return removed;
        }
        0
    }

    /// Record blocked poisoned DNS answers in the engine counters.
    pub fn record_poison_blocked(&self, count: u64) {
        if count > 0
            && let Ok(mut st) = self.state.write()
        {
            st.poison_blocked = st.poison_blocked.saturating_add(count);
        }
    }

    /// Return the active upstream list for a given [`DnsUpstreamRoute`].
    pub fn effective_upstreams(&self, route: DnsUpstreamRoute) -> Vec<String> {
        self.upstreams_for_route(route)
    }

    /// Inspect an answer IP for poisoning/bogon/NAT64/Fake-IP anomalies without mutating
    /// upstream failover state.
    pub fn inspect_answer_ip(&self, ip: IpAddr, expect_public: bool) -> Option<DnsAnomalyKind> {
        self.watchdog.inspect_answer(ip, expect_public)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_dns_enforces_zero_leak_across_rule_global_and_direct_modes() {
        let dns = UnifiedDnsEngine::default();
        dns.register_mesh_peer("nas", IpAddr::V4(Ipv4Addr::new(100, 64, 0, 10)))
            .unwrap();

        // 1. Rule mode: domestic -> local DNS, overseas -> encrypted remote DNS + Fake-IP, mesh -> LocalPrivate.
        let cn_rule = dns
            .resolve_for_mode("www.baidu.com", RoutingMode::Rule)
            .unwrap();
        assert_eq!(cn_rule.upstream_route, DnsUpstreamRoute::ChinaDirect);
        assert!(!cn_rule.fake_ip);
        let os_rule = dns
            .resolve_for_mode("github.com", RoutingMode::Rule)
            .unwrap();
        assert_eq!(os_rule.upstream_route, DnsUpstreamRoute::OverseasSecure);
        assert!(os_rule.fake_ip);
        assert!(
            os_rule
                .upstream_servers
                .iter()
                .all(|s| s.starts_with("https://") || s.starts_with("tls://"))
        );

        // Seed ChinaDirect cache entry; Global mode MUST NOT serve stale ChinaDirect cache (zero DNS leak).
        dns.insert_cache(
            "www.baidu.com",
            IpAddr::V4(Ipv4Addr::new(110, 242, 68, 3)),
            DnsUpstreamRoute::ChinaDirect,
            60,
        )
        .unwrap();
        let cn_global = dns
            .resolve_for_mode("www.baidu.com", RoutingMode::Global)
            .unwrap();
        assert_eq!(cn_global.upstream_route, DnsUpstreamRoute::OverseasSecure);
        assert!(!cn_global.cache_hit);
        assert!(cn_global.fake_ip);

        // Private Mesh & loopback stay strictly local in all three modes.
        for mode in [RoutingMode::Rule, RoutingMode::Global, RoutingMode::Direct] {
            let mesh = dns.resolve_for_mode("nas.flx.mesh", mode).unwrap();
            assert_eq!(mesh.upstream_route, DnsUpstreamRoute::LocalPrivate);
            assert!(!mesh.fake_ip);
            let lb = dns.resolve_for_mode("localhost", mode).unwrap();
            assert_eq!(lb.upstream_route, DnsUpstreamRoute::BypassLoopback);
        }

        // Direct mode: even overseas domains use local direct DNS with zero Fake-IP hijack.
        let os_direct = dns
            .resolve_for_mode("github.com", RoutingMode::Direct)
            .unwrap();
        assert_eq!(os_direct.upstream_route, DnsUpstreamRoute::ChinaDirect);
        assert!(!os_direct.fake_ip);

        // Anti-poisoning: overseas cache rejects private/Fake-IP answers and increments counter.
        assert!(
            dns.insert_cache(
                "github.com",
                IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)),
                DnsUpstreamRoute::OverseasSecure,
                60,
            )
            .is_err()
        );
        assert!(dns.stats().poison_blocked >= 1);

        // Private `.flx` MagicDNS MUST NEVER leak to overseas DNS or allocate a Fake-IP.
        let fake_before = dns.stats().fake_ip_entries;
        for mode in [RoutingMode::Rule, RoutingMode::Global, RoutingMode::Direct] {
            assert_eq!(
                dns.classify_domain_for_mode("db.work.flx", mode),
                (DnsUpstreamRoute::LocalPrivate, None)
            );
            assert!(dns.resolve_for_mode("db.work.flx", mode).is_err());
        }
        assert!(dns.allocate_fake_ip("db.work.flx").is_err());
        assert_eq!(dns.stats().fake_ip_entries, fake_before);
    }
}
