//! Single-kernel anti-leak `UnifiedDnsEngine` resolving:
//! 1. Private Mesh (`*.flx.mesh`) & user custom intranet records (`custom_records`) with zero
//!    Fake-IP hijacking (solves `tailscale#1543` DNS conflict & intranet breakage).
//! 2. Bounded-LRU Fake-IP allocation (`198.18.0.0/15`, default cap 4,096) with reverse lookup
//!    so `MixedInbound` restores the real domain before evaluating fine-grained routing rules.
//! 3. Domestic (`china_direct`) vs overseas anti-pollution DNS split with loopback/private
//!    bypass and `network.recover` cache flush that preserves private & Fake-IP mappings.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::RwLock;

use crate::dns::FakeIpPool;
use crate::dns::cache::{
    DnsResponseCache, PrivateDnsTable, is_loopback_or_private_domain, is_mesh_domain,
    is_private_bypass_suffix, normalize_dns_host,
};
use crate::dns::types::{
    DnsEngineStats, DnsResolutionSource, DnsResolveOutcome, DnsUpstreamRoute, UnifiedDnsConfig,
};
use crate::routing::service_packs::{all_service_packs, compile_service_pack_trie};
use crate::routing::trie::DomainSuffixTrie;
use crate::safety::GuardrailError;

#[derive(Debug)]
struct DnsEngineState {
    fake_ip_pool: FakeIpPool,
    private: PrivateDnsTable,
    cache: DnsResponseCache,
    cache_hits: u64,
    cache_misses: u64,
    cache_flushes: u64,
    private_hits: u64,
    china_direct_queries: u64,
    overseas_queries: u64,
    total_queries: u64,
}

/// Thread-safe single-kernel unified anti-leak DNS & Fake-IP engine.
#[derive(Debug)]
pub struct UnifiedDnsEngine {
    config: UnifiedDnsConfig,
    china_trie: DomainSuffixTrie,
    sensitive_trie: DomainSuffixTrie,
    overseas_packs: Vec<(&'static str, DomainSuffixTrie)>,
    state: RwLock<DnsEngineState>,
}

impl Default for UnifiedDnsEngine {
    fn default() -> Self {
        Self::new(UnifiedDnsConfig::default())
    }
}

impl UnifiedDnsEngine {
    pub fn new(config: UnifiedDnsConfig) -> Self {
        let china_trie = compile_service_pack_trie("china_direct").unwrap_or_default();
        let sensitive_trie = compile_service_pack_trie("sensitive_direct").unwrap_or_default();
        let mut overseas_packs = Vec::new();
        for pack in all_service_packs() {
            if pack.category != "direct"
                && let Some(trie) = compile_service_pack_trie(pack.id)
            {
                overseas_packs.push((pack.id, trie));
            }
        }
        let fake_ip_pool = FakeIpPool::with_capacity(
            config.fake_ip_base,
            config.fake_ip_prefix,
            config.fake_ip_capacity,
        );
        let cache = DnsResponseCache::new(config.cache_capacity);
        Self {
            config,
            china_trie,
            sensitive_trie,
            overseas_packs,
            state: RwLock::new(DnsEngineState {
                fake_ip_pool,
                private: PrivateDnsTable::default(),
                cache,
                cache_hits: 0,
                cache_misses: 0,
                cache_flushes: 0,
                private_hits: 0,
                china_direct_queries: 0,
                overseas_queries: 0,
                total_queries: 0,
            }),
        }
    }

    pub fn config(&self) -> &UnifiedDnsConfig {
        &self.config
    }

    /// Register or update a private Mesh peer record under `*.flx.mesh` (zero Fake-IP hijack).
    pub fn register_mesh_peer(
        &self,
        peer_name: &str,
        ip: IpAddr,
    ) -> Result<String, GuardrailError> {
        let mut st = self
            .state
            .write()
            .map_err(|_| GuardrailError::invalid_argument("dns", "dns engine lock poisoned"))?;
        st.private.register_mesh(peer_name, ip)
    }

    pub fn remove_mesh_peer(&self, peer_name: &str) -> bool {
        self.state
            .write()
            .ok()
            .is_some_and(|mut st| st.private.remove_mesh(peer_name))
    }

    /// Reconcile Mesh-engine-owned `*.flx.mesh` records, pruning removed/revoked peers (P2-3)
    /// while preserving explicitly manually registered `register_mesh_peer` entries.
    pub fn sync_mesh_peers(&self, peers: &[(String, IpAddr)]) {
        if let Ok(mut st) = self.state.write() {
            st.private.sync_mesh_peers(peers);
        }
    }

    /// Register or update a user custom intranet record (e.g. `nas.home.internal -> 10.0.0.5`).
    pub fn set_custom_record(&self, domain: &str, ip: IpAddr) -> Result<String, GuardrailError> {
        let mut st = self
            .state
            .write()
            .map_err(|_| GuardrailError::invalid_argument("dns", "dns engine lock poisoned"))?;
        st.private.set_custom(domain, ip)
    }

    pub fn remove_custom_record(&self, domain: &str) -> bool {
        self.state
            .write()
            .ok()
            .is_some_and(|mut st| st.private.remove_custom(domain))
    }

    /// Look up a private Mesh or custom intranet record without triggering Fake-IP allocation.
    pub fn lookup_private_record(&self, domain: &str) -> Option<(IpAddr, DnsResolutionSource)> {
        let normalized = normalize_dns_host(domain).ok()?;
        let st = self.state.read().ok()?;
        if let Some(&ip) = st.private.mesh.get(&normalized) {
            return Some((ip, DnsResolutionSource::MeshPrivate));
        }
        st.private
            .custom
            .get(&normalized)
            .map(|&ip| (ip, DnsResolutionSource::CustomRecord))
    }

    /// Insert a resolved upstream answer into the bounded-LRU response cache.
    pub fn insert_cache(
        &self,
        domain: &str,
        ip: IpAddr,
        route: DnsUpstreamRoute,
        ttl_secs: u64,
    ) -> Result<(), GuardrailError> {
        let normalized = normalize_dns_host(domain)?;
        let (_, pack) = self.classify_domain(&normalized);
        if let Ok(mut st) = self.state.write() {
            st.cache
                .insert(normalized, ip, route, pack.map(str::to_string), ttl_secs);
        }
        Ok(())
    }

    /// Flush ONLY the DNS response cache (invoked by `network.recover`), preserving all private
    /// `*.flx.mesh` records, custom intranet records, and active Fake-IP mappings.
    pub fn flush_cache(&self) -> usize {
        if let Ok(mut st) = self.state.write() {
            let count = st.cache.clear();
            st.cache_flushes = st.cache_flushes.saturating_add(1);
            return count;
        }
        0
    }

    /// Reverse-lookup a Fake-IP (`198.18.0.0/15`) back to its real domain and refresh LRU recency.
    pub fn reverse_lookup_fake_ip(&self, ip: Ipv4Addr) -> Option<String> {
        let mut st = self.state.write().ok()?;
        if !st.fake_ip_pool.contains(ip) || st.fake_ip_pool.is_reserved(ip) {
            return None;
        }
        st.fake_ip_pool.lookup_domain_touch(ip)
    }

    /// Explicitly allocate a bounded-LRU Fake-IP for a public domain (refuses private/Mesh/sensitive domains).
    pub fn allocate_fake_ip(&self, domain: &str) -> Result<Ipv4Addr, GuardrailError> {
        let canonical = normalize_dns_host(domain)?;
        if canonical.parse::<IpAddr>().is_ok()
            || is_mesh_domain(&canonical)
            || is_loopback_or_private_domain(&canonical)
            || self.sensitive_trie.matches(&canonical)
        {
            return Err(GuardrailError::invalid_argument(
                "domain",
                "private/mesh/loopback/sensitive/IP cannot be hijacked into Fake-IP pool",
            ));
        }
        let mut st = self
            .state
            .write()
            .map_err(|_| GuardrailError::invalid_argument("dns", "dns engine lock poisoned"))?;
        if st.private.custom.contains_key(&canonical) || st.private.mesh.contains_key(&canonical) {
            return Err(GuardrailError::invalid_argument(
                "domain",
                "custom/mesh domain cannot be hijacked into Fake-IP pool",
            ));
        }
        Ok(st.fake_ip_pool.allocate(&canonical))
    }

    /// Classify a canonical domain into `LocalPrivate` / `BypassLoopback` / `ChinaDirect` / `OverseasSecure`.
    pub fn classify_domain(
        &self,
        canonical_host: &str,
    ) -> (DnsUpstreamRoute, Option<&'static str>) {
        if is_mesh_domain(canonical_host) {
            return (DnsUpstreamRoute::LocalPrivate, None);
        }
        if is_loopback_or_private_domain(canonical_host) {
            return (DnsUpstreamRoute::BypassLoopback, None);
        }
        if self.sensitive_trie.matches(canonical_host) {
            return (DnsUpstreamRoute::ChinaDirect, Some("sensitive_direct"));
        }
        if self.china_trie.matches(canonical_host) {
            return (DnsUpstreamRoute::ChinaDirect, Some("china_direct"));
        }
        for (pack_id, trie) in &self.overseas_packs {
            if trie.matches(canonical_host) {
                return (DnsUpstreamRoute::OverseasSecure, Some(*pack_id));
            }
        }
        (DnsUpstreamRoute::OverseasSecure, None)
    }

    /// Resolve a domain or IP using the single-kernel anti-leak policy.
    pub fn resolve(&self, raw_query: &str) -> Result<DnsResolveOutcome, GuardrailError> {
        let canonical = normalize_dns_host(raw_query)?;
        let mut st = self
            .state
            .write()
            .map_err(|_| GuardrailError::invalid_argument("dns", "dns engine lock poisoned"))?;
        st.total_queries = st.total_queries.saturating_add(1);

        if let Ok(ip) = canonical.parse::<IpAddr>() {
            let is_fake = matches!(ip, IpAddr::V4(v4) if st.fake_ip_pool.contains(v4));
            let route = if ip.is_loopback() {
                DnsUpstreamRoute::BypassLoopback
            } else {
                DnsUpstreamRoute::LocalPrivate
            };
            st.private_hits = st.private_hits.saturating_add(1);
            return Ok(DnsResolveOutcome::new(
                raw_query,
                canonical,
                DnsResolutionSource::IpLiteral,
                route,
            )
            .with_ip(Some(ip))
            .with_flags(is_fake, false, 0));
        }

        if is_mesh_domain(&canonical) {
            let Some(&ip) = st.private.mesh.get(&canonical) else {
                return Err(GuardrailError::not_found(&canonical));
            };
            st.private_hits = st.private_hits.saturating_add(1);
            return Ok(DnsResolveOutcome::new(
                raw_query,
                canonical,
                DnsResolutionSource::MeshPrivate,
                DnsUpstreamRoute::LocalPrivate,
            )
            .with_ip(Some(ip))
            .with_flags(false, false, self.config.default_ttl_secs));
        }

        if let Some(&ip) = st.private.custom.get(&canonical) {
            st.private_hits = st.private_hits.saturating_add(1);
            return Ok(DnsResolveOutcome::new(
                raw_query,
                canonical,
                DnsResolutionSource::CustomRecord,
                DnsUpstreamRoute::LocalPrivate,
            )
            .with_ip(Some(ip))
            .with_flags(false, false, self.config.default_ttl_secs));
        }

        if canonical == "localhost" || canonical.ends_with(".localhost") {
            st.private_hits = st.private_hits.saturating_add(1);
            return Ok(DnsResolveOutcome::new(
                raw_query,
                canonical,
                DnsResolutionSource::Loopback,
                DnsUpstreamRoute::BypassLoopback,
            )
            .with_ip(Some(IpAddr::V4(Ipv4Addr::LOCALHOST))));
        }

        if is_private_bypass_suffix(&canonical) {
            return Err(GuardrailError::not_found(&canonical));
        }

        if let Some(cached) = st.cache.get_fresh(&canonical) {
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
        let (route, matched_pack) = self.classify_domain(&canonical);
        match route {
            DnsUpstreamRoute::ChinaDirect => {
                st.china_direct_queries = st.china_direct_queries.saturating_add(1);
                Ok(DnsResolveOutcome::new(
                    raw_query,
                    canonical,
                    DnsResolutionSource::DirectUpstream,
                    DnsUpstreamRoute::ChinaDirect,
                )
                .with_upstreams(self.config.china_upstreams.clone())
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
                .with_upstreams(self.config.overseas_upstreams.clone())
                .with_flags(fake_ip, false, self.config.default_ttl_secs)
                .with_service_pack(matched_pack.map(str::to_string)))
            }
        }
    }

    /// Return a read-only snapshot of engine counters and pool capacities.
    pub fn stats(&self) -> DnsEngineStats {
        let Ok(st) = self.state.read() else {
            return DnsEngineStats::empty(&self.config);
        };
        DnsEngineStats {
            fake_ip_cidr: st.fake_ip_pool.cidr_string(),
            fake_ip_entries: st.fake_ip_pool.len(),
            fake_ip_capacity: st.fake_ip_pool.capacity(),
            fake_ip_evictions: st.fake_ip_pool.eviction_count(),
            mesh_records_count: st.private.mesh.len(),
            custom_records_count: st.private.custom.len(),
            cache_entries: st.cache.len(),
            cache_capacity: self.config.cache_capacity,
            cache_hits: st.cache_hits,
            cache_misses: st.cache_misses,
            cache_flushes: st.cache_flushes,
            private_hits: st.private_hits,
            china_direct_queries: st.china_direct_queries,
            overseas_queries: st.overseas_queries,
            total_queries: st.total_queries,
        }
    }

    fn upstreams_for_route(&self, route: DnsUpstreamRoute) -> Vec<String> {
        match route {
            DnsUpstreamRoute::ChinaDirect => self.config.china_upstreams.clone(),
            DnsUpstreamRoute::OverseasSecure => self.config.overseas_upstreams.clone(),
            DnsUpstreamRoute::LocalPrivate | DnsUpstreamRoute::BypassLoopback => Vec::new(),
        }
    }
}
