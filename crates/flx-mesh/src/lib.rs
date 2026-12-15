//! `flx-mesh` — Zero-Config Universal P2P Mesh Engine (Apache-2.0).
//!
//! Combines Tailscale-style simplicity with EasyTier-style decentralized zero-account sovereignty:
//! - Sovereign Ed25519 identity (`flx://peer/<pubkey_hex>`) + deterministic `100.64.0.0/10` CGNAT
//! - RFC 5389 STUN + UPnP/NAT-PMP/PCP + RFC 8445 IPv6-first ICE + Disco + 443 encrypted relay
//! - Anti-ISP UDP QoS throttling auto-switch + debounced link-switch events (`emo`)
//! - Subnet Router, Exit Node, Serve/Funnel, `PortExposureAcl` + verified peer fingerprint passthrough (`mgo`)
//! - `PeerDrop` end-to-end encrypted chunked file transfer
//! - Anti-Head-of-Line-Blocking Multi-QoS isolated scheduler (`mgo` + `sen` + `ori` + `emo`)
//! - Mobile zero-extra-permission loopback/UDS companion mode

pub mod discovery;
pub mod fec;
mod fec_gf256;
pub mod identity;
pub mod liquid;
mod liquid_eval;
pub mod liquid_graph;
mod liquid_status;
pub mod liquid_types;
pub mod nat;
pub mod onion;
mod onion_wire;
pub mod pairing;
pub mod peer_drop;
pub mod primitives;
pub mod qos;
pub mod ratchet;
pub mod ratchet_kdf;
pub mod ratchet_wire;
pub mod relay;
pub mod relay_hub;
pub mod relay_pool;
pub mod relay_state;
pub mod replay;
pub mod roaming;
pub mod sovereign;
pub mod stun_client;
pub mod transfer;
pub mod zero_config;

use std::collections::BTreeMap;
use std::io::Error;
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

pub use discovery::{
    DEFAULT_DISCOVERY_UDP_PORT, DEFAULT_MULTICAST_GROUP_V4, DEFAULT_PEER_TTL_MS, DiscoveredLanPeer,
    LanAnnounceFrame, LanDiscoveryService, LanPeerRegistry, MAX_ANNOUNCE_DATAGRAM_BYTES,
    MAX_DISCOVERED_PEERS, MAX_DISCOVERY_PPS_GLOBAL, MAX_DISCOVERY_PPS_PER_IP, MAX_PEERS_PER_IP,
    bind_dynamic_transfer_port, encode_announce_datagram,
};
pub use fec::{
    DEFAULT_FEC_DATA_SHARDS, DEFAULT_FEC_MAX_BLOCK_BYTES, DEFAULT_FEC_MAX_INFLIGHT_BLOCKS,
    DEFAULT_FEC_PARITY_SHARDS, FecBlockDecoder, FecBlockEncoder, FecDecoderStats, FecError,
    FecShard, gf_inv, gf_mul,
};
pub use identity::{
    MeshNetworkConfig, PeerIdentity, PublicPeerIdentity, UniversalMeshProvider,
    compute_pubkey_fingerprint, decode_hex, encode_hex, verify_peer_signature,
};
pub use liquid::{
    DEFAULT_HYSTERESIS_MARGIN_BPS, DEFAULT_MIN_HOLD_MS, DestinationPin, EgressAdvertisement,
    EgressTruth, LinkMetrics, LiquidAlternative, LiquidEdge, LiquidMedium, LiquidMeshEngine,
    LiquidPeerNode, LiquidRouteDecision, LiquidRouteKind, LiquidStatusSnapshot, MAX_LIQUID_HOPS,
    OverlayPath, ShareEgressPolicy, TargetProbeMetric, UntrustedPeerDto, UpstreamProxyCandidate,
};
pub use liquid_graph::{
    combine_loss_bps, find_best_overlay_path, find_best_target_metric, resolve_egress_for_target,
    score_path,
};
pub use nat::{
    DiscoFrame, IceCandidate, IceCandidateKind, NatPortMapping, NatPortMappingProto, StunPacket,
    rank_ice_candidates,
};
pub use onion::{
    MAX_ONION_HOPS, MIN_ONION_HOPS, ONION_HEADER_LEN, ONION_VERSION, OnionError, OnionHopSpec,
    OnionNodeKeypair, OnionPacket, OnionRouter, PeelOutcome,
};
pub use pairing::{
    CreatedPairing, DEFAULT_PAIRING_TOKEN_BYTES, MAX_PAIRING_TTL_SECS, MIN_PAIRING_TOKEN_BYTES,
    PairingError, PairingTokenRecord, ParsedPairing, RelayTokenRegistry, create_pairing_uri,
    derive_group_verifier, derive_group_wire_auth, derive_pair_fingerprint,
    derive_relay_credentials, derive_routing_tag, derive_server_verifier, derive_wire_auth,
    parse_pairing_uri, validate_relay_url,
};
pub use peer_drop::{PeerDropConfig, PeerDropReceipt, peer_drop_recv, peer_drop_send};
pub use primitives::{
    ExitNodeConfig, HIGH_RISK_DEFAULT_DENIED_PORTS, InboundPeerContext, MobileCompanionConfig,
    PortExposureAcl, PortExposureRule, ServeFunnelRule, SubnetRoute, SubnetRouterTable,
    accept_authenticated_mesh_port, connect_authenticated_mesh_port,
};
pub use qos::{QosPacket, QosPacketScheduler, QosSchedulerStats};
pub use ratchet::{
    DEFAULT_REKEY_INTERVAL_FRAMES, MAX_LOCAL_DH_HISTORY, MAX_SKIPPED_FRAME_KEYS, NonceCounter96,
    RATCHET_HEADER_LEN, RATCHET_VERSION, RatchetConfig, RatchetError, RatchetFrame, RatchetHeader,
    RatchetKeyPair, RatchetStats, SecretKey32, StreamRatchet,
};
pub use relay::{
    LocalMeshRelay, LocalStunServer, MeshRelayClient, RelayConfig, RelayStats,
    probe_stun_reflexive_addr,
};
pub use relay_pool::{
    DEFAULT_PUBLIC_RELAY_URLS, RelayEndpointKind, RelayPool, RelayPoolEntry,
    extract_relay_host_port, probe_relay_tcp_rtt,
};
pub use replay::{REPLAY_WINDOW_BITS, ReplayError, ReplayWindow, ReplayWindowTable};
pub use roaming::{LinkSwitchDebouncer, LinkSwitchEvent, UdpQosMonitor, probe_direct_disco};
pub use sovereign::{
    MAX_PENDING_PAIR_REQUESTS, MAX_TRUSTED_PEERS, ParsedPermanentCode, PeerLifecycleState,
    PendingPairRequestView, PermanentPairingView, SovereignPairManager, TrustedPeerView,
    derive_short_code, format_permanent_uri, normalize_short_code, parse_permanent_code,
};
pub use stun_client::{
    DEFAULT_PUBLIC_STUN_SERVERS, NatType, StunProbeReport, StunServerSpec, build_upnp_ssdp_msearch,
    classify_nat_type, coordinate_udp_hole_punch, decode_nat_pmp_udp_response,
    encode_nat_pmp_udp_request, is_globally_routable_ip, probe_nat_pmp_mapping, probe_stun_cluster,
};
pub use transfer::{
    ALLOWED_CHUNK_SIZES_BYTES, CHUNK_SLICE_BYTES, ChunkBitmap, DEFAULT_CHUNK_SIZE_BYTES,
    DEFAULT_PARALLEL_LANES, HASH_BATCH_MAX_COUNT, HighPriorityGuard, MAX_CHUNK_SIZE_BYTES,
    MAX_CONNS_PER_IP, MAX_GLOBAL_CONNS, MAX_PARALLEL_LANES, MAX_PART_META_BYTES,
    MAX_REL_PATH_BYTES, MAX_REL_PATH_DEPTH, MAX_SERVER_SESSIONS, MAX_STREAM_BUFFER_BYTES,
    MAX_TRANSFER_CHUNKS, MAX_TRANSFER_FILES, MAX_WIRE_OFFER_CHUNKS, MIN_CHUNK_SIZE_BYTES,
    ROOT_HASH_DOMAIN_PREFIX, SERVER_SESSION_IDLE_TIMEOUT, SOVEREIGN_TRANSFER_SCHEMA_V1,
    SovereignTransferReceipt, SovereignTransferServer, TransferCarrier, TransferClientConfig,
    TransferError, TransferFileEntry, TransferManifest, TransferPartReceiver, TransferQosArbiter,
    TransferResumePlan, TransferState, TransferStatusView, UntrustedTransferFileDto,
    UntrustedTransferManifestDto, build_manifest_from_sandbox_file, build_resume_plan,
    compute_blake3_root, decode_hash_batch, encode_hash_batch, ensure_confined_parent_dirs,
    expected_chunk_len, is_forbidden_bidi_or_format, is_valid_chunk_size,
    open_regular_file_nofollow, resolve_confined_path, resolve_owner_isolated_root,
    send_sandbox_file, validate_blake3_hex, validate_safe_rel_path, validate_transfer_id,
    verify_all_ancestors_no_symlink,
};
pub use zero_config::{
    TierAttempt, TraversalTier, ZeroConfigConfig, ZeroConfigConnectResult, ZeroConfigConnector,
};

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
    identity: PeerIdentity,
    network: MeshNetworkConfig,
    local_virtual_ip: IpAddr,
    peers: BTreeMap<String, MeshPeerRecord>,
    pub acl: PortExposureAcl,
    pub subnets: SubnetRouterTable,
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
        Self {
            identity,
            network,
            local_virtual_ip,
            peers: BTreeMap::new(),
            acl: PortExposureAcl::default(),
            subnets: SubnetRouterTable::default(),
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
            subnet_routes: self.subnets.list(),
            exit_node: self.exit_node.clone(),
            companion_mode: self.companion.clone(),
        }
    }
}
