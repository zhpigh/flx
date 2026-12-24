//! Stateful `MeshEngine`, live peer records, link-truth state machine, and status snapshot.

use flx_core::VecMap;
use std::io::Error;
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::device_meta::{MeshDevicePatch, MeshDeviceProfile};
use crate::identity::{MeshNetworkConfig, PeerIdentity, PublicPeerIdentity};
use crate::ipam::VirtualIpAllocator;
use crate::liquid::LiquidMeshEngine;
use crate::magic_dns::MagicDnsResolver;
use crate::primitives::{
    ExitNodeConfig, MobileCompanionConfig, PortExposureAcl, PortExposureRule, ServeFunnelRule,
    SubnetRoute, SubnetRouterTable,
};
use crate::qos::QosPacketScheduler;
use crate::relay_pool::RelayPool;
use crate::roaming::{LinkSwitchDebouncer, LinkSwitchEvent};
use crate::sovereign::SovereignPairManager;
use crate::subnet_router::SubnetRouteGuard;

/// End-state truth for every Mesh link (never claims Verified before real probe receipt).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MeshLinkTruth {
    #[default]
    PendingVerify,
    Connecting,
    DirectVerified,
    RelayedVerified,
    Degraded,
    Offline,
}

/// Live record of a discovered or configured Mesh peer (never reports Verified before probe receipt).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeshPeerRecord {
    pub identity: PublicPeerIdentity,
    pub endpoints: Vec<SocketAddr>,
    pub link_truth: MeshLinkTruth,
    pub last_rtt_ms: Option<u32>,
    pub advertised_subnets: Vec<String>,
}

/// Read-only status snapshot emitted by `mesh.status` RPC and `flx_mesh_status` MCP tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeshStatusSnapshot {
    pub network_name: String,
    pub magic_dns_suffix: String,
    pub local_node_id: String,
    pub local_pubkey_fingerprint: String,
    pub local_virtual_ip: IpAddr,
    pub overall_truth: MeshLinkTruth,
    pub active_interface: String,
    pub suppressed_link_flickers: u64,
    pub peer_count: usize,
    pub exposed_ports: Vec<PortExposureRule>,
    pub subnet_routes: Vec<SubnetRoute>,
    pub exit_node: Option<ExitNodeConfig>,
    pub companion_mode: MobileCompanionConfig,
    pub shields_up: bool,
    pub self_device_name: String,
    pub custom_relay_url: Option<String>,
}

/// Stateful `flx-mesh` engine embedded in `flx-daemon` and standalone tools.
#[derive(Debug)]
pub struct MeshEngine {
    pub(crate) identity: PeerIdentity,
    pub(crate) network: MeshNetworkConfig,
    pub(crate) local_virtual_ip: IpAddr,
    pub(crate) peers: VecMap<String, MeshPeerRecord>,
    pub shields_up: bool,
    pub self_profile: MeshDeviceProfile,
    pub peer_profiles: VecMap<String, MeshDeviceProfile>,
    pub acl: PortExposureAcl,
    pub subnets: SubnetRouterTable,
    pub subnet_guard: SubnetRouteGuard,
    pub ipam: VirtualIpAllocator,
    pub magic_dns: MagicDnsResolver,
    pub exit_node: Option<ExitNodeConfig>,
    pub serve_rules: Vec<ServeFunnelRule>,
    pub debouncer: LinkSwitchDebouncer,
    pub qos_scheduler: QosPacketScheduler,
    pub companion: MobileCompanionConfig,
    pub liquid: LiquidMeshEngine,
    pub relay_pool: RelayPool,
    pub sovereign: SovereignPairManager,
}

impl Default for MeshEngine {
    fn default() -> Self {
        let relay_pool = RelayPool::with_defaults();
        let default_relay = relay_pool
            .select_pairing_relay_url()
            .unwrap_or_else(|| "https://relay-us.flx.network:443".to_string());
        let (sovereign, identity) = SovereignPairManager::generate(default_relay.clone(), 0)
            .unwrap_or_else(|_| {
                SovereignPairManager::from_seed([7u8; 32], default_relay, 0)
                    .expect("deterministic fallback seed")
            });
        let mut engine = Self::new(
            identity,
            MeshNetworkConfig::zero_account("flx-default", "flx-zero-account-default"),
        );
        engine.sovereign = sovereign;
        engine
    }
}

impl MeshEngine {
    pub fn new(identity: PeerIdentity, network: MeshNetworkConfig) -> Self {
        let local_virtual_ip = network.derive_virtual_ip(identity.pubkey_bytes());
        let liquid = LiquidMeshEngine::new(identity.node_id().to_string());
        let relay_pool = RelayPool::with_defaults();
        let default_relay = relay_pool
            .select_pairing_relay_url()
            .unwrap_or_else(|| "https://relay-us.flx.network:443".to_string());
        let (sovereign, _) = SovereignPairManager::from_seed([9u8; 32], default_relay, 0)
            .expect("sovereign pair manager fallback");
        let mut ipam = VirtualIpAllocator::new(&network.network_name);
        let _ = ipam.allocate_or_get(identity.node_id(), identity.pubkey_fingerprint());
        let subnet_guard = SubnetRouteGuard::new(identity.node_id());
        let self_profile = MeshDeviceProfile::new_self(identity.node_id(), local_virtual_ip);
        Self {
            identity,
            network,
            local_virtual_ip,
            peers: VecMap::new(),
            shields_up: false,
            self_profile,
            peer_profiles: VecMap::new(),
            acl: PortExposureAcl::default(),
            subnets: SubnetRouterTable::default(),
            subnet_guard,
            ipam,
            magic_dns: MagicDnsResolver::new(),
            exit_node: None,
            serve_rules: Vec::new(),
            debouncer: LinkSwitchDebouncer::new("en0", Duration::from_millis(1500)),
            qos_scheduler: QosPacketScheduler::default(),
            companion: MobileCompanionConfig::default(),
            liquid,
            relay_pool,
            sovereign,
        }
    }

    /// Construct a `MeshEngine` backed by a persisted `SovereignPairManager` and its `PeerIdentity`.
    pub fn from_sovereign(
        identity: PeerIdentity,
        sovereign: SovereignPairManager,
        network: MeshNetworkConfig,
    ) -> Self {
        let mut engine = Self::new(identity, network);
        engine.sovereign = sovereign;
        let trusted = engine.sovereign.list_trusted();
        for peer in &trusted {
            engine.sync_trusted_peer_runtime(peer);
        }
        engine
    }

    pub fn identity(&self) -> &PeerIdentity {
        &self.identity
    }

    pub fn network(&self) -> &MeshNetworkConfig {
        &self.network
    }

    pub fn upsert_peer(&mut self, peer: MeshPeerRecord) {
        self.peers.insert(peer.identity.node_id.clone(), peer);
    }

    pub fn remove_peer(&mut self, node_id: &str) -> bool {
        self.peers.remove(node_id).is_some()
    }

    pub fn set_peer_truth(
        &mut self,
        node_id: &str,
        truth: MeshLinkTruth,
        rtt_ms: Option<u32>,
    ) -> bool {
        if let Some(p) = self.peers.get_mut(node_id) {
            p.link_truth = truth;
            p.last_rtt_ms = rtt_ms;
            true
        } else {
            false
        }
    }

    pub fn list_peers(&self) -> Vec<MeshPeerRecord> {
        self.peers.values().cloned().collect()
    }

    pub fn expose_port(
        &mut self,
        port: u16,
        allowed_peers: Vec<String>,
        label: impl Into<String>,
        allow_high_risk: bool,
    ) -> Result<PortExposureRule, Error> {
        self.acl
            .allow_port(port, allowed_peers, label, allow_high_risk)
    }

    /// Enable or disable Stealth Mode (`shields_up`) on the local self device.
    /// Blocks all incoming peer-initiated connections while allowing outbound connections.
    pub fn set_shields_up(&mut self, enabled: bool) {
        self.shields_up = enabled;
        self.self_profile.shields_up = enabled;
    }

    /// Evaluate inbound peer authorization enforcing Stealth Mode (`shields_up`) before ACL lookup.
    pub fn authorize_inbound_peer(
        &self,
        port: u16,
        peer_node_id: &str,
    ) -> Result<&PortExposureRule, Error> {
        if self.shields_up {
            return Err(Error::new(
                std::io::ErrorKind::PermissionDenied,
                "stealth mode (shields_up) blocks incoming peer-initiated connections",
            ));
        }
        self.acl.authorize(port, peer_node_id)
    }

    /// Update metadata, circle memberships, LAN IPs, exit-node, subnet sharing, or stealth mode
    /// on the self device (`id == "self"` or local node ID) or a paired peer device.
    pub fn update_device_profile(
        &mut self,
        id: &str,
        patch: MeshDevicePatch,
    ) -> Result<MeshDeviceProfile, Error> {
        let trimmed = id.trim();
        let is_self = trimmed.eq_ignore_ascii_case("self") || trimmed == self.identity.node_id();
        if is_self {
            self.self_profile.apply_patch(patch)?;
            self.shields_up = self.self_profile.shields_up;
            return Ok(self.self_profile.clone());
        }
        let known_peer = self.peers.contains_key(trimmed)
            || self
                .sovereign
                .list_trusted()
                .iter()
                .any(|p| p.peer_id == trimmed);
        if !known_peer && !self.peer_profiles.contains_key(trimmed) {
            return Err(Error::new(
                std::io::ErrorKind::NotFound,
                format!("mesh device '{trimmed}' not found"),
            ));
        }
        let mut profile = self
            .peer_profiles
            .get(trimmed)
            .cloned()
            .unwrap_or_else(|| MeshDeviceProfile::new_peer(trimmed, trimmed));
        profile.apply_patch(patch)?;
        self.peer_profiles
            .insert(trimmed.to_string(), profile.clone());
        Ok(profile)
    }

    /// Set or clear the global custom relay URL in `RelayPool`.
    pub fn set_custom_relay(
        &mut self,
        url: Option<&str>,
        region: Option<&str>,
    ) -> Result<Option<String>, Error> {
        self.relay_pool.clear_custom_relays();
        let cleaned = url.map(str::trim).filter(|s| !s.is_empty());
        if let Some(u) = cleaned {
            let reg = region
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("custom");
            self.relay_pool.add_custom_relay(u, reg)?;
            Ok(Some(u.to_string()))
        } else {
            Ok(None)
        }
    }

    pub fn observe_interface(&mut self, iface: &str, now: Instant) -> LinkSwitchEvent {
        self.debouncer.observe(iface, now)
    }

    /// Compute end-state truth across active peers (never fabricates green status without verified links).
    pub fn overall_truth(&self) -> MeshLinkTruth {
        if self.peers.is_empty() {
            return MeshLinkTruth::PendingVerify;
        }
        if self
            .peers
            .values()
            .any(|p| p.link_truth == MeshLinkTruth::DirectVerified)
        {
            return MeshLinkTruth::DirectVerified;
        }
        if self
            .peers
            .values()
            .any(|p| p.link_truth == MeshLinkTruth::RelayedVerified)
        {
            return MeshLinkTruth::RelayedVerified;
        }
        if self
            .peers
            .values()
            .any(|p| p.link_truth == MeshLinkTruth::Connecting)
        {
            return MeshLinkTruth::Connecting;
        }
        if self
            .peers
            .values()
            .any(|p| p.link_truth == MeshLinkTruth::PendingVerify)
        {
            return MeshLinkTruth::PendingVerify;
        }
        MeshLinkTruth::Degraded
    }

    pub fn status_snapshot(&self) -> MeshStatusSnapshot {
        let mut subnet_routes = self.subnets.list();
        for approved in self.subnet_guard.list_approved() {
            let exists = subnet_routes
                .iter()
                .any(|r| r.cidr == approved.cidr && r.gateway_peer_id == approved.gateway_peer_id);
            if !exists {
                subnet_routes.push(SubnetRoute {
                    cidr: approved.cidr,
                    gateway_peer_id: approved.gateway_peer_id,
                    metric: approved.metric,
                    verified: true,
                });
            }
        }
        MeshStatusSnapshot {
            network_name: self.network.network_name.clone(),
            magic_dns_suffix: self.network.magic_dns_suffix.clone(),
            local_node_id: self.identity.node_id().to_string(),
            local_pubkey_fingerprint: self.identity.pubkey_fingerprint().to_string(),
            local_virtual_ip: self.local_virtual_ip,
            overall_truth: self.overall_truth(),
            active_interface: self.debouncer.active_interface().to_string(),
            suppressed_link_flickers: self.debouncer.suppressed_flickers(),
            peer_count: self.peers.len(),
            exposed_ports: self.acl.rules(),
            subnet_routes,
            exit_node: self.exit_node.clone(),
            companion_mode: self.companion.clone(),
            shields_up: self.shields_up,
            self_device_name: self.self_profile.name.clone(),
            custom_relay_url: self.relay_pool.custom_relay_url(),
        }
    }
}
