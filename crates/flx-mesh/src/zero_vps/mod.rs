//! Zero-VPS Real-World Cross-Subnet Mesh Transport Ladder (`flx-mesh::zero_vps`):
//! - Tier 1: LAN Direct UDP (`lan_udp`)
//! - Tier 2: Public IPv6 Direct UDP (`ipv6_direct`)
//! - Tier 3: Real RFC 5389 Public STUN + Simultaneous AEAD UDP Hole-Punching (`stun_p2p`)
//! - Tier 4: Zero-VPS Serverless E2E-Encrypted Public Fallback Relay (`serverless_e2e_relay`)
//!   with automatic `<= 1.5s` failover and background hole-punch auto-upgrade (0 `unsafe`).

pub mod crypto;
pub mod discovery;
pub mod mqtt_wire;
pub mod serverless_relay;
mod serverless_ws;
pub mod session;
mod session_cmds;
mod session_driver;
pub mod test_broker;
pub mod tls_roots;
pub mod ws_stream;

/// Built-in Zero-VPS Serverless E2E-Encrypted Public Relay Pool (NO user VPS, NO account, NO API key).
/// Ordered by proven Mainland China + Global reachability (MQTTS primary, WSS/443 firewall fallback).
pub const DEFAULT_SERVERLESS_RELAY_URLS: &[(&str, &str)] = &[
    ("mqtts://broker.emqx.io:8883", "global-emqx-mqtts"),
    ("wss://broker.emqx.io:8084/mqtt", "global-emqx-wss"),
    ("https://ntfy.sh:443", "global-ntfy-443"),
    ("mqtts://test.mosquitto.org:8883", "eu-mosquitto-mqtts"),
    ("mqtts://broker.hivemq.com:8883", "global-hivemq-mqtts"),
];

pub use crypto::{
    ZERO_VPS_FRAME_VERSION, ZERO_VPS_KIND_L3_PACKET, ZERO_VPS_KIND_PUNCH_PING,
    ZERO_VPS_KIND_PUNCH_PONG, ZERO_VPS_KIND_RENDEZVOUS, ZeroVpsCircleCrypto,
};
pub use discovery::{
    DEFAULT_ZERO_VPS_STUN_SERVERS, PunchProbePayload, RendezvousAnnouncement, discover_global_ipv6,
    discover_physical_ipv4, is_global_unicast_ipv6, is_virtual_tun_ipv4,
    probe_public_stun_parallel,
};
pub use mqtt_wire::{
    MAX_MQTT_PACKET_BYTES, MqttPacket, decode_mqtt_body, encode_connect, encode_disconnect,
    encode_pingreq, encode_publish_qos0, encode_remaining_len, encode_subscribe, read_mqtt_packet,
};
pub use serverless_relay::{
    RelayInboundMessage, ServerlessRelayClient, connect_serverless_relay_pool,
};
pub use session::{
    ZeroVpsMeshSession, ZeroVpsPeerStatus, ZeroVpsPingResult, ZeroVpsSessionConfig,
    ZeroVpsTransportStatus, ZeroVpsTransportTier,
};
pub use test_broker::{LocalMqttTestBroker, ObservedBrokerPublish};
pub use tls_roots::{
    SocketProtectFn, bind_protected_udp, build_pinned_tls_config, build_public_tls_config,
    connect_protected_tcp, load_os_root_certs,
};
pub use ws_stream::{
    WS_OP_BINARY, WS_OP_CLOSE, WS_OP_PING, WS_OP_PONG, WS_OP_TEXT, compute_ws_accept,
    decode_ntfy_ws_message, encode_ntfy_http_post, ws_client_handshake, ws_read_frame,
    ws_write_frame,
};
