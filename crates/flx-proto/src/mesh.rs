//! Independent orthogonal P2P Mesh overlay module (`Tailscale / Headscale`, `EasyTier / ZeroTier`).
//!
//! Operates strictly orthogonally to exit VPNs: matches MagicDNS suffixes (`*.ts.net` or custom
//! tailnet domains) and CGNAT virtual peer IPs (`100.64.0.0/10`) without ever hijacking default
//! internet exit routing.

use std::collections::BTreeMap;
use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use serde::{Deserialize, Serialize};

pub const MAX_DERP_FRAME_PAYLOAD: usize = 16_384;

/// Supported orthogonal P2P mesh control planes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeshProvider {
    Tailscale,
    Headscale,
    EasyTier,
    ZeroTier,
}

/// Live reachability state of a virtual Mesh peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeshPeerState {
    DirectConnected,
    DerpRelayed,
    Handshaking,
    Offline,
}

/// Mesh virtual peer table entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeshPeer {
    pub peer_id: String,
    pub hostname: String,
    pub fqdn: String,
    pub virtual_ip: IpAddr,
    pub provider: MeshProvider,
    pub direct_endpoints: Vec<SocketAddr>,
    pub derp_region: Option<u16>,
    pub state: MeshPeerState,
    pub last_rtt_ms: Option<u32>,
}

/// DERP relay region descriptor and fallback policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DerpRelayPolicy {
    pub enabled: bool,
    pub home_region: u16,
    pub fallback_regions: Vec<u16>,
    pub direct_punch_timeout_ms: u64,
}

impl Default for DerpRelayPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            home_region: 1,
            fallback_regions: vec![1, 2, 10],
            direct_punch_timeout_ms: 1500,
        }
    }
}

/// Routing result produced by `MeshOverlay` when a destination belongs to a Mesh network.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MeshRouteDecision {
    DirectPeer {
        peer_id: String,
        virtual_ip: IpAddr,
        endpoint: SocketAddr,
        provider: MeshProvider,
    },
    DerpRelay {
        peer_id: String,
        virtual_ip: IpAddr,
        derp_region: u16,
        provider: MeshProvider,
    },
    UnreachablePeer {
        peer_id: String,
        virtual_ip: IpAddr,
    },
}

/// Independent global P2P Mesh overlay table (strictly orthogonal to exit VPNs).
#[derive(Debug, Clone)]
pub struct MeshOverlay {
    magic_dns_suffixes: Vec<String>,
    peers_by_id: BTreeMap<String, MeshPeer>,
    derp_policy: DerpRelayPolicy,
}

impl Default for MeshOverlay {
    fn default() -> Self {
        Self {
            magic_dns_suffixes: vec!["ts.net".to_string()],
            peers_by_id: BTreeMap::new(),
            derp_policy: DerpRelayPolicy::default(),
        }
    }
}

impl MeshOverlay {
    pub fn new(magic_dns_suffixes: Vec<String>, derp_policy: DerpRelayPolicy) -> Self {
        let normalized = magic_dns_suffixes
            .into_iter()
            .map(|s| s.trim().trim_matches('.').to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        Self {
            magic_dns_suffixes: normalized,
            peers_by_id: BTreeMap::new(),
            derp_policy,
        }
    }

    pub fn add_magic_dns_suffix(&mut self, suffix: impl AsRef<str>) {
        let norm = suffix
            .as_ref()
            .trim()
            .trim_matches('.')
            .to_ascii_lowercase();
        if !norm.is_empty() && !self.magic_dns_suffixes.contains(&norm) {
            self.magic_dns_suffixes.push(norm);
        }
    }

    /// Upsert a virtual peer in the Mesh state table (rejects non-mesh loopback/unspecified IPs).
    pub fn upsert_peer(&mut self, peer: MeshPeer) -> Result<(), Error> {
        if peer.virtual_ip.is_loopback() || peer.virtual_ip.is_unspecified() {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "mesh peer virtual_ip cannot be loopback or unspecified",
            ));
        }
        self.peers_by_id.insert(peer.peer_id.clone(), peer);
        Ok(())
    }

    pub fn remove_peer(&mut self, peer_id: &str) -> Option<MeshPeer> {
        self.peers_by_id.remove(peer_id)
    }

    pub fn peers(&self) -> Vec<MeshPeer> {
        self.peers_by_id.values().cloned().collect()
    }

    /// Update live reachability state (e.g., direct NAT traversal failed -> fallback to DERP relay).
    pub fn set_peer_state(
        &mut self,
        peer_id: &str,
        state: MeshPeerState,
        rtt_ms: Option<u32>,
    ) -> bool {
        if let Some(peer) = self.peers_by_id.get_mut(peer_id) {
            peer.state = state;
            peer.last_rtt_ms = rtt_ms;
            true
        } else {
            false
        }
    }

    /// Check whether an IPv4 address lies inside RFC 6598 CGNAT (`100.64.0.0/10`, Tailscale/EasyTier).
    pub fn is_cgnat_mesh_ip(ip: IpAddr) -> bool {
        match ip {
            IpAddr::V4(v4) => {
                let oct = v4.octets();
                oct[0] == 100 && (oct[1] & 0xC0) == 64
            }
            IpAddr::V6(v6) => {
                // Tailscale ULA `fd7a:115c:a1e0::/48`
                let seg = v6.segments();
                seg[0] == 0xfd7a && seg[1] == 0x115c && seg[2] == 0xa1e0
            }
        }
    }

    /// Check whether a domain matches any configured MagicDNS suffix (`*.ts.net` or custom tailnet).
    pub fn matches_magic_dns(&self, domain: &str) -> bool {
        let d = domain.trim().trim_matches('.').to_ascii_lowercase();
        self.magic_dns_suffixes
            .iter()
            .any(|s| d == *s || d.ends_with(&format!(".{s}")))
    }

    /// Resolve a domain or IP strictly within the Mesh overlay.
    /// Returns `None` for normal internet destinations so the exit VPN handles them without conflict!
    pub fn resolve_route(
        &self,
        domain: Option<&str>,
        ip: Option<IpAddr>,
    ) -> Option<MeshRouteDecision> {
        let matched_peer = if let Some(dom) = domain {
            let norm = dom.trim().trim_matches('.').to_ascii_lowercase();
            if self.matches_magic_dns(&norm) {
                self.peers_by_id.values().find(|p| {
                    p.fqdn.trim_matches('.').eq_ignore_ascii_case(&norm)
                        || norm
                            .split('.')
                            .next()
                            .is_some_and(|label| p.hostname.eq_ignore_ascii_case(label))
                })
            } else {
                None
            }
        } else {
            None
        }
        .or_else(|| {
            ip.and_then(|addr| {
                if Self::is_cgnat_mesh_ip(addr) {
                    self.peers_by_id.values().find(|p| p.virtual_ip == addr)
                } else {
                    self.peers_by_id
                        .values()
                        .find(|p| p.provider == MeshProvider::ZeroTier && p.virtual_ip == addr)
                }
            })
        })?;

        Some(self.select_transport_for_peer(matched_peer))
    }

    fn select_transport_for_peer(&self, peer: &MeshPeer) -> MeshRouteDecision {
        if peer.state == MeshPeerState::DirectConnected
            && let Some(&endpoint) = peer.direct_endpoints.first()
        {
            return MeshRouteDecision::DirectPeer {
                peer_id: peer.peer_id.clone(),
                virtual_ip: peer.virtual_ip,
                endpoint,
                provider: peer.provider,
            };
        }
        if self.derp_policy.enabled && peer.state != MeshPeerState::Offline {
            let region = peer
                .derp_region
                .or_else(|| self.derp_policy.fallback_regions.first().copied())
                .unwrap_or(self.derp_policy.home_region);
            return MeshRouteDecision::DerpRelay {
                peer_id: peer.peer_id.clone(),
                virtual_ip: peer.virtual_ip,
                derp_region: region,
                provider: peer.provider,
            };
        }
        MeshRouteDecision::UnreachablePeer {
            peer_id: peer.peer_id.clone(),
            virtual_ip: peer.virtual_ip,
        }
    }
}

/// DERP relay wire frame (`[frame_type(1B) | len(u32 be) | dst_key_32B? | payload]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DerpFrame {
    pub frame_type: u8,
    pub peer_key: [u8; 32],
    pub payload: Vec<u8>,
}

impl DerpFrame {
    pub const SEND_PACKET: u8 = 0x04;
    pub const RECV_PACKET: u8 = 0x05;

    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        if self.payload.len() > MAX_DERP_FRAME_PAYLOAD {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "DERP payload exceeds cap",
            ));
        }
        let body_len = 32usize
            .checked_add(self.payload.len())
            .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "DERP length overflow"))?;
        let mut out = Vec::with_capacity(5 + body_len);
        out.push(self.frame_type);
        out.extend_from_slice(&(body_len as u32).to_be_bytes());
        out.extend_from_slice(&self.peer_key);
        out.extend_from_slice(&self.payload);
        Ok(out)
    }

    pub fn decode(buf: &[u8]) -> Result<(Self, usize), Error> {
        if buf.len() < 5 {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated DERP header",
            ));
        }
        let frame_type = buf[0];
        if !matches!(frame_type, Self::SEND_PACKET | Self::RECV_PACKET) {
            return Err(Error::new(
                ErrorKind::InvalidData,
                format!("unsupported DERP frame type 0x{frame_type:02x}"),
            ));
        }
        let body_len = u32::from_be_bytes(buf[1..5].try_into().unwrap()) as usize;
        if !(32..=32 + MAX_DERP_FRAME_PAYLOAD).contains(&body_len) {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "invalid DERP frame body length",
            ));
        }
        let end = 5usize
            .checked_add(body_len)
            .ok_or_else(|| Error::new(ErrorKind::InvalidData, "DERP length overflow"))?;
        if buf.len() < end {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated DERP frame payload",
            ));
        }
        let mut peer_key = [0u8; 32];
        peer_key.copy_from_slice(&buf[5..37]);
        Ok((
            Self {
                frame_type,
                peer_key,
                payload: buf[37..end].to_vec(),
            },
            end,
        ))
    }
}

/// Helper to construct a deterministic CGNAT Tailscale/EasyTier virtual IPv4 (`100.64.x.y`).
pub const fn cgnat_ipv4(b: u8, c: u8, d: u8) -> IpAddr {
    IpAddr::V4(Ipv4Addr::new(100, 64 | (b & 0x3F), c, d))
}
