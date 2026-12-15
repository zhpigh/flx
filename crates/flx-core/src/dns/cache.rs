//! Bounded-LRU DNS response cache and host/private-suffix normalization helpers.

use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;
use std::time::{Duration, Instant};

use crate::dns::types::{DnsUpstreamRoute, MESH_DNS_SUFFIX};
use crate::future::contains_forbidden_host_char;
use crate::safety::GuardrailError;

pub(crate) const MAX_PRIVATE_RECORDS: usize = 4_096;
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
    entries: HashMap<String, CachedDnsEntry>,
    lru: BTreeMap<u64, String>,
}

impl DnsResponseCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            tick: 0,
            entries: HashMap::new(),
            lru: BTreeMap::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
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

    pub fn clear(&mut self) -> usize {
        let n = self.entries.len();
        self.entries.clear();
        self.lru.clear();
        n
    }
}

pub(crate) fn normalize_dns_host(raw: &str) -> Result<String, GuardrailError> {
    let trimmed = raw.trim().trim_end_matches('.');
    if trimmed.is_empty() || trimmed.len() > 253 || contains_forbidden_host_char(trimmed) {
        return Err(GuardrailError::invalid_argument(
            "domain",
            "empty, overlong, or malformed DNS host",
        ));
    }
    Ok(trimmed.to_ascii_lowercase())
}

pub(crate) fn normalize_mesh_name(peer_name: &str) -> Result<String, GuardrailError> {
    let base = normalize_dns_host(peer_name)?;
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
        Ok(format!("{base}{MESH_DNS_SUFFIX}"))
    }
}

pub(crate) fn is_mesh_domain(canonical_host: &str) -> bool {
    canonical_host.ends_with(MESH_DNS_SUFFIX) && canonical_host.len() > MESH_DNS_SUFFIX.len()
}

pub(crate) fn is_private_bypass_suffix(canonical_host: &str) -> bool {
    PRIVATE_BYPASS_SUFFIXES
        .iter()
        .any(|sfx| canonical_host.ends_with(sfx))
}

pub(crate) fn is_loopback_or_private_domain(canonical_host: &str) -> bool {
    canonical_host == "localhost"
        || canonical_host.ends_with(".localhost")
        || is_private_bypass_suffix(canonical_host)
}

pub(crate) fn insert_bounded(
    map: &mut HashMap<String, IpAddr>,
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
