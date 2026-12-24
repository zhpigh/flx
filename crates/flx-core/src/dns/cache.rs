//! Bounded-LRU DNS response cache and host/private-suffix normalization helpers.

use crate::VecMap;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use crate::dns::FakeIpPool;
use crate::dns::types::{DnsEngineStats, DnsUpstreamRoute, MESH_DNS_SUFFIX, UnifiedDnsConfig};
use crate::future::contains_forbidden_host_char;
use crate::safety::GuardrailError;

pub(crate) const MAX_PRIVATE_RECORDS: usize = 4_096;
const PRIVATE_BYPASS_APEXES: &[&str] = &["local", "lan", "home.arpa", "internal"];
const PRIVATE_BYPASS_SUFFIXES: &[&str] = &[".local", ".lan", ".home.arpa", ".internal"];

#[derive(Debug, Clone)]
pub(crate) struct CachedDnsEntry {
    pub ip: IpAddr,
    pub route: DnsUpstreamRoute,
    pub matched_service_pack: Option<String>,
    pub ttl_secs: u64,
    expires_at: Instant,
    tick: u64,
}

/// Bounded-capacity TTL-aware LRU DNS response cache.
#[derive(Debug)]
pub(crate) struct DnsResponseCache {
    capacity: usize,
    tick: u64,
    expired_evicted: u64,
    entries: VecMap<String, CachedDnsEntry>,
    lru: VecMap<u64, String>,
}

impl DnsResponseCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            tick: 0,
            expired_evicted: 0,
            entries: VecMap::new(),
            lru: VecMap::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub const fn expired_evicted(&self) -> u64 {
        self.expired_evicted
    }

    pub fn insert(
        &mut self,
        canonical: String,
        ip: IpAddr,
        route: DnsUpstreamRoute,
        matched_service_pack: Option<String>,
        ttl_secs: u64,
    ) {
        let ttl = ttl_secs.max(1);
        if let Some(old) = self.entries.remove(&canonical) {
            self.lru.remove(&old.tick);
        }
        while self.entries.len() >= self.capacity {
            if let Some((_, oldest)) = self.lru.pop_first() {
                self.entries.remove(&oldest);
            } else {
                break;
            }
        }
        self.tick = self.tick.saturating_add(1);
        let tick = self.tick;
        self.entries.insert(
            canonical.clone(),
            CachedDnsEntry {
                ip,
                route,
                matched_service_pack,
                ttl_secs: ttl,
                expires_at: Instant::now() + Duration::from_secs(ttl),
                tick,
            },
        );
        self.lru.insert(tick, canonical);
    }

    pub fn get_fresh(&mut self, canonical: &str) -> Option<CachedDnsEntry> {
        let now = Instant::now();
        let entry = self.entries.get(canonical)?.clone();
        if now >= entry.expires_at {
            if let Some(expired) = self.entries.remove(canonical) {
                self.lru.remove(&expired.tick);
                self.expired_evicted = self.expired_evicted.saturating_add(1);
            }
            return None;
        }
        self.lru.remove(&entry.tick);
        self.tick = self.tick.saturating_add(1);
        let new_tick = self.tick;
        if let Some(slot) = self.entries.get_mut(canonical) {
            slot.tick = new_tick;
        }
        self.lru.insert(new_tick, canonical.to_string());
        Some(entry)
    }

    pub fn purge_expired(&mut self) -> u64 {
        let now = Instant::now();
        let expired: Vec<String> = self
            .entries
            .iter()
            .filter(|(_, e)| now >= e.expires_at)
            .map(|(k, _)| k.clone())
            .collect();
        let mut count = 0u64;
        for key in expired {
            if let Some(entry) = self.entries.remove(&key) {
                self.lru.remove(&entry.tick);
                count = count.saturating_add(1);
            }
        }
        self.expired_evicted = self.expired_evicted.saturating_add(count);
        count
    }

    pub fn remove_domain(&mut self, canonical: &str) -> usize {
        if let Some(old) = self.entries.remove(canonical) {
            self.lru.remove(&old.tick);
            1
        } else {
            0
        }
    }

    pub fn remove_suffix(&mut self, suffix: &str) -> usize {
        let dot_suffix = format!(".{suffix}");
        let matched: Vec<String> = self
            .entries
            .iter()
            .filter(|(k, _)| k.as_str() == suffix || k.ends_with(&dot_suffix))
            .map(|(k, _)| k.clone())
            .collect();
        let mut removed = 0usize;
        for key in matched {
            if let Some(old) = self.entries.remove(&key) {
                self.lru.remove(&old.tick);
                removed += 1;
            }
        }
        removed
    }

    pub fn clear(&mut self) -> usize {
        let n = self.entries.len();
        self.entries.clear();
        self.lru.clear();
        n
    }
}

/// Strictly validate and normalize a DNS host or IP literal (P1-2 / L-011).
///
/// 1. Rejects empty input and ANY ASCII/Unicode control or whitespace characters BEFORE trimming.
/// 2. Accepts valid IPv4/IPv6 literals verbatim (lowercased).
/// 3. For hostnames, allows at most one trailing FQDN dot and enforces strict RFC-1035/1123
///    label syntax: total len `1..=253`, each label `1..=63` bytes of `[a-zA-Z0-9-]`, no leading
///    or trailing `-`, and no empty labels (rejects leading `.`, `..`, `/`, `?`, `#`, `@`, `:`).
pub fn normalize_dns_host(raw: &str) -> Result<String, GuardrailError> {
    if raw.is_empty() || contains_forbidden_host_char(raw) {
        return Err(GuardrailError::invalid_argument(
            "domain",
            "empty or contains forbidden control/whitespace characters",
        ));
    }
    if raw.parse::<IpAddr>().is_ok() {
        return Ok(raw.to_ascii_lowercase());
    }
    let host = raw.strip_suffix('.').unwrap_or(raw);
    if host.is_empty() || host.len() > 253 {
        return Err(GuardrailError::invalid_argument(
            "domain",
            "DNS domain length must be 1..=253 bytes",
        ));
    }
    for label in host.split('.') {
        if label.is_empty() || label.len() > 63 {
            return Err(GuardrailError::invalid_argument(
                "domain",
                "DNS label must be 1..=63 bytes with no empty labels",
            ));
        }
        let bytes = label.as_bytes();
        if bytes[0] == b'-'
            || bytes[bytes.len() - 1] == b'-'
            || !bytes
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || *b == b'-')
        {
            return Err(GuardrailError::invalid_argument(
                "domain",
                "DNS label must contain only [a-z0-9-] and not start/end with '-'",
            ));
        }
    }
    Ok(host.to_ascii_lowercase())
}

pub(crate) fn normalize_mesh_name(peer_name: &str) -> Result<String, GuardrailError> {
    let base = normalize_dns_host(peer_name)?;
    if base.parse::<IpAddr>().is_ok() || base == "flx.mesh" {
        return Err(GuardrailError::invalid_argument(
            "mesh_peer",
            "mesh peer name must be a non-empty hostname label under .flx.mesh",
        ));
    }
    if base.ends_with(MESH_DNS_SUFFIX) {
        let label = base.trim_end_matches(MESH_DNS_SUFFIX);
        if label.is_empty() {
            return Err(GuardrailError::invalid_argument(
                "mesh_peer",
                "empty mesh peer hostname label",
            ));
        }
        Ok(base)
    } else {
        let full = format!("{base}{MESH_DNS_SUFFIX}");
        normalize_dns_host(&full)
    }
}

pub(crate) fn is_mesh_domain(canonical_host: &str) -> bool {
    canonical_host == "flx.mesh" || canonical_host.ends_with(MESH_DNS_SUFFIX)
}

/// Returns `true` for private circle MagicDNS domains (`flx` or `*.flx`), which MUST stay
/// strictly local and NEVER leak to public upstreams or get hijacked into Fake-IP.
pub fn is_magic_flx_domain(canonical_host: &str) -> bool {
    canonical_host == "flx" || canonical_host.ends_with(".flx")
}

pub(crate) fn is_private_bypass_suffix(canonical_host: &str) -> bool {
    PRIVATE_BYPASS_APEXES.contains(&canonical_host)
        || PRIVATE_BYPASS_SUFFIXES
            .iter()
            .any(|sfx| canonical_host.ends_with(sfx))
}

pub(crate) fn is_loopback_or_private_domain(canonical_host: &str) -> bool {
    canonical_host == "localhost"
        || canonical_host.ends_with(".localhost")
        || is_private_bypass_suffix(canonical_host)
}

pub(crate) fn insert_bounded(
    map: &mut VecMap<String, IpAddr>,
    key: String,
    ip: IpAddr,
    field: &'static str,
) -> Result<(), GuardrailError> {
    if !map.contains_key(&key) && map.len() >= MAX_PRIVATE_RECORDS {
        return Err(GuardrailError::invalid_argument(
            field,
            "private DNS record table reached maximum capacity",
        ));
    }
    map.insert(key, ip);
    Ok(())
}

/// Bounded private Mesh (`*.flx.mesh`) + custom intranet record store with stale-peer pruning.
#[derive(Debug, Default)]
pub(crate) struct PrivateDnsTable {
    pub mesh: VecMap<String, IpAddr>,
    synced_mesh_keys: Vec<String>,
    pub custom: VecMap<String, IpAddr>,
}

impl PrivateDnsTable {
    pub fn register_mesh(&mut self, peer_name: &str, ip: IpAddr) -> Result<String, GuardrailError> {
        let normalized = normalize_mesh_name(peer_name)?;
        insert_bounded(&mut self.mesh, normalized.clone(), ip, "mesh_records")?;
        Ok(normalized)
    }

    pub fn remove_mesh(&mut self, peer_name: &str) -> bool {
        let Ok(key) = normalize_mesh_name(peer_name) else {
            return false;
        };
        if let Ok(idx) = self.synced_mesh_keys.binary_search(&key) {
            self.synced_mesh_keys.remove(idx);
        }
        self.mesh.remove(&key).is_some()
    }

    pub fn sync_mesh_peers(&mut self, peers: &[(String, IpAddr)]) {
        let mut next_keys = Vec::with_capacity(peers.len());
        let mut entries = Vec::with_capacity(peers.len());
        for (name, ip) in peers {
            if let Ok(key) = normalize_mesh_name(name) {
                next_keys.push(key.clone());
                entries.push((key, *ip));
            }
        }
        crate::compact_sort(&mut next_keys);
        next_keys.dedup();
        for old in &self.synced_mesh_keys {
            if next_keys.binary_search(old).is_err() {
                self.mesh.remove(old);
            }
        }
        for (key, ip) in entries {
            let _ = insert_bounded(&mut self.mesh, key, ip, "mesh_records");
        }
        self.synced_mesh_keys = next_keys;
    }

    pub fn set_custom(&mut self, domain: &str, ip: IpAddr) -> Result<String, GuardrailError> {
        let normalized = normalize_dns_host(domain)?;
        if normalized.parse::<IpAddr>().is_ok() {
            return Err(GuardrailError::invalid_argument(
                "domain",
                "custom DNS record key must be a domain name, not an IP literal",
            ));
        }
        insert_bounded(&mut self.custom, normalized.clone(), ip, "custom_records")?;
        Ok(normalized)
    }

    pub fn remove_custom(&mut self, domain: &str) -> bool {
        normalize_dns_host(domain)
            .ok()
            .and_then(|k| self.custom.remove(&k))
            .is_some()
    }
}

#[derive(Debug)]
pub(crate) struct DnsEngineState {
    pub(crate) fake_ip_pool: FakeIpPool,
    pub(crate) private: PrivateDnsTable,
    pub(crate) cache: DnsResponseCache,
    pub(crate) cache_hits: u64,
    pub(crate) cache_misses: u64,
    pub(crate) cache_flushes: u64,
    pub(crate) poison_blocked: u64,
    pub(crate) private_hits: u64,
    pub(crate) china_direct_queries: u64,
    pub(crate) overseas_queries: u64,
    pub(crate) total_queries: u64,
}

impl DnsEngineState {
    pub(crate) fn new(cfg: &UnifiedDnsConfig) -> Self {
        Self {
            fake_ip_pool: FakeIpPool::with_capacity(
                cfg.fake_ip_base,
                cfg.fake_ip_prefix,
                cfg.fake_ip_capacity,
            ),
            private: PrivateDnsTable::default(),
            cache: DnsResponseCache::new(cfg.cache_capacity),
            cache_hits: 0,
            cache_misses: 0,
            cache_flushes: 0,
            poison_blocked: 0,
            private_hits: 0,
            china_direct_queries: 0,
            overseas_queries: 0,
            total_queries: 0,
        }
    }

    pub(crate) fn to_stats(&self, cfg: &UnifiedDnsConfig) -> DnsEngineStats {
        DnsEngineStats {
            fake_ip_cidr: self.fake_ip_pool.cidr_string(),
            fake_ip_entries: self.fake_ip_pool.len(),
            fake_ip_capacity: self.fake_ip_pool.capacity(),
            fake_ip_evictions: self.fake_ip_pool.eviction_count(),
            mesh_records_count: self.private.mesh.len(),
            custom_records_count: self.private.custom.len(),
            cache_entries: self.cache.len(),
            cache_capacity: cfg.cache_capacity,
            cache_hits: self.cache_hits,
            cache_misses: self.cache_misses,
            cache_flushes: self.cache_flushes,
            cache_expired_evicted: self.cache.expired_evicted(),
            poison_blocked: self.poison_blocked,
            private_hits: self.private_hits,
            china_direct_queries: self.china_direct_queries,
            overseas_queries: self.overseas_queries,
            total_queries: self.total_queries,
        }
    }
}
