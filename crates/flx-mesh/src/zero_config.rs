//! 4-Tier Zero-Config Cross-Border P2P Traversal Coordinator (`ZeroConfigConnector`):
//! - Tier 1: Same-LAN dynamic-port UDP discovery direct connect
//! - Tier 2: Public IPv6 direct first + UPnP / NAT-PMP port-mapping probe
//! - Tier 3: Built-in multi-cluster global public STUN (RFC 5389) + NAT type detection +
//!   bidirectional UDP hole punching
//! - Tier 4: Built-in configurable/default `RelayPool` + trust-circle public node auto-fallback

use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::net::UdpSocket;

use crate::MeshLinkTruth;
use crate::nat::NatPortMapping;
use crate::relay_pool::{RelayEndpointKind, RelayPool, probe_relay_tcp_rtt};
use crate::roaming::probe_direct_disco;
use crate::stun_client::{
    NatType, coordinate_udp_hole_punch, is_globally_routable_ip, probe_nat_pmp_mapping,
    probe_stun_cluster,
};

/// Ordered traversal tiers executed by `ZeroConfigConnector`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TraversalTier {
    Tier1LanDirect,
    Tier2Ipv6OrPortMap,
    Tier3StunHolePunch,
    Tier4RelayFallback,
}

impl TraversalTier {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tier1LanDirect => "tier1_lan_direct",
            Self::Tier2Ipv6OrPortMap => "tier2_ipv6_or_port_map",
            Self::Tier3StunHolePunch => "tier3_stun_hole_punch",
            Self::Tier4RelayFallback => "tier4_relay_fallback",
        }
    }
}

/// Audit record of each traversal tier evaluated during connection setup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TierAttempt {
    pub tier: TraversalTier,
    pub succeeded: bool,
    pub selected_endpoint: Option<String>,
    pub rtt_ms: Option<u32>,
    pub detail: String,
}

/// Input parameters for a single 4-tier zero-config P2P connection attempt.
#[derive(Debug, Clone)]
pub struct ZeroConfigConfig {
    /// Tier 1 candidates discovered on same LAN (dynamic port).
    pub lan_candidates: Vec<SocketAddr>,
    /// Tier 2 IPv6 direct peer endpoints (global IPv6 preferred first).
    pub ipv6_candidates: Vec<SocketAddr>,
    /// Optional Tier 2 router NAT-PMP gateway UDP socket (e.g. `192.168.1.1:5351`).
    pub nat_pmp_gateway: Option<SocketAddr>,
    /// Optional Tier 2 peer endpoint reachable via UPnP/NAT-PMP mapped port.
    pub port_mapped_peer_candidates: Vec<SocketAddr>,
    /// Tier 3 STUN cluster UDP socket addresses (resolved from `DEFAULT_PUBLIC_STUN_SERVERS` or loopback).
    pub stun_servers: Vec<SocketAddr>,
    /// Tier 3 peer reflexive/direct UDP endpoints for bidirectional hole punching.
    pub peer_reflexive_candidates: Vec<SocketAddr>,
    /// Tier 4 relay pool (trust-circle public nodes + built-in default global relays).
    pub relay_pool: RelayPool,
    /// Timeout per individual probe.
    pub tier_timeout: Duration,
    /// Number of UDP hole-punch rounds in Tier 3.
    pub hole_punch_rounds: usize,
}

impl Default for ZeroConfigConfig {
    fn default() -> Self {
        Self {
            lan_candidates: Vec::new(),
            ipv6_candidates: Vec::new(),
            nat_pmp_gateway: None,
            port_mapped_peer_candidates: Vec::new(),
            stun_servers: Vec::new(),
            peer_reflexive_candidates: Vec::new(),
            relay_pool: RelayPool::with_defaults(),
            tier_timeout: Duration::from_millis(250),
            hole_punch_rounds: 4,
        }
    }
}

/// Verified outcome returned by `ZeroConfigConnector::connect_peer`.
/// Never reports `DirectVerified` or `RelayedVerified` without a live verified probe receipt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZeroConfigConnectResult {
    pub selected_tier: TraversalTier,
    pub link_truth: MeshLinkTruth,
    pub selected_endpoint: String,
    pub relay_kind: Option<RelayEndpointKind>,
    pub rtt_ms: u32,
    pub nat_type: NatType,
    pub reflexive_addrs: Vec<SocketAddr>,
    pub port_mapping: Option<NatPortMapping>,
    pub attempts: Vec<TierAttempt>,
}

/// Zero-configuration 4-tier cross-border P2P traversal coordinator.
#[derive(Debug, Default, Clone)]
pub struct ZeroConfigConnector;

impl ZeroConfigConnector {
    pub fn new() -> Self {
        Self
    }

    /// Execute the 4-tier traversal cascade strictly in order:
    /// Tier 1 (LAN) -> Tier 2 (IPv6 / NAT-PMP) -> Tier 3 (STUN + UDP hole punch) -> Tier 4 (RelayPool).
    pub async fn connect_peer(
        &self,
        sock: &UdpSocket,
        sender_tag: [u8; 8],
        cfg: &ZeroConfigConfig,
    ) -> Result<ZeroConfigConnectResult, Error> {
        let mut attempts = Vec::with_capacity(4);
        let mut nat_type = NatType::Unknown;
        let mut reflexive_addrs = Vec::new();
        let mut port_mapping = None;

        // --- Tier 1: Same-LAN dynamic-port UDP discovery direct connect ---
        if let Some((addr, rtt_ms)) =
            probe_first_direct(sock, &cfg.lan_candidates, sender_tag, cfg.tier_timeout).await
        {
            attempts.push(TierAttempt {
                tier: TraversalTier::Tier1LanDirect,
                succeeded: true,
                selected_endpoint: Some(addr.to_string()),
                rtt_ms: Some(rtt_ms),
                detail: "verified LAN direct Disco Pong".to_string(),
            });
            return Ok(ZeroConfigConnectResult {
                selected_tier: TraversalTier::Tier1LanDirect,
                link_truth: MeshLinkTruth::DirectVerified,
                selected_endpoint: addr.to_string(),
                relay_kind: None,
                rtt_ms,
                nat_type,
                reflexive_addrs,
                port_mapping,
                attempts,
            });
        }
        attempts.push(TierAttempt {
            tier: TraversalTier::Tier1LanDirect,
            succeeded: false,
            selected_endpoint: None,
            rtt_ms: None,
            detail: if cfg.lan_candidates.is_empty() {
                "no LAN peers discovered".to_string()
            } else {
                "LAN direct Disco probe timed out".to_string()
            },
        });

        // --- Tier 2: Public IPv6 direct first + UPnP / NAT-PMP port-mapping probe ---
        let mut ordered_v6: Vec<SocketAddr> = cfg
            .ipv6_candidates
            .iter()
            .copied()
            .filter(SocketAddr::is_ipv6)
            .collect();
        flx_core::compact_sort_by_key(&mut ordered_v6, |a| !is_globally_routable_ip(a.ip()));
        if let Some((addr, rtt_ms)) =
            probe_first_direct(sock, &ordered_v6, sender_tag, cfg.tier_timeout).await
        {
            attempts.push(TierAttempt {
                tier: TraversalTier::Tier2Ipv6OrPortMap,
                succeeded: true,
                selected_endpoint: Some(addr.to_string()),
                rtt_ms: Some(rtt_ms),
                detail: "verified IPv6 direct Disco Pong".to_string(),
            });
            return Ok(ZeroConfigConnectResult {
                selected_tier: TraversalTier::Tier2Ipv6OrPortMap,
                link_truth: MeshLinkTruth::DirectVerified,
                selected_endpoint: addr.to_string(),
                relay_kind: None,
                rtt_ms,
                nat_type,
                reflexive_addrs,
                port_mapping,
                attempts,
            });
        }

        if let Some(gw) = cfg.nat_pmp_gateway {
            let local_port = sock.local_addr().map(|a| a.port()).unwrap_or(0);
            if local_port > 0
                && let Ok(mapping) =
                    probe_nat_pmp_mapping(gw, local_port, 3600, cfg.tier_timeout).await
            {
                port_mapping = Some(mapping);
                if let Some((addr, rtt_ms)) = probe_first_direct(
                    sock,
                    &cfg.port_mapped_peer_candidates,
                    sender_tag,
                    cfg.tier_timeout,
                )
                .await
                {
                    attempts.push(TierAttempt {
                        tier: TraversalTier::Tier2Ipv6OrPortMap,
                        succeeded: true,
                        selected_endpoint: Some(addr.to_string()),
                        rtt_ms: Some(rtt_ms),
                        detail: "verified NAT-PMP mapped direct Disco Pong".to_string(),
                    });
                    return Ok(ZeroConfigConnectResult {
                        selected_tier: TraversalTier::Tier2Ipv6OrPortMap,
                        link_truth: MeshLinkTruth::DirectVerified,
                        selected_endpoint: addr.to_string(),
                        relay_kind: None,
                        rtt_ms,
                        nat_type,
                        reflexive_addrs,
                        port_mapping,
                        attempts,
                    });
                }
            }
        }
        attempts.push(TierAttempt {
            tier: TraversalTier::Tier2Ipv6OrPortMap,
            succeeded: false,
            selected_endpoint: None,
            rtt_ms: None,
            detail: "IPv6 direct & NAT-PMP/UPnP direct path unavailable".to_string(),
        });

        // --- Tier 3: Global STUN cluster + NAT type detection + bidirectional UDP hole punch ---
        if !cfg.stun_servers.is_empty() {
            let stun = probe_stun_cluster(sock, &cfg.stun_servers, cfg.tier_timeout).await;
            nat_type = stun.nat_type;
            reflexive_addrs = stun.reflexive_addrs;
        }
        let punch_interval = (cfg.tier_timeout / 2).max(Duration::from_millis(25));
        if nat_type != NatType::UdpBlocked
            && !cfg.peer_reflexive_candidates.is_empty()
            && let Ok((addr, rtt_ms)) = coordinate_udp_hole_punch(
                sock,
                &cfg.peer_reflexive_candidates,
                sender_tag,
                cfg.hole_punch_rounds,
                punch_interval,
            )
            .await
        {
            attempts.push(TierAttempt {
                tier: TraversalTier::Tier3StunHolePunch,
                succeeded: true,
                selected_endpoint: Some(addr.to_string()),
                rtt_ms: Some(rtt_ms),
                detail: format!("STUN hole-punch verified (nat={nat_type:?})"),
            });
            return Ok(ZeroConfigConnectResult {
                selected_tier: TraversalTier::Tier3StunHolePunch,
                link_truth: MeshLinkTruth::DirectVerified,
                selected_endpoint: addr.to_string(),
                relay_kind: None,
                rtt_ms,
                nat_type,
                reflexive_addrs,
                port_mapping,
                attempts,
            });
        }
        attempts.push(TierAttempt {
            tier: TraversalTier::Tier3StunHolePunch,
            succeeded: false,
            selected_endpoint: None,
            rtt_ms: None,
            detail: format!("STUN/hole-punch unavailable (nat={nat_type:?})"),
        });

        // --- Tier 4: RelayPool (Trust-Circle Public Node + Default Global Public Relay Pool) ---
        for entry in cfg.relay_pool.ranked_candidates() {
            if let Ok(rtt_ms) = probe_relay_tcp_rtt(&entry.url, cfg.tier_timeout).await {
                attempts.push(TierAttempt {
                    tier: TraversalTier::Tier4RelayFallback,
                    succeeded: true,
                    selected_endpoint: Some(entry.url.clone()),
                    rtt_ms: Some(rtt_ms),
                    detail: format!("verified {:?} relay ({})", entry.kind, entry.region),
                });
                return Ok(ZeroConfigConnectResult {
                    selected_tier: TraversalTier::Tier4RelayFallback,
                    link_truth: MeshLinkTruth::RelayedVerified,
                    selected_endpoint: entry.url,
                    relay_kind: Some(entry.kind),
                    rtt_ms,
                    nat_type,
                    reflexive_addrs,
                    port_mapping,
                    attempts,
                });
            }
        }
        attempts.push(TierAttempt {
            tier: TraversalTier::Tier4RelayFallback,
            succeeded: false,
            selected_endpoint: None,
            rtt_ms: None,
            detail: "no reachable relay endpoint in RelayPool".to_string(),
        });

        Err(Error::new(
            ErrorKind::NotConnected,
            "all 4 zero-config P2P traversal tiers failed",
        ))
    }
}

async fn probe_first_direct(
    sock: &UdpSocket,
    candidates: &[SocketAddr],
    sender_tag: [u8; 8],
    wait: Duration,
) -> Option<(SocketAddr, u32)> {
    let local_v6 = sock.local_addr().ok().is_some_and(|a| a.is_ipv6());
    for &cand in candidates {
        if cand.is_ipv6() == local_v6 {
            if let Ok(rtt) = probe_direct_disco(sock, cand, sender_tag, wait).await {
                return Some((cand, rtt));
            }
        } else {
            let bind_addr = if cand.is_ipv6() {
                if cand.ip().is_loopback() {
                    "[::1]:0"
                } else {
                    "[::]:0"
                }
            } else {
                "0.0.0.0:0"
            };
            if let Ok(alt_sock) = UdpSocket::bind(bind_addr).await
                && let Ok(rtt) = probe_direct_disco(&alt_sock, cand, sender_tag, wait).await
            {
                return Some((cand, rtt));
            }
        }
    }
    None
}
