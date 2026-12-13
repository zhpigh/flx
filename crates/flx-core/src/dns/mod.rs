pub mod sniffer;

use std::collections::BTreeMap;
use std::net::Ipv4Addr;

/// Reserved fixed offsets inside the Fake-IP CIDR pool (default `198.18.0.0/16`).
pub const OFFSET_TUN: u32 = 1;
pub const OFFSET_DNS: u32 = 2;
pub const OFFSET_LOCAL_PROXY: u32 = 3;
pub const OFFSET_REJECT: u32 = 4;
const FIRST_DYNAMIC_OFFSET: u32 = 5;

/// Deterministic Fake-IP address pool (`198.18.0.0/16` default) with reserved control offsets
/// and bidirectional `domain <-> Ipv4Addr` lookup.
#[derive(Debug, Clone)]
pub struct FakeIpPool {
    base: u32,
    size: u32,
    next_offset: u32,
    domain_to_ip: BTreeMap<String, Ipv4Addr>,
    ip_to_domain: BTreeMap<Ipv4Addr, String>,
}

impl Default for FakeIpPool {
    fn default() -> Self {
        Self::new(Ipv4Addr::new(198, 18, 0, 0), 16)
    }
}

impl FakeIpPool {
    /// Create a Fake-IP pool from a base IPv4 address and CIDR prefix (`16..=24`).
    pub fn new(base_ip: Ipv4Addr, prefix: u8) -> Self {
        let clamped_prefix = prefix.clamp(16, 28);
        let mask = !0u32 << (32 - clamped_prefix);
        let base = u32::from(base_ip) & mask;
        let size = 1u32 << (32 - clamped_prefix);
        Self {
            base,
            size,
            next_offset: FIRST_DYNAMIC_OFFSET,
            domain_to_ip: BTreeMap::new(),
            ip_to_domain: BTreeMap::new(),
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

    /// Allocate or return the existing Fake-IP for a domain (never assigns `+1..=+4` or broadcast).
    pub fn allocate(&mut self, domain: &str) -> Ipv4Addr {
        let normalized = domain.trim().trim_matches('.').to_ascii_lowercase();
        if let Some(&existing) = self.domain_to_ip.get(&normalized) {
            return existing;
        }

        let max_offset = self.size.saturating_sub(2);
        let offset = self.next_offset;
        self.next_offset = if offset >= max_offset {
            FIRST_DYNAMIC_OFFSET
        } else {
            offset + 1
        };

        let ip = Ipv4Addr::from(self.base + offset);
        if let Some(old_domain) = self.ip_to_domain.insert(ip, normalized.clone()) {
            self.domain_to_ip.remove(&old_domain);
        }
        self.domain_to_ip.insert(normalized, ip);
        ip
    }

    /// Reverse-lookup a domain from an allocated Fake-IP.
    pub fn lookup_domain(&self, ip: Ipv4Addr) -> Option<&str> {
        self.ip_to_domain.get(&ip).map(String::as_str)
    }

    /// Forward-lookup a Fake-IP from a domain without allocating.
    pub fn lookup_ip(&self, domain: &str) -> Option<Ipv4Addr> {
        let normalized = domain.trim().trim_matches('.').to_ascii_lowercase();
        self.domain_to_ip.get(&normalized).copied()
    }
}
