//! Configuration, path state, ping receipt, and telemetry types for `MeshIcmpPeer`.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::snat::IcmpEchoForwarder;

/// Maximum automatic failover SLA from Direct UDP P2P to TLS/443 Relay (`<= 1.5s`).
pub const MAX_MESH_ICMP_FAILOVER_MS: u64 = 1_500;
/// Default failover threshold from Direct UDP P2P to TLS/443 Relay.
pub const DEFAULT_MESH_ICMP_FAILOVER_MS: u64 = 350;

/// Active encrypted transport path used by `MeshIcmpPeer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeshIcmpPath {
    DirectUdp,
    TlsRelay,
}

/// Configuration for an end-to-end encrypted `MeshIcmpPeer` session.
#[derive(Debug, Clone)]
pub struct MeshIcmpTransportConfig {
    pub local_peer_key: [u8; 32],
    pub remote_peer_key: [u8; 32],
    pub local_virtual_ip: Ipv4Addr,
    pub remote_virtual_ip: Ipv4Addr,
    pub e2ee_key: [u8; 32],
    pub direct_peer_addr: Option<SocketAddr>,
    /// Automatic failover threshold (`DirectUdp -> TlsRelay`), strictly clamped to `50..=1500ms`.
    pub failover_timeout: Duration,
    /// Interval between background UDP hole-punch upgrade probes while on `TlsRelay`.
    pub direct_upgrade_probe_interval: Duration,
    /// Consecutive direct UDP probe Pongs required to upgrade `TlsRelay -> DirectUdp`.
    pub direct_upgrade_streak: u32,
    /// Built-in user-space ICMP Echo responder for `local_virtual_ip` when OS TUN echo is absent.
    pub enable_userspace_self_echo: bool,
    /// Local physical subnets advertised by this node when operating as a Subnet Router exit node.
    pub advertised_local_subnets: Vec<String>,
    /// Exit node's physical LAN IPv4 address used as SNAT source for Subnet Router ICMP forwarding.
    pub exit_lan_ip: Option<Ipv4Addr>,
    /// Pluggable async ICMP forwarder for Subnet Router mode.
    pub icmp_forwarder: Option<Arc<dyn IcmpEchoForwarder>>,
}

impl MeshIcmpTransportConfig {
    pub fn new(
        local_peer_key: [u8; 32],
        remote_peer_key: [u8; 32],
        local_virtual_ip: Ipv4Addr,
        remote_virtual_ip: Ipv4Addr,
        e2ee_key: [u8; 32],
    ) -> Self {
        Self {
            local_peer_key,
            remote_peer_key,
            local_virtual_ip,
            remote_virtual_ip,
            e2ee_key,
            direct_peer_addr: None,
            failover_timeout: Duration::from_millis(DEFAULT_MESH_ICMP_FAILOVER_MS),
            direct_upgrade_probe_interval: Duration::from_millis(80),
            direct_upgrade_streak: 2,
            enable_userspace_self_echo: true,
            advertised_local_subnets: Vec::new(),
            exit_lan_ip: None,
            icmp_forwarder: None,
        }
    }

    /// Return the bounded failover duration guaranteed to be `<= 1500ms`.
    pub fn effective_failover_timeout(&self) -> Duration {
        let ms = (self.failover_timeout.as_millis() as u64).clamp(50, MAX_MESH_ICMP_FAILOVER_MS);
        Duration::from_millis(ms)
    }
}

/// Verified end-to-end ICMP Echo roundtrip receipt returned by `MeshIcmpPeer::ping_ipv4`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeshIcmpPingResult {
    pub target_ip: Ipv4Addr,
    pub reply_src_ip: Ipv4Addr,
    pub reply_dst_ip: Ipv4Addr,
    pub icmp_id: u16,
    pub icmp_seq: u16,
    pub rtt_us: u64,
    pub rtt_ms: u32,
    pub path_used: MeshIcmpPath,
    pub failover_occurred: bool,
    pub checksums_valid: bool,
    pub payload_matched: bool,
    pub raw_reply: Vec<u8>,
}

/// Live transport & ICMP telemetry snapshot from `MeshIcmpPeer`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeshIcmpTelemetry {
    pub active_path: Option<MeshIcmpPath>,
    pub direct_packets_tx: u64,
    pub direct_packets_rx: u64,
    pub relay_packets_tx: u64,
    pub relay_packets_rx: u64,
    pub failovers_to_relay: u64,
    pub upgrades_to_direct: u64,
    pub last_failover_ms: Option<u64>,
    pub self_echo_replies: u64,
    pub snat_forwarded: u64,
    pub snat_replies: u64,
    pub direct_probes_sent: u64,
    pub direct_pongs_rx: u64,
}
