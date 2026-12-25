//! Apache-2.0 traffic capture engine: Mixed inbound, selective connection invalidation,
//! system proxy snapshot/guard, TUN + L3 packet unpacking & OS capability probe, Kill Switch, and Scene auto-switcher.

pub mod killswitch;
pub mod mesh_route;
mod mesh_route_cmds;
pub mod mixed;
mod mixed_handlers;
mod mixed_relay;
mod mixed_route;
pub mod scene;
pub mod sysproxy;
pub mod sysproxy_cmds;
pub mod sysproxy_os;
pub mod sysproxy_snapshot;
pub mod tracker;
pub mod traffic;
pub mod tun;
pub mod tun_dispatch;
pub mod tun_icmp;
pub mod tun_os;
pub mod tun_packet;
pub mod tun_pump;
mod tun_pump_dns;
pub mod tun_route;
pub mod tun_session;
pub mod tun_tcp;
pub mod tun_transparent;
pub mod tun_udp;

pub use killswitch::{KillSwitch, KillSwitchDecision, KillSwitchStatus};
pub use mesh_route::{
    DEFAULT_FAKE_IP_CIDR, DEFAULT_MESH_ROUTE_ROLLBACK_SECS, MESH_CGNAT_CIDR, MeshFirewallRuleSpec,
    MeshRouteOs, MeshRoutePlan, MeshRoutePlanEntry, MeshRoutePlanInput, RejectedMeshSubnet,
    build_mesh_firewall_spec, build_mesh_route_plan,
};
pub use mixed::{MixedInboundHandle, MixedInboundStatus, MixedRoutingState};
pub use scene::{
    InterfaceKind, NetworkContext, SceneManager, SceneRule, SceneStatus, SceneTransition,
};
pub use sysproxy::{
    GuardCheckResult, InMemorySysProxyDriver, OsPlatform, OsSysProxyDriver, OsSysProxyProbe,
    ProxyEndpoint, ProxySnapshot, ProxySnapshotFile, SysProxyDriver, SysProxyManager,
    SysProxySnapshotRecord, enable_commands_for_platform, is_sysproxy_dry_run_env,
    parse_linux_gsettings_proxy, parse_macos_bypass_output, parse_macos_network_services,
    parse_macos_proxy_output, parse_windows_reg_proxy, restore_commands_for_platform,
};
pub use tracker::{ConnectionTracker, InvalidationReport, TrackedConnInfo};
pub use traffic::{
    MAX_TRACKED_CONNECTIONS, TrafficConnHandle, TrafficConnectionRecord, TrafficStats,
    TrafficTracker,
};
pub use tun::{
    L3FastPathRouter, L3RouteDecision, L3TunnelKind, NftablesTproxyConfig, TunBackend, TunConfig,
    TunDevice, VirtualTunDevice, generate_nftables_tproxy_rules,
};
pub use tun_icmp::{
    DEFAULT_ICMP_TTL, ICMP_CODE_ECHO, ICMP_TYPE_ECHO_REPLY, ICMP_TYPE_ECHO_REQUEST, IcmpEchoView,
    build_icmp_echo_reply_from_request, build_ipv4_icmp_echo, build_ipv4_icmp_echo_reply,
    build_ipv4_icmp_echo_request, is_cgnat_mesh_v4, parse_ipv4_icmp_echo, rewrite_ipv4_icmp_nat,
    verify_ipv4_icmp_checksums,
};
pub use tun_os::{
    CaptureMode, TunCapabilityReport, TunOpenOutcome, open_tun_or_fallback,
    open_tun_with_handoff_or_fallback, parse_linux_proc_status_net_admin,
    parse_windows_privilege_probe_exit, probe_tun_capability, probe_tun_capability_with_inputs,
    windows_system32_exe,
};
pub use tun_packet::{
    IpProtocol, ParsedIpPacket, TunPacketError, TunPacketProcessor, TunProcessAction,
    build_icmp_unreachable_response, build_tcp_rst_response, parse_l3_packet, rfc1071_checksum,
    transport_checksum, verify_ipv4_header_checksum,
};
pub use tun_pump::{
    TunPacketPipeline, TunPumpConfig, TunPumpDecision, TunPumpStats, strip_utun_pi_header,
    wrap_utun_pi_header,
};
pub use tun_route::{
    RouteBypassReason, TunRouteEntry, TunRoutePlan, TunRoutePlannerInput,
    build_macos_utun_route_plan,
};
pub use tun_session::{
    NetworkTransitionEvent, TunCleanupReport, TunSelfHealReport, TunSessionManager,
};
pub use tun_tcp::{
    MAX_TUN_TCP_SESSIONS, TunTcpSession, TunTcpSessionTable, TunTcpState, build_ipv4_tcp_packet,
    build_ipv6_tcp_packet,
};
pub use tun_transparent::{
    MAX_TUN_UDP_SESSIONS, TunTransparentEngine, TunUdpSession, TunUdpSessionTable,
};
pub use tun_udp::{
    DEFAULT_TUN_BYPASS_FWMARK, QuicPacketInfo, TunLoopGuard, UdpTransportKind,
    build_ipv4_udp_packet, build_ipv6_udp_packet, build_udp_reply_packet, classify_udp_payload,
    inspect_quic_long_header,
};
