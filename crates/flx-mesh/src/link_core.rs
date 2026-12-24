//! `flx-link-core` — Zero-UI L1 Sovereign Interconnect, Crypto, Sync & Multi-Circle Isolation Facade.
//!
//! Compile-time single source of truth exported by `flx` for zero-duplication reuse across
//! sibling sovereign planes (`emo`, `mgo`, `ori`, `sen`, `jvs`) without pulling any UI layer
//! or violating the strict 9-crate one-way DAG.
//!
//! For runtime UDS daemon reuse (zero duplicate background processes when `flx` daemon is
//! already running), pair this facade with `flx_daemon::link_core::LinkCoreClient`.

/// Stable API contract version for the `flx-link-core` L1 reuse boundary.
pub const LINK_CORE_API_VERSION: &str = "flx.link.core.v0.1";

/// Authoritative `sovereign.transfer.v1` schema version.
pub const SCHEMA_TRANSFER_V1: &str = crate::transfer::SOVEREIGN_TRANSFER_SCHEMA_V1;

/// Authoritative `ori.crdt.sync.v1` schema version.
pub const SCHEMA_ORI_CRDT_SYNC_V1: &str = crate::ori_crdt_sync::ORI_SYNC_SCHEMA_V1;

/// Authoritative `sovereign.feedback.v1` schema version.
pub const SCHEMA_FEEDBACK_V1: &str = flx_core::FEEDBACK_SCHEMA_VERSION;

/// Sovereign Ed25519 peer identity and permanent pairing lifecycle primitives.
pub mod identity {
    pub use crate::identity::{
        MeshNetworkConfig, PeerIdentity, PublicPeerIdentity, UniversalMeshProvider,
        compute_pubkey_fingerprint, decode_hex, encode_hex, verify_peer_signature,
    };
    pub use crate::ipam::{
        CGNAT_BASE_V4, CGNAT_PREFIX_LEN, IpAllocation, VirtualIpAllocator,
        derive_deterministic_cgnat_v4,
    };
    pub use crate::sovereign::{
        MAX_PENDING_PAIR_REQUESTS, MAX_TRUSTED_PEERS, ParsedPermanentCode, PeerLifecycleState,
        PendingPairRequestView, PermanentPairingView, SovereignPairManager, TrustedPeerView,
        derive_short_code, format_permanent_uri, normalize_short_code, parse_permanent_code,
    };
}

/// Zero-trust encrypted tunnel, NAT traversal, DERP/443 relay, PQ hybrid KEX, multipath & QoS.
pub mod channel {
    pub use crate::derp_client::DerpRelayClient;
    pub use crate::derp_relay::MeshRelayServer;
    pub use crate::derp_state::{
        DERP_MAGIC, DerpClientState, DerpFrame, MAX_DERP_FRAME_BYTES, MeshRelayServerConfig,
        MeshRelayServerStats, open_derp_payload, seal_derp_payload,
    };
    pub use crate::engine::{MeshEngine, MeshLinkTruth, MeshPeerRecord, MeshStatusSnapshot};
    pub use crate::liquid::{
        EgressAdvertisement, EgressTruth, LinkMetrics, LiquidMeshEngine, LiquidRouteDecision,
        LiquidRouteKind, LiquidStatusSnapshot, ShareEgressPolicy,
    };
    pub use crate::multipath::{
        FailoverEvent, FailoverReason, MultipathConfig, MultipathError, MultipathFrame,
        MultipathFrameKind, MultipathLeg, MultipathReceiver, MultipathSession, PathKind, PathRole,
    };
    pub use crate::nat_traversal::{
        ConcurrentStunReport, DetailedNatType, classify_detailed_nat, probe_stun_concurrent,
    };
    pub use crate::primitives::{
        ExitNodeConfig, HIGH_RISK_DEFAULT_DENIED_PORTS, InboundPeerContext, MobileCompanionConfig,
        PortExposureAcl, PortExposureRule, ServeFunnelRule, SubnetRoute, SubnetRouterTable,
        accept_authenticated_mesh_port, connect_authenticated_mesh_port,
    };
    pub use crate::qos::{QosPacket, QosPacketScheduler, QosSchedulerStats};
    pub use crate::qos_lanes::{
        FourLanePolicy, FourLaneQosScheduler, FourLaneTelemetry, LaneLatencySummary, QosLane,
        TimedQosPacket,
    };
    pub use crate::ratchet::{
        RatchetConfig, RatchetError, RatchetFrame, RatchetHeader, RatchetKeyPair, RatchetStats,
        SecretKey32, StreamRatchet,
    };
    pub use crate::relay::{
        LocalMeshRelay, LocalStunServer, MeshRelayClient, RelayConfig, RelayStats,
    };
    pub use crate::replay::{REPLAY_WINDOW_BITS, ReplayError, ReplayWindow, ReplayWindowTable};
    pub use crate::roaming::{LinkSwitchDebouncer, LinkSwitchEvent, UdpQosMonitor};
    pub use crate::zero_config::{
        TierAttempt, TraversalTier, ZeroConfigConfig, ZeroConfigConnectResult, ZeroConfigConnector,
    };
    pub use flx_proto::{
        HYBRID_PQ_TRANSCRIPT_DOMAIN, HYBRID_PQ_VERSION, HybridClientFinish, HybridClientHello,
        HybridClientState, HybridPqError, HybridPqHandshake, HybridPqPolicy, HybridServerHello,
        HybridServerPending, HybridSessionKeys, HybridStaticIdentity, MlKem768Provider,
        PureRustMlKem768,
    };
}

/// `sovereign.transfer.v1` chunked BLAKE3 verifiable transfer & resumable storage engine.
pub mod transfer {
    pub use crate::transfer::{
        ALLOWED_CHUNK_SIZES_BYTES, ChunkBitmap, DEFAULT_CHUNK_SIZE_BYTES, DEFAULT_PARALLEL_LANES,
        HighPriorityGuard, MAX_CHUNK_SIZE_BYTES, MAX_PARALLEL_LANES, MAX_STREAM_BUFFER_BYTES,
        MIN_CHUNK_SIZE_BYTES, ROOT_HASH_DOMAIN_PREFIX, SOVEREIGN_TRANSFER_SCHEMA_V1,
        SovereignTransferReceipt, SovereignTransferServer, TransferCarrier, TransferClientConfig,
        TransferError, TransferFileEntry, TransferManifest, TransferPartReceiver,
        TransferQosArbiter, TransferResumePlan, TransferState, TransferStatusView,
        UntrustedTransferFileDto, UntrustedTransferManifestDto, build_manifest_from_sandbox_file,
        build_resume_plan, compute_blake3_root, expected_chunk_len, resolve_confined_path,
        resolve_owner_isolated_root, send_sandbox_file, validate_blake3_hex,
        validate_safe_rel_path, validate_transfer_id,
    };
}

/// `ori.crdt.sync.v1` E2EE ChaCha20-Poly1305 + BLAKE3 MAC HLC/CRDT encrypted sync primitives.
pub mod crdt_sync {
    pub use crate::ori_crdt_sync::{
        DEFAULT_MAX_CLOCK_DRIFT_MS, HlcClock, HlcTimestamp, MAX_ORI_ENTRY_KEY_BYTES,
        MAX_ORI_SYNC_FRAME_BYTES, ORI_FRAME_DOMAIN_PREFIX, ORI_MAC_DOMAIN_PREFIX,
        ORI_SYNC_SCHEMA_V1, OriCrdtDelta, OriCrdtEntry, OriCrdtStore, OriEntryPayload,
        OriNamespace, OriStoreSnapshot, OriSyncChannel, OriSyncError, OriSyncFrame, OriSyncKey,
        OriSyncStats, SyncActorRole, VaultCiphertext, VaultSecretBytes, derive_keyed_owner_tag,
        derive_owner_tag,
    };
}

/// Hard-isolated multi-circle cryptographic boundaries, bridges, and per-circle VPN share.
pub mod circle {
    pub use crate::circle::{
        BridgeRule, CircleError, CircleManager, CirclePeer, CircleRootKey, CircleView,
        CrossCircleDenyReason, CrossCircleVerdict, IsolationPolicy, MAX_BRIDGE_RULES,
        MAX_CIRCLE_DISPLAY_NAME_LEN, MAX_CIRCLE_SLUG_LEN, MAX_CIRCLE_SUBNET_SLOT, MAX_CIRCLES,
        MAX_PEERS_PER_CIRCLE, MIN_CIRCLE_SUBNET_SLOT, PERSONAL_CIRCLE_DISPLAY_NAME,
        PERSONAL_CIRCLE_ID, PERSONAL_CIRCLE_SLOT, VpnSharePolicy, VpnShareVerdict,
        allocate_circle_subnet_slot, build_circle_peer_fqdn, circle_dns_suffix, circle_gateway_ip,
        circle_subnet_cidr, derive_circle_peer_ip, validate_circle_slug,
    };
}
