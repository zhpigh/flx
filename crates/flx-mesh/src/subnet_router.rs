//! Tailscale-parity Subnet Router with fail-closed approval guard, routing-loop
//! prevention, and strict Longest-Prefix Match (LPM) resolution.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use flx_core::routing::trie::IpCidr;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Maximum number of advertised routes stored in `SubnetRouteGuard` (anti-OOM bound).
pub const MAX_SUBNET_ROUTES: usize = 512;

/// Approval lifecycle state of an advertised subnet route (defaults to fail-closed `PendingApproval`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubnetApprovalState {
    PendingApproval,
    Approved,
    Rejected,
    Revoked,
}

/// Errors returned by `SubnetRouteGuard`.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum SubnetRouterError {
    #[error("invalid CIDR prefix '{0}'")]
    InvalidCidr(String),
    #[error("default route '{0}' requires explicit Exit Node rather than subnet router")]
    DefaultRouteRequiresExitNode(String),
    #[error("gateway peer '{0}' is not a trusted connected peer")]
    UntrustedGateway(String),
    #[error("routing loop rejected for CIDR '{cidr}': {reason}")]
    LoopDetected { cidr: String, reason: String },
    #[error("subnet route ({gateway_peer_id}, {cidr}) not found")]
    RouteNotFound {
        gateway_peer_id: String,
        cidr: String,
    },
    #[error("no approved route matches destination {0}")]
    NoApprovedRoute(IpAddr),
}

/// Record of an advertised subnet CIDR anchored to a gateway peer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdvertisedSubnetRoute {
    pub route_id: String,
    pub cidr: String,
    pub prefix_len: u8,
    pub gateway_peer_id: String,
    pub gateway_virtual_ip: IpAddr,
    pub metric: u16,
    pub state: SubnetApprovalState,
    pub advertised_at_unix: u64,
    pub decided_at_unix: Option<u64>,
}

/// Winning Longest-Prefix Match decision emitted by `SubnetRouteGuard::lookup`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubnetRouteDecision {
    pub route: AdvertisedSubnetRoute,
    pub matched_prefix_len: u8,
}

/// Fail-closed Subnet Router table enforcing:
/// 1. Explicit human approval before any advertised CIDR takes effect.
/// 2. Anti-loop invariants (no self-gateway, no overlap with `100.64.0.0/10` overlay,
///    no overlap with local host LAN subnets, no CIDR containing the gateway's own VIP,
///    and split-horizon ingress loop detection).
/// 3. Longest-Prefix Match (LPM) with metric tie-breaking.
#[derive(Debug, Clone)]
pub struct SubnetRouteGuard {
    local_peer_id: String,
    local_subnets: Vec<IpCidr>,
    trusted_peers: BTreeSet<String>,
    routes: Vec<(IpCidr, AdvertisedSubnetRoute)>,
}

impl Default for SubnetRouteGuard {
    fn default() -> Self {
        Self::new("local-node")
    }
}

impl SubnetRouteGuard {
    pub fn new(local_peer_id: impl Into<String>) -> Self {
        Self {
            local_peer_id: local_peer_id.into(),
            local_subnets: Vec::new(),
            trusted_peers: BTreeSet::new(),
            routes: Vec::new(),
        }
    }

    /// Register a local host interface/LAN subnet so remote peers cannot hijack or loop it.
    pub fn add_local_subnet(&mut self, cidr: &str) -> Result<(), SubnetRouterError> {
        let parsed =
            IpCidr::parse(cidr).ok_or_else(|| SubnetRouterError::InvalidCidr(cidr.to_string()))?;
        if !self.local_subnets.contains(&parsed) {
            self.local_subnets.push(parsed);
        }
        for (rcidr, route) in &mut self.routes {
            if cidrs_overlap(*rcidr, parsed) && route.state == SubnetApprovalState::Approved {
                route.state = SubnetApprovalState::Revoked;
            }
        }
        Ok(())
    }

    /// Mark a peer as currently trusted & connected (or revoked/disconnected).
    pub fn set_peer_trusted(&mut self, peer_id: &str, trusted: bool) {
        if trusted {
            self.trusted_peers.insert(peer_id.to_string());
        } else {
            self.trusted_peers.remove(peer_id);
        }
    }

    /// Permanently drop all routes advertised by a forgotten peer.
    pub fn purge_peer_routes(&mut self, peer_id: &str) -> usize {
        self.trusted_peers.remove(peer_id);
        let before = self.routes.len();
        self.routes.retain(|(_, r)| r.gateway_peer_id != peer_id);
        before.saturating_sub(self.routes.len())
    }

    /// Advertise a subnet CIDR from a trusted gateway peer.
    ///
    /// **Fail-closed**: newly advertised routes enter `PendingApproval` and NEVER
    /// match `lookup()` until explicitly approved via `approve_route()`.
    pub fn advertise_route(
        &mut self,
        gateway_peer_id: &str,
        gateway_virtual_ip: IpAddr,
        cidr: &str,
        metric: u16,
        now_unix: u64,
    ) -> Result<AdvertisedSubnetRoute, SubnetRouterError> {
        if !self.trusted_peers.contains(gateway_peer_id) {
            return Err(SubnetRouterError::UntrustedGateway(
                gateway_peer_id.to_string(),
            ));
        }
        let parsed = self.validate_no_loop(gateway_peer_id, gateway_virtual_ip, cidr)?;
        let canonical_cidr = format_canonical_cidr(parsed);
        let prefix_len = cidr_prefix_len(parsed);
        let route_id = format!("{gateway_peer_id}@{canonical_cidr}");

        // Fail-closed: re-advertising resets or creates PendingApproval unless already approved with identical tuple.
        let route = AdvertisedSubnetRoute {
            route_id: route_id.clone(),
            cidr: canonical_cidr.clone(),
            prefix_len,
            gateway_peer_id: gateway_peer_id.to_string(),
            gateway_virtual_ip,
            metric,
            state: SubnetApprovalState::PendingApproval,
            advertised_at_unix: now_unix,
            decided_at_unix: None,
        };
        let exists = self.routes.iter().any(|(_, r)| r.route_id == route_id);
        if !exists && self.routes.len() >= MAX_SUBNET_ROUTES {
            return Err(SubnetRouterError::LoopDetected {
                cidr: canonical_cidr,
                reason: format!("subnet route table capacity exceeded ({MAX_SUBNET_ROUTES})"),
            });
        }
        self.routes.retain(|(_, r)| r.route_id != route_id);
        self.routes.push((parsed, route.clone()));
        Ok(route)
    }

    /// Explicitly approve a pending subnet route so it participates in LPM routing.
    pub fn approve_route(
        &mut self,
        gateway_peer_id: &str,
        cidr: &str,
        now_unix: u64,
    ) -> Result<AdvertisedSubnetRoute, SubnetRouterError> {
        if !self.trusted_peers.contains(gateway_peer_id) {
            return Err(SubnetRouterError::UntrustedGateway(
                gateway_peer_id.to_string(),
            ));
        }
        let canonical = canonicalize_cidr_str(cidr)?;
        let idx = self
            .routes
            .iter()
            .position(|(_, r)| r.gateway_peer_id == gateway_peer_id && r.cidr == canonical)
            .ok_or_else(|| SubnetRouterError::RouteNotFound {
                gateway_peer_id: gateway_peer_id.to_string(),
                cidr: canonical.clone(),
            })?;
        let gw_vip = self.routes[idx].1.gateway_virtual_ip;
        self.validate_no_loop(gateway_peer_id, gw_vip, &canonical)?;
        let route = &mut self.routes[idx].1;
        route.state = SubnetApprovalState::Approved;
        route.decided_at_unix = Some(now_unix);
        Ok(route.clone())
    }

    /// Reject a pending subnet advertisement (keeps audit record, remains unroutable).
    pub fn reject_route(
        &mut self,
        gateway_peer_id: &str,
        cidr: &str,
        now_unix: u64,
    ) -> Result<AdvertisedSubnetRoute, SubnetRouterError> {
        self.set_route_state(
            gateway_peer_id,
            cidr,
            SubnetApprovalState::Rejected,
            now_unix,
        )
    }

    /// Revoke a previously approved subnet route immediately.
    pub fn revoke_route(
        &mut self,
        gateway_peer_id: &str,
        cidr: &str,
        now_unix: u64,
    ) -> Result<AdvertisedSubnetRoute, SubnetRouterError> {
        self.set_route_state(
            gateway_peer_id,
            cidr,
            SubnetApprovalState::Revoked,
            now_unix,
        )
    }

    /// Resolve `dst` using Longest-Prefix Match across APPROVED routes of TRUSTED peers only.
    pub fn lookup(&self, dst: IpAddr) -> Option<SubnetRouteDecision> {
        if self.local_subnets.iter().any(|local| local.contains(dst)) {
            return None;
        }
        let best = self
            .routes
            .iter()
            .filter(|(cidr, r)| {
                r.state == SubnetApprovalState::Approved
                    && self.trusted_peers.contains(&r.gateway_peer_id)
                    && !self.local_subnets.iter().any(|l| cidrs_overlap(*l, *cidr))
                    && cidr.contains(dst)
            })
            .map(|(_, r)| r)
            .min_by(|a, b| {
                b.prefix_len
                    .cmp(&a.prefix_len)
                    .then_with(|| a.metric.cmp(&b.metric))
                    .then_with(|| a.gateway_peer_id.cmp(&b.gateway_peer_id))
            });
        best.map(|r| SubnetRouteDecision {
            matched_prefix_len: r.prefix_len,
            route: r.clone(),
        })
    }

    /// Split-horizon forwarding guard: rejects forwarding a packet back to the ingress peer.
    pub fn check_forwarding_loop(
        &self,
        dst: IpAddr,
        ingress_peer_id: &str,
    ) -> Result<SubnetRouteDecision, SubnetRouterError> {
        let decision = self
            .lookup(dst)
            .ok_or(SubnetRouterError::NoApprovedRoute(dst))?;
        if decision.route.gateway_peer_id == ingress_peer_id {
            return Err(SubnetRouterError::LoopDetected {
                cidr: decision.route.cidr,
                reason: format!(
                    "split-horizon hairpin loop back to ingress peer '{ingress_peer_id}'"
                ),
            });
        }
        Ok(decision)
    }

    pub fn list_all(&self) -> Vec<AdvertisedSubnetRoute> {
        self.routes.iter().map(|(_, r)| r.clone()).collect()
    }

    pub fn list_approved(&self) -> Vec<AdvertisedSubnetRoute> {
        self.routes
            .iter()
            .filter(|(_, r)| {
                r.state == SubnetApprovalState::Approved
                    && self.trusted_peers.contains(&r.gateway_peer_id)
            })
            .map(|(_, r)| r.clone())
            .collect()
    }

    fn set_route_state(
        &mut self,
        gateway_peer_id: &str,
        cidr: &str,
        new_state: SubnetApprovalState,
        now_unix: u64,
    ) -> Result<AdvertisedSubnetRoute, SubnetRouterError> {
        let canonical = canonicalize_cidr_str(cidr)?;
        let Some((_, route)) = self
            .routes
            .iter_mut()
            .find(|(_, r)| r.gateway_peer_id == gateway_peer_id && r.cidr == canonical)
        else {
            return Err(SubnetRouterError::RouteNotFound {
                gateway_peer_id: gateway_peer_id.to_string(),
                cidr: canonical,
            });
        };
        route.state = new_state;
        route.decided_at_unix = Some(now_unix);
        Ok(route.clone())
    }

    fn validate_no_loop(
        &self,
        gateway_peer_id: &str,
        gateway_virtual_ip: IpAddr,
        cidr_str: &str,
    ) -> Result<IpCidr, SubnetRouterError> {
        let parsed = IpCidr::parse(cidr_str)
            .ok_or_else(|| SubnetRouterError::InvalidCidr(cidr_str.to_string()))?;
        if cidr_prefix_len(parsed) == 0 {
            return Err(SubnetRouterError::DefaultRouteRequiresExitNode(
                cidr_str.to_string(),
            ));
        }
        let loop_err = |reason: &str| SubnetRouterError::LoopDetected {
            cidr: cidr_str.to_string(),
            reason: reason.to_string(),
        };
        if gateway_peer_id == self.local_peer_id {
            return Err(loop_err("cannot advertise subnet through local node"));
        }
        if parsed.contains(gateway_virtual_ip) {
            return Err(loop_err("advertised CIDR contains gateway virtual IP"));
        }
        if is_forbidden_underlay_overlap(parsed) {
            return Err(loop_err(
                "CIDR overlaps loopback, fake-ip, link-local, multicast, or 100.64/10 overlay",
            ));
        }
        if self.local_subnets.iter().any(|l| cidrs_overlap(*l, parsed)) {
            return Err(loop_err("CIDR overlaps a registered local host subnet"));
        }
        Ok(parsed)
    }
}

fn canonicalize_cidr_str(cidr: &str) -> Result<String, SubnetRouterError> {
    let parsed =
        IpCidr::parse(cidr).ok_or_else(|| SubnetRouterError::InvalidCidr(cidr.to_string()))?;
    Ok(format_canonical_cidr(parsed))
}

fn format_canonical_cidr(cidr: IpCidr) -> String {
    match cidr {
        IpCidr::V4 {
            network, prefix, ..
        } => format!("{}/{prefix}", Ipv4Addr::from(network)),
        IpCidr::V6 {
            network, prefix, ..
        } => format!("{}/{prefix}", Ipv6Addr::from(network)),
    }
}

const fn cidr_prefix_len(cidr: IpCidr) -> u8 {
    match cidr {
        IpCidr::V4 { prefix, .. } | IpCidr::V6 { prefix, .. } => prefix,
    }
}

fn cidrs_overlap(a: IpCidr, b: IpCidr) -> bool {
    a.subsumes(&b) || b.subsumes(&a)
}

fn is_forbidden_underlay_overlap(cidr: IpCidr) -> bool {
    const FORBIDDEN: &[&str] = &[
        "0.0.0.0/8",
        "100.64.0.0/10",
        "127.0.0.0/8",
        "169.254.0.0/16",
        "198.18.0.0/15",
        "224.0.0.0/4",
        "::1/128",
        "::ffff:0:0/96",
        "fe80::/10",
        "ff00::/8",
    ];
    FORBIDDEN
        .iter()
        .filter_map(|s| IpCidr::parse(s))
        .any(|f| cidrs_overlap(cidr, f))
}
