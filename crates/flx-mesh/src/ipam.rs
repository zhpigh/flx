//! Deterministic `100.64.0.0/10` (RFC 6598 CGNAT) virtual LAN IP allocator (IPAM).
//!
//! Maps each peer's permanent public key fingerprint to a stable virtual IPv4 address,
//! avoiding `.0`, `.255`, and reserved control segments, with collision probing and
//! explicit human override support.

use std::collections::BTreeMap;
use std::net::Ipv4Addr;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Base network address of the RFC 6598 CGNAT overlay space (`100.64.0.0/10`).
pub const CGNAT_BASE_V4: Ipv4Addr = Ipv4Addr::new(100, 64, 0, 0);
/// Prefix length of the CGNAT overlay space.
pub const CGNAT_PREFIX_LEN: u8 = 10;
/// Reserved virtual IP for the embedded MagicDNS resolver (`100.100.100.100`).
pub const CGNAT_RESERVED_MAGIC_DNS_IP: Ipv4Addr = Ipv4Addr::new(100, 100, 100, 100);
/// Maximum deterministic collision-probe iterations before declaring pool exhaustion.
pub const MAX_IPAM_PROBE_ATTEMPTS: u32 = 256;

/// Errors returned by `VirtualIpAllocator`.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum IpamError {
    #[error("peer_id or pubkey_fingerprint must not be empty")]
    InvalidInput,
    #[error("IPv4 address {0} is outside 100.64.0.0/10")]
    OutsideCgnatRange(Ipv4Addr),
    #[error("IPv4 address {0} is a reserved network, broadcast, or MagicDNS address")]
    ReservedAddress(Ipv4Addr),
    #[error("IPv4 address {ip} is already assigned to peer '{owner_peer_id}'")]
    IpAlreadyAssigned { ip: Ipv4Addr, owner_peer_id: String },
    #[error("failed to find an unoccupied CGNAT IP after {0} collision probes")]
    PoolExhausted(u32),
}

/// Stable CGNAT virtual IP assignment bound to a peer identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IpAllocation {
    pub peer_id: String,
    pub pubkey_fingerprint: String,
    pub ip: Ipv4Addr,
    pub pinned: bool,
    pub explicit_override: bool,
    pub collision_probes: u32,
}

/// Validate that `ip` is a usable host IPv4 inside `100.64.0.0/10`.
///
/// Rejects:
/// - Anything outside `100.64.0.0/10` (`100.64.0.0`..=`100.127.255.255`)
/// - Host octet `.0` or `.255`
/// - Reserved base segment `100.64.0.0/24`
/// - Reserved top segment `100.127.255.0/24`
/// - Reserved MagicDNS VIP `100.100.100.100`
pub const fn is_valid_cgnat_host_ip(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    let in_cgnat = o[0] == 100 && (o[1] & 0xC0) == 64;
    if !in_cgnat {
        return false;
    }
    if o[3] == 0 || o[3] == 255 {
        return false;
    }
    if o[1] == 64 && o[2] == 0 {
        return false;
    }
    if o[1] == 127 && o[2] == 255 {
        return false;
    }
    if o[1] == 100 && o[2] == 100 && o[3] == 100 {
        return false;
    }
    true
}

fn validate_cgnat_host_ip(ip: Ipv4Addr) -> Result<(), IpamError> {
    let o = ip.octets();
    if o[0] != 100 || (o[1] & 0xC0) != 64 {
        return Err(IpamError::OutsideCgnatRange(ip));
    }
    if !is_valid_cgnat_host_ip(ip) {
        return Err(IpamError::ReservedAddress(ip));
    }
    Ok(())
}

/// Deterministically derive a usable host IPv4 inside `100.64.0.0/10` from
/// `(network_scope, pubkey_fingerprint, attempt)` using domain-separated BLAKE3.
pub fn derive_deterministic_cgnat_v4(
    network_scope: &str,
    pubkey_fingerprint: &str,
    attempt: u32,
) -> Ipv4Addr {
    let mut sub_round = 0u32;
    loop {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"flx-mesh-ipam-v2:");
        hasher.update(network_scope.as_bytes());
        hasher.update(&[0u8]);
        hasher.update(pubkey_fingerprint.as_bytes());
        hasher.update(&[0u8]);
        hasher.update(&attempt.to_be_bytes());
        hasher.update(&sub_round.to_be_bytes());
        let d = hasher.finalize();
        let b = d.as_bytes();
        let oct1 = 64u8 | (b[0] & 0x3F);
        let oct2 = b[1];
        // Map into 1..=254 so `.0` and `.255` are structurally excluded.
        let oct3 = 1u8 + (b[2] % 254);
        let candidate = Ipv4Addr::new(100, oct1, oct2, oct3);
        if is_valid_cgnat_host_ip(candidate) {
            return candidate;
        }
        sub_round = sub_round.wrapping_add(1);
    }
}

/// Stateful deterministic `100.64.0.0/10` IP allocator with collision detection,
/// permanent pinning by public key fingerprint, and explicit override support.
#[derive(Debug, Clone)]
pub struct VirtualIpAllocator {
    network_scope: String,
    by_peer: BTreeMap<String, IpAllocation>,
    by_ip: BTreeMap<Ipv4Addr, String>,
    pinned_by_fingerprint: BTreeMap<String, Ipv4Addr>,
}

impl Default for VirtualIpAllocator {
    fn default() -> Self {
        Self::new("flx-default")
    }
}

impl VirtualIpAllocator {
    pub fn new(network_scope: impl Into<String>) -> Self {
        Self {
            network_scope: network_scope.into(),
            by_peer: BTreeMap::new(),
            by_ip: BTreeMap::new(),
            pinned_by_fingerprint: BTreeMap::new(),
        }
    }

    pub fn network_scope(&self) -> &str {
        &self.network_scope
    }

    /// Return the conflicting `peer_id` if `ip` is currently assigned to a different peer.
    pub fn detect_conflict(&self, ip: Ipv4Addr, requester_peer_id: &str) -> Option<&str> {
        self.by_ip
            .get(&ip)
            .filter(|owner| owner.as_str() != requester_peer_id)
            .map(String::as_str)
    }

    /// Allocate or return the permanent deterministic `100.64.x.y` IP for `(peer_id, pubkey_fingerprint)`.
    ///
    /// Once paired, repeated calls return the exact same pinned IP. If the primary deterministic
    /// candidate is occupied by another peer, probes subsequent deterministic candidates until free.
    pub fn allocate_or_get(
        &mut self,
        peer_id: &str,
        pubkey_fingerprint: &str,
    ) -> Result<IpAllocation, IpamError> {
        if peer_id.trim().is_empty() || pubkey_fingerprint.trim().is_empty() {
            return Err(IpamError::InvalidInput);
        }
        if let Some(existing) = self.by_peer.get(peer_id) {
            if existing.pubkey_fingerprint == pubkey_fingerprint {
                return Ok(existing.clone());
            }
        }
        if let Some(&pinned_ip) = self.pinned_by_fingerprint.get(pubkey_fingerprint) {
            if self.detect_conflict(pinned_ip, peer_id).is_none() {
                return Ok(self.commit_allocation(IpAllocation {
                    peer_id: peer_id.to_string(),
                    pubkey_fingerprint: pubkey_fingerprint.to_string(),
                    ip: pinned_ip,
                    pinned: true,
                    explicit_override: false,
                    collision_probes: 0,
                }));
            }
        }
        for attempt in 0..MAX_IPAM_PROBE_ATTEMPTS {
            let candidate =
                derive_deterministic_cgnat_v4(&self.network_scope, pubkey_fingerprint, attempt);
            if self.detect_conflict(candidate, peer_id).is_none() {
                return Ok(self.commit_allocation(IpAllocation {
                    peer_id: peer_id.to_string(),
                    pubkey_fingerprint: pubkey_fingerprint.to_string(),
                    ip: candidate,
                    pinned: true,
                    explicit_override: false,
                    collision_probes: attempt,
                }));
            }
        }
        Err(IpamError::PoolExhausted(MAX_IPAM_PROBE_ATTEMPTS))
    }

    /// Explicitly pin a specific valid `100.64.x.y` IP to a peer, rejecting conflicts with other peers.
    pub fn assign_explicit_override(
        &mut self,
        peer_id: &str,
        pubkey_fingerprint: &str,
        ip: Ipv4Addr,
    ) -> Result<IpAllocation, IpamError> {
        if peer_id.trim().is_empty() || pubkey_fingerprint.trim().is_empty() {
            return Err(IpamError::InvalidInput);
        }
        validate_cgnat_host_ip(ip)?;
        if let Some(owner) = self.detect_conflict(ip, peer_id) {
            return Err(IpamError::IpAlreadyAssigned {
                ip,
                owner_peer_id: owner.to_string(),
            });
        }
        Ok(self.commit_allocation(IpAllocation {
            peer_id: peer_id.to_string(),
            pubkey_fingerprint: pubkey_fingerprint.to_string(),
            ip,
            pinned: true,
            explicit_override: true,
            collision_probes: 0,
        }))
    }

    /// Permanently release a forgotten peer's IP allocation and fingerprint pin.
    pub fn release_peer(&mut self, peer_id: &str) -> Option<IpAllocation> {
        let removed = self.by_peer.remove(peer_id)?;
        if self
            .by_ip
            .get(&removed.ip)
            .is_some_and(|owner| owner == peer_id)
        {
            self.by_ip.remove(&removed.ip);
        }
        if self
            .pinned_by_fingerprint
            .get(&removed.pubkey_fingerprint)
            .is_some_and(|&pinned| pinned == removed.ip)
        {
            self.pinned_by_fingerprint
                .remove(&removed.pubkey_fingerprint);
        }
        Some(removed)
    }

    pub fn lookup_by_peer(&self, peer_id: &str) -> Option<&IpAllocation> {
        self.by_peer.get(peer_id)
    }

    pub fn lookup_by_ip(&self, ip: Ipv4Addr) -> Option<&IpAllocation> {
        let peer_id = self.by_ip.get(&ip)?;
        self.by_peer.get(peer_id)
    }

    pub fn list(&self) -> Vec<IpAllocation> {
        self.by_peer.values().cloned().collect()
    }

    fn commit_allocation(&mut self, alloc: IpAllocation) -> IpAllocation {
        if let Some(prev) = self.by_peer.remove(&alloc.peer_id) {
            if self
                .by_ip
                .get(&prev.ip)
                .is_some_and(|owner| owner == &alloc.peer_id)
            {
                self.by_ip.remove(&prev.ip);
            }
        }
        self.by_ip.insert(alloc.ip, alloc.peer_id.clone());
        self.pinned_by_fingerprint
            .insert(alloc.pubkey_fingerprint.clone(), alloc.ip);
        self.by_peer.insert(alloc.peer_id.clone(), alloc.clone());
        alloc
    }
}
