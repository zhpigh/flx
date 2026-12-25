//! End-to-end cross-subnet IPv4 ICMP tunneling over encrypted Direct UDP P2P + TLS/443
//! Relay fallback (`<= 1.5s` auto-failover + background hole-punch auto-upgrade) and
//! user-space Subnet Router SNAT + ICMP forwarding (0 `unsafe`).

pub mod packet;
pub mod snat;
pub mod tls_relay;
pub mod tls_relay_client;
pub mod transport;
mod transport_driver;
pub mod transport_types;

pub use packet::{
    ICMP_ECHO_REPLY, ICMP_ECHO_REQUEST, Ipv4IcmpEcho, MESH_L3_MAGIC, MESH_UDP_PING_MAGIC,
    MESH_UDP_PONG_MAGIC, build_echo_reply_for_request, build_ipv4_icmp_echo, decode_udp_probe,
    encode_udp_probe, open_mesh_l3_packet, parse_ipv4_icmp_echo, rewrite_ipv4_icmp_nat,
    rfc1071_checksum, seal_mesh_l3_packet, verify_ipv4_icmp_checksums,
};
pub use snat::{
    DEFAULT_ICMP_NAT_TTL, IcmpEchoForwarder, IcmpNatEntry, IcmpNatKey, IcmpSnatTable,
    LanHostIcmpResponder, MAX_ICMP_NAT_ENTRIES, OsUnprivilegedIcmpForwarder, UdpLanIcmpForwarder,
};
pub use tls_relay::TlsMeshRelayServer;
pub use tls_relay_client::{TlsDerpReader, TlsDerpWriter, connect_tls_derp_relay};
pub use transport::MeshIcmpPeer;
pub use transport_types::{
    DEFAULT_MESH_ICMP_FAILOVER_MS, MAX_MESH_ICMP_FAILOVER_MS, MeshIcmpPath, MeshIcmpPingResult,
    MeshIcmpTelemetry, MeshIcmpTransportConfig,
};
