//! Apache-2.0 P0 protocol stack, orthogonal transports, encrypted DNS, compact GeoIP, and EWMA failover.

pub mod addr;
pub mod advanced;
pub mod aead;
pub mod dns_client;
pub mod dns_server;
pub mod dns_wire;
pub mod enterprise;
pub mod enterprise_desc;
pub mod enterprise_vpn;
pub mod ewma;
pub mod geo;
pub mod hysteria2;
pub mod hysteria2_server;
pub mod mesh;
pub mod quic_util;
pub mod ss;
pub mod ss2022;
pub mod ss2022_server;
pub mod transport;
pub mod trojan;
pub mod tuic;
pub mod tuic_server;
pub mod vless;
pub mod vless_vision;
pub mod vmess;
pub mod wireguard;

use std::net::SocketAddr;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_core::{Outbound, OutboundNode, OutboundProtocol, TargetAddr, build_outbound};
use serde::{Deserialize, Serialize};

pub use advanced::{
    AnyTlsCommand, AnyTlsFrame, AnyTlsPaddingScheme, ChainOutbound, MasqueCapsule, MasqueDatagram,
    MasqueMode,
};
pub use aead::AeadCipher;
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
pub use hysteria2::{
    BrutalConfig, Hysteria2Outbound, Hysteria2Server, Hysteria2UdpPacket, UdpFragmentReassembler,
};
pub use mesh::{
    DerpFrame, DerpRelayPolicy, MeshOverlay, MeshPeer, MeshPeerState, MeshProvider,
    MeshRouteDecision, cgnat_ipv4,
};
pub use ss::{ShadowsocksOutbound, ShadowsocksServer};
pub use ss2022::{SaltReplayCache, Ss2022Cipher, Ss2022Outbound, Ss2022Server};
pub use transport::{
    HttpUpgradeTransport, OutboundTransport, RealityParams, TlsConfig, TlsTransport,
    WebSocketTransport, WsStream, XhttpFrame, XhttpTransport,
};
pub use trojan::{TrojanOutbound, TrojanServer, trojan_password_hash};
pub use tuic::{TuicOutbound, TuicServer, TuicUdpPacket, derive_tuic_token};
pub use vless::{VisionCommand, VisionFrame, VlessCommand, VlessOutbound, VlessServer, parse_uuid};
pub use vmess::{VmessRequestHeader, open_vmess_aead_request, seal_vmess_aead_request};
pub use wireguard::{AmneziaWgConfig, WireGuardPeer, build_test_ipv4_packet, generate_wg_keypair};

/// Machine-readable inventory of all implemented P0 protocols, transports, and DNS modes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtocolCapabilities {
    pub protocols: Vec<String>,
    pub transports: Vec<String>,
    pub dns_protocols: Vec<String>,
    pub features: Vec<String>,
}

/// Return the live protocol/transport/DNS capability descriptor exposed via daemon RPC and CLI.
pub fn protocol_capabilities() -> ProtocolCapabilities {
    ProtocolCapabilities {
        protocols: vec![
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
        ],
        transports: vec![
            "tcp".into(),
            "tls".into(),
            "reality".into(),
            "websocket".into(),
            "httpupgrade".into(),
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
            "orthogonal_p2p_mesh".into(),
            "universal_zero_account_mesh".into(),
            "one_click_self_heal".into(),
            "post_quantum_kex_hybrid".into(),
            "intent_routing".into(),
            "bounded_script_sandbox".into(),
        ],
    }
}

/// Build an executable `Outbound` for any `OutboundNode`, upgrading P0 protocols via `flx-proto`.
pub fn build_proto_outbound(node: &OutboundNode) -> Arc<dyn Outbound> {
    let target = TargetAddr::Domain(node.server.clone(), node.port);
    match node.protocol {
        OutboundProtocol::Shadowsocks => {
            let cipher = node
                .transport_options
                .get("cipher")
                .and_then(|c| AeadCipher::parse_ss(c))
                .unwrap_or(AeadCipher::Aes256Gcm);
            let pw = node.credential_ref.as_deref().unwrap_or("");
            Arc::new(ShadowsocksOutbound::new(
                node.name.clone(),
                target,
                cipher,
                pw,
            ))
        }
        OutboundProtocol::Shadowsocks2022 => {
            let cipher = node
                .transport_options
                .get("cipher")
                .and_then(|c| Ss2022Cipher::parse(c))
                .unwrap_or(Ss2022Cipher::Blake3Aes128Gcm);
            let psk = node
                .credential_ref
                .as_deref()
                .and_then(|s| STANDARD.decode(s).ok())
                .filter(|b| b.len() == cipher.key_len())
                .unwrap_or_else(|| vec![0u8; cipher.key_len()]);
            match Ss2022Outbound::new(node.name.clone(), target, cipher, psk) {
                Ok(out) => Arc::new(out),
                Err(_) => build_outbound(node),
            }
        }
        OutboundProtocol::Trojan => {
            let sni = node
                .transport_options
                .get("sni")
                .cloned()
                .unwrap_or_else(|| node.server.clone());
            let pw = node.credential_ref.as_deref().unwrap_or("");
            Arc::new(TrojanOutbound::over_tls(
                node.name.clone(),
                target,
                pw,
                TlsConfig::new(sni),
            ))
        }
        OutboundProtocol::Vless => {
            let uuid = node
                .credential_ref
                .as_deref()
                .and_then(|u| parse_uuid(u).ok())
                .unwrap_or([0u8; 16]);
            Arc::new(VlessOutbound::over_tcp(node.name.clone(), target, uuid))
        }
        OutboundProtocol::Hysteria2 => {
            if let Ok(sa) = format!("{}:{}", node.server, node.port).parse::<SocketAddr>() {
                let sni = node
                    .transport_options
                    .get("sni")
                    .cloned()
                    .unwrap_or_else(|| "localhost".to_string());
                let pw = node.credential_ref.as_deref().unwrap_or("");
                return Arc::new(Hysteria2Outbound::new(
                    node.name.clone(),
                    sa,
                    pw,
                    BrutalConfig::default(),
                    TlsConfig::new(sni),
                ));
            }
            build_outbound(node)
        }
        OutboundProtocol::Tuic => {
            if let Ok(sa) = format!("{}:{}", node.server, node.port).parse::<SocketAddr>() {
                let sni = node
                    .transport_options
                    .get("sni")
                    .cloned()
                    .unwrap_or_else(|| "localhost".to_string());
                let uuid = node
                    .transport_options
                    .get("uuid")
                    .and_then(|u| parse_uuid(u).ok())
                    .unwrap_or([0u8; 16]);
                let pw = node.credential_ref.as_deref().unwrap_or("");
                return Arc::new(TuicOutbound::new(
                    node.name.clone(),
                    sa,
                    uuid,
                    pw,
                    TlsConfig::new(sni),
                ));
            }
            build_outbound(node)
        }
        _ => build_outbound(node),
    }
}
