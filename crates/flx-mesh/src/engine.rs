//! Stateful `MeshEngine`, live peer records, link-truth state machine, and status snapshot.

use std::collections::BTreeMap;
use std::io::Error;
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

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
}

/// Stateful `flx-mesh` engine embedded in `flx-daemon` and standalone tools.
#[derive(Debug)]
pub struct MeshEngine {
    pub(crate) identity: PeerIdentity,
    pub(crate) network: MeshNetworkConfig,
    pub(crate) local_virtual_ip: IpAddr,
    pub(crate) peers: BTreeMap<String, MeshPeerRecord>,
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
        Self {
            identity,
            network,
            local_virtual_ip,
            peers: BTreeMap::new(),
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
        }
    }
}
