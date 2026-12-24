mod cache;
pub mod engine;
pub mod sniffer;
mod split;
pub mod types;
pub mod watchdog;

use crate::VecMap;
use std::net::Ipv4Addr;

pub use cache::{is_magic_flx_domain, normalize_dns_host};
pub use engine::UnifiedDnsEngine;
pub use types::{
    DEFAULT_DNS_CACHE_CAPACITY, DEFAULT_DNS_TTL_SECS, DEFAULT_FAKE_IP_BASE,
    DEFAULT_FAKE_IP_CAPACITY, DEFAULT_FAKE_IP_PREFIX, DnsEngineStats, DnsResolutionSource,
    DnsResolveOutcome, DnsUpstreamRoute, MESH_DNS_SUFFIX, UnifiedDnsConfig,
};
pub use watchdog::{
    DEFAULT_DNS_FAILURE_THRESHOLD, DEFAULT_DNS_FALLBACK_COOLDOWN, DEFAULT_DNS_RECOVERY_PROBES,
    DnsAnomalyKind, DnsHealthSnapshot, DnsHealthState, DnsHealthWatchdog, DnsWatchdogConfig,
};

/// Reserved fixed offsets inside the Fake-IP CIDR pool (default `198.18.0.0/15`).
pub const OFFSET_TUN: u32 = 1;
pub const OFFSET_DNS: u32 = 2;
pub const OFFSET_LOCAL_PROXY: u32 = 3;
pub const OFFSET_REJECT: u32 = 4;
const FIRST_DYNAMIC_OFFSET: u32 = 5;

/// Deterministic bounded-LRU Fake-IP address pool (`198.18.0.0/15` default, 4,096 LRU cap)
/// with reserved control offsets (`+1..=+4`) and bidirectional `domain <-> Ipv4Addr` lookup.
#[derive(Debug, Clone)]
pub struct FakeIpPool {
    base: u32,
    prefix: u8,
    size: u32,
    max_entries: usize,
    next_offset: u32,
    access_tick: u64,
    evictions: u64,
    domain_to_entry: VecMap<String, (Ipv4Addr, u64)>,
    ip_to_domain: VecMap<Ipv4Addr, String>,
    lru_order: VecMap<u64, String>,
}

impl Default for FakeIpPool {
    fn default() -> Self {
        Self::with_capacity(
            DEFAULT_FAKE_IP_BASE,
            DEFAULT_FAKE_IP_PREFIX,
            DEFAULT_FAKE_IP_CAPACITY,
        )
    }
}

impl FakeIpPool {
    /// Create a Fake-IP pool from a base IPv4 address and CIDR prefix (`15..=28`) with default cap.
    pub fn new(base_ip: Ipv4Addr, prefix: u8) -> Self {
        Self::with_capacity(base_ip, prefix, DEFAULT_FAKE_IP_CAPACITY)
    }

    /// Create a Fake-IP pool with an explicit bounded LRU entry capacity.
    pub fn with_capacity(base_ip: Ipv4Addr, prefix: u8, max_entries: usize) -> Self {
        let clamped_prefix = prefix.clamp(15, 28);
        let mask = !0u32 << (32 - clamped_prefix);
        let base = u32::from(base_ip) & mask;
        let size = 1u32 << (32 - clamped_prefix);
        let max_dynamic = size.saturating_sub(FIRST_DYNAMIC_OFFSET + 1).max(1) as usize;
        let capped = max_entries.clamp(1, max_dynamic);
        Self {
            base,
            prefix: clamped_prefix,
            size,
            max_entries: capped,
            next_offset: FIRST_DYNAMIC_OFFSET,
            access_tick: 0,
            evictions: 0,
            domain_to_entry: VecMap::new(),
            ip_to_domain: VecMap::new(),
            lru_order: VecMap::new(),
        }
    }

    pub const fn tun_ip(&self) -> Ipv4Addr {
        Ipv4Addr::from_bits(self.base + OFFSET_TUN)
    }

    pub const fn dns_ip(&self) -> Ipv4Addr {
        Ipv4Addr::from_bits(self.base + OFFSET_DNS)
    }

    pub const fn local_proxy_ip(&self) -> Ipv4Addr {
        Ipv4Addr::from_bits(self.base + OFFSET_LOCAL_PROXY)
    }

    pub const fn reject_ip(&self) -> Ipv4Addr {
        Ipv4Addr::from_bits(self.base + OFFSET_REJECT)
    }

    pub fn cidr_string(&self) -> String {
        format!("{}/{}", Ipv4Addr::from_bits(self.base), self.prefix)
    }

    /// Check whether an IP falls within this Fake-IP CIDR pool.
    pub const fn contains(&self, ip: Ipv4Addr) -> bool {
        let raw = ip.to_bits();
        raw >= self.base && raw < self.base.saturating_add(self.size)
    }

    /// Check whether an IP is one of the 4 reserved infrastructure offsets (`+1..=+4`).
    pub const fn is_reserved(&self, ip: Ipv4Addr) -> bool {
        let raw = ip.to_bits();
        raw >= self.base + OFFSET_TUN && raw <= self.base + OFFSET_REJECT
    }

    pub fn len(&self) -> usize {
        self.domain_to_entry.len()
    }

    pub fn is_empty(&self) -> bool {
        self.domain_to_entry.is_empty()
    }

    pub const fn capacity(&self) -> usize {
        self.max_entries
    }

    pub const fn eviction_count(&self) -> u64 {
        self.evictions
    }

    /// Allocate or return the existing Fake-IP for a domain (never assigns `+1..=+4` or broadcast).
    /// Enforces strict bounded LRU capacity (`<= max_entries`), reclaiming the least-recently-used IP.
    pub fn allocate(&mut self, domain: &str) -> Ipv4Addr {
        let normalized = domain.trim().trim_matches('.').to_ascii_lowercase();
        if let Some(&(existing_ip, old_tick)) = self.domain_to_entry.get(&normalized) {
            self.touch_domain(&normalized, existing_ip, old_tick);
            return existing_ip;
        }

        let ip = if self.domain_to_entry.len() >= self.max_entries {
            self.evict_lru_and_reclaim_ip()
                .unwrap_or_else(|| self.allocate_next_offset_ip())
        } else {
            self.allocate_next_offset_ip()
        };

        if let Some(old_domain) = self.ip_to_domain.insert(ip, normalized.clone())
            && old_domain != normalized
            && let Some((_, old_tick)) = self.domain_to_entry.remove(&old_domain)
        {
            self.lru_order.remove(&old_tick);
        }

        let tick = self.next_tick();
        self.domain_to_entry.insert(normalized.clone(), (ip, tick));
        self.lru_order.insert(tick, normalized);
        ip
    }

    /// Reverse-lookup a domain from an allocated Fake-IP (read-only).
    pub fn lookup_domain(&self, ip: Ipv4Addr) -> Option<&str> {
        self.ip_to_domain.get(&ip).map(String::as_str)
    }

    /// Reverse-lookup a domain from an allocated Fake-IP and refresh its LRU recency.
    pub fn lookup_domain_touch(&mut self, ip: Ipv4Addr) -> Option<String> {
        let dom = self.ip_to_domain.get(&ip)?.clone();
        if let Some(&(mapped_ip, old_tick)) = self.domain_to_entry.get(&dom) {
            self.touch_domain(&dom, mapped_ip, old_tick);
        }
        Some(dom)
    }

    /// Forward-lookup a Fake-IP from a domain without allocating.
    pub fn lookup_ip(&self, domain: &str) -> Option<Ipv4Addr> {
        let normalized = domain.trim().trim_matches('.').to_ascii_lowercase();
        self.domain_to_entry.get(&normalized).map(|(ip, _)| *ip)
    }

    fn next_tick(&mut self) -> u64 {
        self.access_tick = self.access_tick.saturating_add(1);
        self.access_tick
    }

    fn touch_domain(&mut self, domain: &str, ip: Ipv4Addr, old_tick: u64) {
        self.lru_order.remove(&old_tick);
        let tick = self.next_tick();
        self.domain_to_entry.insert(domain.to_string(), (ip, tick));
        self.lru_order.insert(tick, domain.to_string());
    }

    fn evict_lru_and_reclaim_ip(&mut self) -> Option<Ipv4Addr> {
        let (_, oldest_domain) = self.lru_order.pop_first()?;
        let (reclaimed_ip, _) = self.domain_to_entry.remove(&oldest_domain)?;
        self.ip_to_domain.remove(&reclaimed_ip);
        self.evictions = self.evictions.saturating_add(1);
        Some(reclaimed_ip)
    }

    fn allocate_next_offset_ip(&mut self) -> Ipv4Addr {
        let max_offset = self.size.saturating_sub(2);
        let attempts = self.size.min(64);
        for _ in 0..attempts {
            let offset = self.next_offset;
            self.next_offset = if offset >= max_offset {
                FIRST_DYNAMIC_OFFSET
            } else {
                offset + 1
            };
            let ip = Ipv4Addr::from_bits(self.base + offset);
            if !self.ip_to_domain.contains_key(&ip) {
                return ip;
            }
        }
        let offset = self.next_offset;
        self.next_offset = if offset >= max_offset {
            FIRST_DYNAMIC_OFFSET
        } else {
            offset + 1
        };
        Ipv4Addr::from_bits(self.base + offset)
    }
}
