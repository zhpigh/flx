//! `flx-mesh` — Zero-Config Universal P2P Mesh Engine (Apache-2.0).
//!
//! Combines Tailscale-style simplicity with EasyTier-style decentralized zero-account sovereignty:
//! - Sovereign Ed25519 identity (`flx://peer/<pubkey_hex>`) + deterministic `100.64.0.0/10` IPAM
//! - Embedded MagicDNS (`<device>.flx` + reverse PTR) + fail-closed LPM Subnet Router
//! - Multi-STUN concurrent NAT classifier + Symmetric Birthday-Paradox punch + UPnP/NAT-PMP/PCP
//! - Trust-circle Peer-Assisted Auto-Relay + ultra-light stateless DERP-equivalent `MeshRelayServer`
//! - Anti-ISP UDP QoS throttling auto-switch + debounced link-switch events (`emo`)
//! - Exit Node, Serve/Funnel, `PortExposureAcl` + verified peer fingerprint passthrough (`mgo`)
//! - `PeerDrop` end-to-end encrypted chunked file transfer
//! - Anti-Head-of-Line-Blocking Multi-QoS isolated scheduler (`mgo` + `sen` + `ori` + `emo`)
//! - Mobile zero-extra-permission loopback/UDS companion mode

pub mod circle;
pub mod derp_client;
pub mod derp_relay;
pub mod derp_state;
pub mod device_meta;
pub mod discovery;
pub mod engine;
pub mod fec;
pub mod icmp_tunnel;
pub mod identity;
pub mod ipam;
pub mod link_core;
pub mod liquid;
mod liquid_eval;
pub mod liquid_graph;
mod liquid_status;
pub mod liquid_types;
pub mod magic_dns;
pub mod magic_dns_wire;
pub mod multipath;
pub mod multipath_transport;
pub mod multipath_wire;
pub mod nat;
pub mod nat_birthday;
pub mod nat_traversal;
pub mod nearby;
mod nearby_wire;
pub mod onion;
mod onion_wire;
pub mod ori_crdt_sync;
pub mod pairing;
pub mod path_probe;
pub mod peer_drop;
pub mod peer_relay;
mod peer_relay_wire;
pub mod port_mapping;
pub mod primitives;
pub mod qos;
pub mod qos_lanes;
pub mod ratchet;
pub mod ratchet_kdf;
pub mod ratchet_wire;
pub mod relay;
pub mod relay_hub;
pub mod relay_pool;
pub mod relay_state;
pub mod replay;
pub mod roam_keepalive;
pub mod roaming;
pub mod sovereign;
pub mod stun_client;
pub mod subnet_router;
pub mod transfer;
pub mod zero_config;
pub mod zero_vps;

pub use circle::{
    BridgeRule, CircleError, CircleExitCandidate, CircleExitFailover, CircleExitVerdict,
    CircleManager, CirclePeer, CircleRootKey, CircleView, CrossCircleDenyReason,
    CrossCircleVerdict, ExitDenyReason, ExitFailoverEvent, ExitFailoverReason, IsolationPolicy,
    MAX_BRIDGE_RULES, MAX_CIRCLE_DISPLAY_NAME_LEN, MAX_CIRCLE_SLUG_LEN, MAX_CIRCLE_SUBNET_SLOT,
    MAX_CIRCLES, MAX_EXIT_FAILOVER_EVENTS, MAX_PEERS_PER_CIRCLE, MIN_CIRCLE_SUBNET_SLOT,
    PERSONAL_CIRCLE_DISPLAY_NAME, PERSONAL_CIRCLE_ID, PERSONAL_CIRCLE_SLOT, VpnSharePolicy,
    VpnShareVerdict, allocate_circle_subnet_slot, build_circle_peer_fqdn, circle_dns_suffix,
    circle_gateway_ip, circle_subnet_cidr, derive_circle_peer_ip, validate_circle_slug,
};
pub use derp_client::DerpRelayClient;
pub use derp_relay::MeshRelayServer;
pub use derp_state::{
    DERP_MAGIC, DerpClientState, DerpFrame, MAX_DERP_FRAME_BYTES, MeshRelayServerConfig,
    MeshRelayServerStats, open_derp_payload, seal_derp_payload,
};
pub use device_meta::{
    MAX_DEVICE_NAME_LEN, MAX_DEVICE_SUBNET_CIDRS, MeshDevicePatch, MeshDeviceProfile,
};
pub use discovery::{
    DEFAULT_DISCOVERY_UDP_PORT, DEFAULT_MULTICAST_GROUP_V4, DEFAULT_PEER_TTL_MS, DiscoveredLanPeer,
    LanAnnounceFrame, LanDiscoveryService, LanPeerRegistry, MAX_ANNOUNCE_DATAGRAM_BYTES,
    MAX_DISCOVERED_PEERS, MAX_DISCOVERY_PPS_GLOBAL, MAX_DISCOVERY_PPS_PER_IP, MAX_PEERS_PER_IP,
    bind_dynamic_transfer_port, encode_announce_datagram,
};
pub use engine::{MeshEngine, MeshLinkTruth, MeshPeerRecord, MeshStatusSnapshot};
pub use fec::{
    DEFAULT_FEC_DATA_SHARDS, DEFAULT_FEC_MAX_BLOCK_BYTES, DEFAULT_FEC_MAX_INFLIGHT_BLOCKS,
    DEFAULT_FEC_PARITY_SHARDS, FecBlockDecoder, FecBlockEncoder, FecDecoderStats, FecError,
    FecShard, REALTIME_FEC_DEFAULT_DATA_SHARDS, REALTIME_FEC_MAX_DATA_SHARDS,
    REALTIME_FEC_MAX_PARITY_SHARDS, REALTIME_FEC_MAX_REDUNDANCY_BPS, REALTIME_FEC_MAX_SHARD_BYTES,
    REALTIME_FEC_MIN_DATA_SHARDS, REALTIME_FEC_WIRE_MAGIC, RealtimeFecCodec, RealtimeFecDatagram,
    RealtimeFecError, RealtimeFecProfile, gf_inv, gf_mul,
};
pub use flx_proto::{
    HYBRID_PQ_TRANSCRIPT_DOMAIN, HYBRID_PQ_VERSION, HybridClientFinish, HybridClientHello,
    HybridClientState, HybridPqError, HybridPqHandshake, HybridPqPolicy, HybridServerHello,
    HybridServerPending, HybridSessionKeys, HybridStaticIdentity, MLKEM768_CT_LEN, MLKEM768_DK_LEN,
    MLKEM768_EK_LEN, MLKEM768_SS_LEN, MlKem768Ciphertext, MlKem768DecapKey, MlKem768EncapKey,
    MlKem768Provider, MlKem768SharedSecret, PureRustMlKem768,
};
pub use icmp_tunnel::{
    DEFAULT_ICMP_NAT_TTL, DEFAULT_MESH_ICMP_FAILOVER_MS, ICMP_ECHO_REPLY, ICMP_ECHO_REQUEST,
    IcmpEchoForwarder, IcmpNatEntry, IcmpNatKey, IcmpSnatTable, Ipv4IcmpEcho, LanHostIcmpResponder,
    MAX_ICMP_NAT_ENTRIES, MAX_MESH_ICMP_FAILOVER_MS, MESH_L3_MAGIC, MESH_UDP_PING_MAGIC,
    MESH_UDP_PONG_MAGIC, MeshIcmpPath, MeshIcmpPeer, MeshIcmpPingResult, MeshIcmpTelemetry,
    MeshIcmpTransportConfig, OsUnprivilegedIcmpForwarder, TlsDerpReader, TlsDerpWriter,
    TlsMeshRelayServer, UdpLanIcmpForwarder, build_echo_reply_for_request, build_ipv4_icmp_echo,
    connect_tls_derp_relay, decode_udp_probe, encode_udp_probe, open_mesh_l3_packet,
    parse_ipv4_icmp_echo, rewrite_ipv4_icmp_nat, seal_mesh_l3_packet, verify_ipv4_icmp_checksums,
};
pub use identity::{
    MeshNetworkConfig, PeerIdentity, PublicPeerIdentity, UniversalMeshProvider,
    compute_pubkey_fingerprint, decode_hex, encode_hex, verify_peer_signature,
};
pub use ipam::{
    CGNAT_BASE_V4, CGNAT_PREFIX_LEN, CGNAT_RESERVED_MAGIC_DNS_IP, IpAllocation, IpamError,
    MAX_IPAM_PROBE_ATTEMPTS, VirtualIpAllocator, derive_deterministic_cgnat_v4,
    is_valid_cgnat_host_ip,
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
pub use magic_dns::{
    MAGIC_DNS_TLD, MAX_DNS_LABEL_LEN, MAX_FQDN_LEN, MagicDnsError, MagicDnsRecord,
    MagicDnsResolver, MagicDnsRouteQuery, format_ipv4_ptr, normalize_device_slug, parse_ipv4_ptr,
};
pub use magic_dns_wire::build_dns_query_packet;
pub use multipath::{
    DEFAULT_FAILOVER_TIMEOUT_MS, DEFAULT_MAX_CONSECUTIVE_LOSSES, FailoverEvent, FailoverReason,
    MAX_FAILOVER_HISTORY, MAX_MULTIPATH_PAYLOAD_BYTES, MAX_REORDER_BYTES, MAX_REORDER_WINDOW,
    MULTIPATH_MAGIC, MULTIPATH_TAG_LEN, MultipathConfig, MultipathError, MultipathFrame,
    MultipathFrameKind, MultipathLeg, MultipathReceiver, MultipathSession, PathKind, PathRole,
};
pub use multipath_transport::{FaultableUdpPath, MultipathUdpPeer, send_with_zero_drop_failover};
pub use nat::{
    DiscoFrame, IceCandidate, IceCandidateKind, NatPortMapping, NatPortMappingProto, StunPacket,
    rank_ice_candidates,
};
pub use nat_birthday::{
    BirthdayPunchConfig, BirthdayPunchOutcome, birthday_paradox_udp_punch,
    generate_birthday_candidate_ports,
};
pub use nat_traversal::{
    CircleBorrowFallback, ConcurrentStunReport, DeliveredTraversalFrame, DetailedNatType,
    DoubleSymmetricConfig, DoubleSymmetricPeer, DoubleSymmetricPeerTelemetry,
    DoubleSymmetricSession, DoubleSymmetricTelemetry, MAX_PORT_MAPPING_LEASE_SECS,
    MAX_PORT_MAPPING_PROBE_TIMEOUT, MAX_PREDICTED_PORTS_PER_ROUND, MAX_PREDICTED_PUNCH_ROUNDS,
    MAX_TOTAL_PUNCH_PROBES, MAX_TRAVERSAL_DATAGRAM_BYTES, MAX_TRAVERSAL_PAYLOAD_BYTES,
    MIN_PORT_MAPPING_LEASE_SECS, NAT_GATEWAY_ENVELOPE_LEN, NAT_GATEWAY_ENVELOPE_MAGIC,
    NAT_TRAVERSAL_AEAD_TAG_LEN, NAT_TRAVERSAL_HEADER_LEN, NAT_TRAVERSAL_MAGIC,
    NAT_TRAVERSAL_VERSION, NatMappingBehavior, NatPmpMapResponse, NatPmpResultCode,
    NatStridePattern, NatTraversalError, NatTraversalFrame, NatTraversalFrameKind, PcpMapResponse,
    PcpResultCode, PeerPunchTarget, PortMappingLease, PortMappingLeaseManager,
    PortMappingProbeOutcome, PortPredictionBudget, PunchRole, STUN_ATTR_CHANGE_REQUEST,
    StunObservation, SymmetricPortPredictor, TraversalRelayHeader, TraversalSendReceipt,
    TraversalSocket, TraversalTransportPath, classify_detailed_nat, compute_predicted_port_window,
    decode_gateway_frame, decode_nat_pmp_udp_response_detailed, decode_pcp_map_response_detailed,
    decode_stun_change_request, derive_traversal_circle_tag, encode_gateway_frame,
    encode_nat_pmp_udp_response, encode_pcp_map_response, encode_stun_change_request,
    infer_port_stride, peek_traversal_relay_header, probe_stun_concurrent,
    probe_stun_ordered_socket, probe_stun_with_filtering,
};
pub use nearby::{
    DEFAULT_NEARBY_TTL_MS, DiscoveredNearbyDevice, LocalNearbyIdentity, MAX_NEARBY_BEACON_BYTES,
    MAX_NEARBY_DEVICES, NEARBY_BEACON_MAGIC, NEARBY_DISCOVERY_UDP_PORT, NEARBY_MULTICAST_GROUP_V4,
    NearbyDiscoveryService, NearbyError, current_nearby_os_type, derive_sas_code,
    derive_sas_code_hex, seal_nearby_beacon,
};
pub use onion::{
    MAX_ONION_HOPS, MIN_ONION_HOPS, ONION_HEADER_LEN, ONION_VERSION, OnionError, OnionHopSpec,
    OnionNodeKeypair, OnionPacket, OnionRouter, PeelOutcome,
};
pub use ori_crdt_sync::{
    DEFAULT_MAX_CLOCK_DRIFT_MS, HlcClock, HlcTimestamp, MAX_ORI_ENTRY_KEY_BYTES,
    MAX_ORI_SYNC_FRAME_BYTES, ORI_FRAME_DOMAIN_PREFIX, ORI_MAC_DOMAIN_PREFIX, ORI_SYNC_SCHEMA_V1,
    OriCrdtDelta, OriCrdtEntry, OriCrdtStore, OriEntryPayload, OriNamespace, OriStoreSnapshot,
    OriSyncChannel, OriSyncError, OriSyncFrame, OriSyncKey, OriSyncStats, SyncActorRole,
    VaultCiphertext, VaultSecretBytes, derive_keyed_owner_tag, derive_owner_tag,
};
pub use pairing::{
    CreatedPairing, DEFAULT_PAIRING_TOKEN_BYTES, MAX_PAIRING_TTL_SECS, MIN_PAIRING_TOKEN_BYTES,
    PairingError, PairingTokenRecord, ParsedPairing, RelayTokenRegistry, create_pairing_uri,
    derive_group_verifier, derive_group_wire_auth, derive_pair_fingerprint,
    derive_relay_credentials, derive_routing_tag, derive_server_verifier, derive_wire_auth,
    parse_pairing_uri, validate_relay_url,
};
pub use path_probe::{
    CONTROL_WIRE_HEADER_LEN, CONTROL_WIRE_MAGIC, ControlFrame, ControlSendReceipt,
    ControlWireFrame, ControlWireKind, DeliveredControlFrame, DirectUpgradeConfig,
    DirectUpgradeTelemetry, FaultableDirectUdpProxy, LAN_DIRECT_MAX_LOSS_BPS,
    LAN_DIRECT_MAX_RTT_US, MAX_CONTROL_PAYLOAD_BYTES, PathProbeError, PathProbeObservation,
    PathSwitchConfig, PathSwitchDecision, PathSwitchEngine, PathSwitchTelemetry, PathTier,
    RelayDirectUpgradeSession, UDP_PROBE_MAGIC, UDP_PROBE_PACKET_LEN, UdpControlPeer,
    UdpPathProber, UdpProbeKind, UdpProbePacket, UdpProbeResponder, UdpProbeSample, UdpProbeStats,
};
pub use peer_drop::{PeerDropConfig, PeerDropReceipt, peer_drop_recv, peer_drop_send};
pub use peer_relay::{
    MAX_PEER_RELAY_PAYLOAD, PEER_RELAY_ACK_MAGIC, PEER_RELAY_AUTH_REG_LEN, PEER_RELAY_MAGIC,
    PEER_RELAY_REG_MAGIC, PeerAssistedRelayNode, PeerRelayCandidate, PeerRelayConfig,
    PeerRelayEnvelope, PeerRelayStats, encode_peer_relay_register, select_peer_relay_helper,
};
pub use port_mapping::{
    PCP_MAP_PACKET_LEN, PCP_OPCODE_MAP, PCP_PROTO_TCP, PCP_PROTO_UDP, PCP_VERSION, PcpMapRequest,
    build_upnp_add_port_mapping_soap, decode_pcp_map_response, encode_pcp_map_request,
    parse_upnp_external_ip_soap, parse_upnp_ssdp_location, probe_best_port_mapping,
    probe_pcp_mapping,
};
pub use primitives::{
    ExitNodeConfig, HIGH_RISK_DEFAULT_DENIED_PORTS, InboundPeerContext, MobileCompanionConfig,
    PortExposureAcl, PortExposureRule, ServeFunnelRule, SubnetRoute, SubnetRouterTable,
    accept_authenticated_mesh_port, connect_authenticated_mesh_port,
};
pub use qos::{
    DEFAULT_ANTI_STARVATION_BURST, DEFAULT_CONTROL_LANE_CAP, QosPacket, QosPacketScheduler,
    QosSchedulerStats,
};
pub use qos_lanes::{
    DEFAULT_CONTROL_QUEUE_CAP, FourLanePolicy, FourLaneQosScheduler, FourLaneTelemetry,
    LaneLatencySummary, QosLane, TimedQosPacket,
};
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
pub use roam_keepalive::{
    CandidatePathKind, CandidatePathSpec, DEFAULT_DTN_MAX_BYTES, DEFAULT_DTN_MAX_FRAMES,
    DtnEnqueueOutcome, DtnOutageQueue, DtnPriority, DtnQueueConfig, DtnQueueStats, DtnQueuedFrame,
    MAX_ROAM_PAYLOAD_BYTES, MultipathDeliveredFrame, MultipathDtnConfig, MultipathDtnPeer,
    MultipathDtnSession, MultipathDtnTelemetry, PathHealthSnapshot, ROAM_WIRE_HEADER_LEN,
    ROAM_WIRE_MAC_LEN, ROAM_WIRE_MAGIC, ROAM_WIRE_VERSION, RoamControlReceipt, RoamError,
    RoamFrameKind, RoamKeepaliveConfig, RoamKeepaliveSession, RoamKeepaliveTelemetry, RoamPathSlot,
    RoamPeerTelemetry, RoamUdpPeer, RoamWireFrame, bind_ephemeral_loopback_udp,
    derive_roam_circle_tag,
};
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
pub use subnet_router::{
    AdvertisedSubnetRoute, MAX_SUBNET_ROUTES, SubnetApprovalState, SubnetRouteDecision,
    SubnetRouteGuard, SubnetRouterError,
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
pub use zero_vps::{
    DEFAULT_SERVERLESS_RELAY_URLS, DEFAULT_ZERO_VPS_STUN_SERVERS, LocalMqttTestBroker,
    MAX_MQTT_PACKET_BYTES, MqttPacket, ObservedBrokerPublish, PunchProbePayload,
    RelayInboundMessage, RendezvousAnnouncement, ServerlessRelayClient, SocketProtectFn,
    ZERO_VPS_FRAME_VERSION, ZERO_VPS_KIND_L3_PACKET, ZERO_VPS_KIND_PUNCH_PING,
    ZERO_VPS_KIND_PUNCH_PONG, ZERO_VPS_KIND_RENDEZVOUS, ZeroVpsCircleCrypto, ZeroVpsMeshSession,
    ZeroVpsPeerStatus, ZeroVpsPingResult, ZeroVpsSessionConfig, ZeroVpsTransportStatus,
    ZeroVpsTransportTier, bind_protected_udp, build_pinned_tls_config, build_public_tls_config,
    compute_ws_accept, connect_protected_tcp, connect_serverless_relay_pool, decode_mqtt_body,
    decode_ntfy_ws_message, discover_global_ipv6, discover_physical_ipv4, encode_connect,
    encode_disconnect, encode_ntfy_http_post, encode_pingreq, encode_publish_qos0,
    encode_remaining_len, encode_subscribe, is_global_unicast_ipv6, is_virtual_tun_ipv4,
    load_os_root_certs, probe_public_stun_parallel, read_mqtt_packet, ws_client_handshake,
    ws_read_frame, ws_write_frame,
};
