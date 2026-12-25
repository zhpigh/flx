//! Apache-2.0 P0 protocol stack, orthogonal transports, encrypted DNS, compact GeoIP, and EWMA failover.

macro_rules! compact_debug {
    ($($ty:path => $name:literal),* $(,)?) => {
        $(
            impl ::std::fmt::Debug for $ty {
                fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                    f.write_str($name)
                }
            }
        )*
    };
}

compact_debug!(
    hysteria2::Hysteria2Outbound => "Hysteria2Outbound",
    tuic::TuicOutbound => "TuicOutbound",
    vmess_outbound::VmessOutbound => "VmessOutbound",
    anytls::AnyTlsOutbound => "AnyTlsOutbound",
    vless::VlessOutbound => "VlessOutbound",
    trojan::TrojanOutbound => "TrojanOutbound",
    ss::ShadowsocksOutbound => "ShadowsocksOutbound",
    ss2022::Ss2022Outbound => "Ss2022Outbound",
    advanced::ChainOutbound => "ChainOutbound",
    transport::TlsTransport => "TlsTransport",
    transport::OutboundTransport => "OutboundTransport",
    transport::RealityTransport => "RealityTransport",
    transport::WebSocketTransport => "WebSocketTransport",
    transport::GrpcTransport => "GrpcTransport",
    transport::XhttpTransport => "XhttpTransport",
    transport::HttpUpgradeTransport => "HttpUpgradeTransport",
    transport::TlsFragmentTransport => "TlsFragmentTransport",
    transport::cert_pin::PinnedCertVerifier => "PinnedCertVerifier",
);

pub mod addr;
pub mod advanced;
pub mod aead;
mod aead_stream;
pub mod anytls;
mod anytls_mux;
pub mod anytls_server;
pub mod anytls_session;
pub mod anytls_wire;
pub mod builder;
pub mod dns_client;
pub mod dns_server;
pub mod dns_wire;
pub mod enterprise;
pub mod enterprise_desc;
pub mod enterprise_vpn;
pub mod ewma;
pub mod geo;
pub mod hybrid_pq;
pub mod hysteria2;
pub mod hysteria2_server;
mod hysteria2_udp;
pub mod mesh;
pub mod probe;
mod probe_handshake;
pub mod quic_util;
pub mod registry;
mod registry_udp;
pub mod shaping;
pub mod shaping_morph;
pub mod ss;
pub mod ss2022;
pub mod ss2022_server;
pub mod ss_aead;
pub mod ssh;
pub mod ssh_wire;
pub mod transport;
pub mod trojan;
pub mod tuic;
pub mod tuic_server;
pub mod vless;
pub mod vless_vision;
pub mod vmess;
pub mod vmess_outbound;
mod vmess_server;
pub mod wg_outbound;
pub mod wireguard;
pub mod zero_oracle;

use serde::{Deserialize, Serialize};

pub use advanced::{
    AnyTlsCommand, AnyTlsFrame, AnyTlsPaddingScheme, ChainOutbound, MasqueCapsule, MasqueDatagram,
    MasqueMode,
};
pub use aead::AeadCipher;
pub use anytls::{AnyTlsConfig, AnyTlsOutbound, AnyTlsSession};
pub use anytls_server::{AnyTlsServer, AnyTlsServerStats};
pub use anytls_wire::{
    ANYTLS_FRAME_HEADER_LEN, anytls_password_hash, encode_anytls_handshake, encode_settings_map,
    parse_settings_map, read_anytls_handshake,
};
pub use builder::{
    build_proto_outbound, build_stream_transport, normalized_connect_timeout,
    normalized_dialer_proxy, normalized_port_ranges,
};
pub use dns_client::{DnsClient, DnsUpstream, LocalDnsServer};
pub use dns_wire::{DnsAnswer, DnsRecordType};
pub use enterprise::{OvpnConfig, OvpnOpcode, OvpnPacket, OvpnProto};
pub use enterprise_desc::{EnterpriseProtocolDescriptor, parse_enterprise_uri};
pub use enterprise_vpn::{
    CstpFrame, CstpType, IKEV2_EXCHANGE_AUTH, IKEV2_EXCHANGE_SA_INIT, IKEV2_FLAG_INITIATOR,
    IKEV2_VERSION_2_0, IkeV2Message, IkeV2Payload, OpenConnectAuthXml,
};
pub use ewma::{
    EwmaConfig, EwmaFailoverGroup, EwmaGroupSnapshot, NodeQuality, probe_tcp_and_record,
};
pub use geo::{CompactGeoBuilder, CompactGeoDb};
pub use hybrid_pq::{
    HYBRID_PQ_TRANSCRIPT_DOMAIN, HYBRID_PQ_VERSION, HybridClientFinish, HybridClientHello,
    HybridClientState, HybridPqError, HybridPqHandshake, HybridPqPolicy, HybridServerHello,
    HybridServerPending, HybridSessionKeys, HybridStaticIdentity, MLKEM768_CT_LEN, MLKEM768_DK_LEN,
    MLKEM768_EK_LEN, MLKEM768_SS_LEN, MlKem768Ciphertext, MlKem768DecapKey, MlKem768EncapKey,
    MlKem768Provider, MlKem768SharedSecret, PureRustMlKem768, compress_d, reduce_q_u32, sha3_256,
};
pub use hysteria2::{
    BrutalConfig, Hysteria2Outbound, Hysteria2Server, Hysteria2ServerStats, Hysteria2UdpPacket,
    UdpFragmentReassembler,
};
pub use mesh::{
    DerpFrame, DerpRelayPolicy, MeshOverlay, MeshPeer, MeshPeerState, MeshProvider,
    MeshRouteDecision, cgnat_ipv4,
};
pub use probe::{HandshakeProbeConfig, probe_nodes_handshake_with_resolver};
pub use registry::{
    AnyTlsDialer, Hysteria2Dialer, Shadowsocks2022Dialer, ShadowsocksDialer, TrojanDialer,
    TuicDialer, VlessDialer, VmessDialer, WireGuardDialer, default_dialer_registry,
    global_dialer_registry, global_dialer_registry_arc,
};
pub use shaping::{
    AntiDpiMorphConfig, AntiDpiMorpher, DEFAULT_MORPH_MAX_OVERHEAD_BPS, DEFAULT_SHAPING_BUCKETS,
    MAX_MORPH_FRAGMENTS, MAX_MORPH_MESSAGE_BYTES, MAX_MORPH_OVERHEAD_BPS, MAX_SHAPING_BUCKET_BYTES,
    MAX_TLS_RECORD_PAYLOAD, MIN_MORPH_RECORD_PAYLOAD, MORPH_FLAG_MORE_FRAGMENTS, MORPH_HEADER_LEN,
    MORPH_VERSION, MorphLengthStats, PacingMode, PacketShaper, SHAPING_HEADER_LEN, ShapingError,
    TLS_APP_DATA_RECORD_HEADER_LEN, TLS_CONTENT_TYPE_APP_DATA, TLS_LEGACY_VERSION, TimingPacer,
};
pub use ss::{ShadowsocksOutbound, ShadowsocksServer, ShadowsocksServerStats};
pub use ss_aead::{ShadowsocksAeadOutbound, ShadowsocksAeadServer, parse_ss_aead_cipher};
pub use ss2022::{
    SaltReplayCache, Ss2022Cipher, Ss2022Outbound, Ss2022Server, Ss2022ServerStats,
    decode_ss2022_psk, derive_ss2022_subkey,
};
pub use ssh::{SshDialer, SshOutbound};
pub use transport::{
    BootstrapResolver, ClientHelloProfile, DEFAULT_WS_EARLY_DATA_HEADER, ECH_VERSION_DRAFT13_RFC,
    EchCipherSuite, EchConfig, GrpcStream, GrpcTransport, HttpUpgradeTransport,
    MAX_GRPC_MESSAGE_BYTES, MAX_WS_EARLY_DATA_BYTES, MAX_WS_FRAME_PAYLOAD, MAX_XHTTP_FRAME_PAYLOAD,
    OutboundTransport, PinnedCertVerifier, RealityAcceptedMeta, RealityParams, RealityServerConfig,
    RealityServerStats, RealityTransport, TlsConfig, TlsFingerprint, TlsFragmentConfig,
    TlsFragmentStream, TlsFragmentTransport, TlsTransport, ValidatedRealityConfig,
    WebSocketTransport, WsStream, XhttpFrame, XhttpStream, XhttpTransport, accept_grpc_server,
    accept_http_upgrade, accept_http_upgrade_with_headers, accept_reality_server, accept_ws_server,
    accept_ws_server_with_headers, accept_xhttp_server, build_reality_session_id, decode_grpc_hunk,
    decode_reality_pubkey, decode_reality_short_id, encode_ech_config_list, encode_grpc_hunk,
    generate_reality_keypair, is_public_domain, is_safe_bootstrap_ip, open_reality_session_id,
    parse_ech_config_list, parse_ech_config_list_base64, parse_sha256_fingerprint,
    parse_ws_path_and_ed, sha256_cert_fingerprint_hex,
};
pub use trojan::{TrojanOutbound, TrojanServer, TrojanServerStats, trojan_password_hash};
pub use tuic::{TuicOutbound, TuicServer, TuicServerStats, TuicUdpPacket, derive_tuic_token};
pub use vless::{
    VisionCommand, VisionFrame, VlessCommand, VlessOutbound, VlessServer, VlessServerStats,
    parse_uuid,
};
pub use vmess::{VmessRequestHeader, open_vmess_aead_request, seal_vmess_aead_request};
pub use vmess_outbound::{
    VmessOutbound, VmessSecurity, VmessServer, VmessServerStats, handle_vmess_stream,
};
pub use wg_outbound::WireGuardOutbound;
pub use wireguard::{
    AmneziaWgConfig, MAX_AMNEZIA_JC, MAX_AMNEZIA_JMAX, MAX_AMNEZIA_S_PAD, WireGuardPeer,
    build_test_ipv4_packet, generate_wg_keypair,
};
pub use zero_oracle::{
    DEFAULT_PROBE_REPLAY_CACHE, DEFAULT_PROBE_REPLAY_WINDOW_SECS, MAX_ZERO_ORACLE_HANDSHAKE_LEN,
    ProbeDefensePolicy, ProbeGuardStats, ProbeVerdict, ZERO_ORACLE_HEADER_LEN,
    ZeroOracleProbeGuard,
};

/// Per-protocol live dialability entry derived directly from `global_dialer_registry()`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtocolCapabilityEntry {
    pub name: String,
    pub dialable: bool,
}

/// Machine-readable inventory of all declared protocols (with honest `dialable` flags),
/// transports, and DNS modes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtocolCapabilities {
    pub protocols: Vec<String>,
    pub protocol_status: Vec<ProtocolCapabilityEntry>,
    pub dialable_protocols: Vec<String>,
    pub descriptor_only_protocols: Vec<String>,
    pub transports: Vec<String>,
    pub dns_protocols: Vec<String>,
    pub features: Vec<String>,
}

/// Return the live protocol/transport/DNS capability descriptor exposed via daemon RPC and CLI.
pub fn protocol_capabilities() -> ProtocolCapabilities {
    let protocols: Vec<String> = vec![
        "direct".into(),
        "reject".into(),
        "socks5".into(),
        "http_connect".into(),
        "shadowsocks".into(),
        "shadowsocks_2022".into(),
        "trojan".into(),
        "vless".into(),
        "hysteria2".into(),
        "tuic".into(),
        "wireguard".into(),
        "amnezia_wg".into(),
        "vmess_aead".into(),
        "anytls".into(),
        "masque".into(),
        "chain".into(),
        "openvpn".into(),
        "openconnect".into(),
        "ikev2".into(),
        "ssh".into(),
        "snell".into(),
        "naiveproxy".into(),
        "mieru".into(),
        "trusttunnel".into(),
        "tailscale".into(),
        "easytier".into(),
        "zerotier".into(),
        "netbird".into(),
        "nebula".into(),
        "l2tp_ipsec_legacy_warn".into(),
        "pptp_legacy_warn".into(),
        "softether_legacy_warn".into(),
    ];
    let reg = global_dialer_registry();
    let mut protocol_status = Vec::with_capacity(protocols.len());
    let mut dialable_protocols = Vec::new();
    let mut descriptor_only_protocols = Vec::new();
    for name in &protocols {
        let dialable = reg.is_protocol_dialable(name);
        if dialable {
            dialable_protocols.push(name.clone());
        } else {
            descriptor_only_protocols.push(name.clone());
        }
        protocol_status.push(ProtocolCapabilityEntry {
            name: name.clone(),
            dialable,
        });
    }
    ProtocolCapabilities {
        protocols,
        protocol_status,
        dialable_protocols,
        descriptor_only_protocols,
        transports: vec![
            "tcp".into(),
            "tls".into(),
            "tls_fragment".into(),
            "reality".into(),
            "websocket".into(),
            "httpupgrade".into(),
            "grpc".into(),
            "xhttp".into(),
            "quic".into(),
            "xtls_vision".into(),
            "cstp".into(),
            "derp".into(),
        ],
        dns_protocols: vec![
            "do53_udp".into(),
            "do53_tcp".into(),
            "dot".into(),
            "doh".into(),
            "doq".into(),
            "magic_dns".into(),
        ],
        features: vec![
            "ewma_failover".into(),
            "compact_flxgeo".into(),
            "multi_hop_chain".into(),
            "ss2022_replay_guard".into(),
            "ss_aead_lazy_salt_interop".into(),
            "tls_clienthello_fragment".into(),
            "rfc9460_ech_config".into(),
            "orthogonal_p2p_mesh".into(),
            "universal_zero_account_mesh".into(),
            "one_click_self_heal".into(),
            "post_quantum_kex_hybrid".into(),
            "intent_routing".into(),
            "bounded_script_sandbox".into(),
            "extensible_dialer_registry".into(),
            "anytls_v2_mux_pool".into(),
            "double_ratchet_pfs_pcs".into(),
            "zero_oracle_probe_guard".into(),
            "bucket_packet_shaping".into(),
            "onion_blind_routing_3hop".into(),
            "gf256_fec_multipath".into(),
            "mlkem768_x25519_hybrid_handshake".into(),
            "multipath_zero_drop_failover".into(),
            "ori_crdt_e2ee_sync".into(),
            "four_lane_qos_wfq".into(),
        ],
    }
}
