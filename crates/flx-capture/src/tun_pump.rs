//! Pure-safe L3 TUN packet pump pipeline bridging raw OS/FFI frames into
//! `TunTransparentEngine` (`tun_transparent`), Fake-IP DNS responder, and UDP forwarding (0 `unsafe`).

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{SystemTime, UNIX_EPOCH};

use flx_core::{FakeIpPool, RoutingEngine, RoutingMode};
use serde::{Deserialize, Serialize};

use crate::killswitch::KillSwitch;
use crate::tun::{L3FastPathRouter, L3TunnelKind, TunConfig};
use crate::tun_dispatch::{TunPacketProcessor, TunProcessAction};
use crate::tun_icmp::{DEFAULT_ICMP_TTL, build_icmp_echo_reply_from_request};
use crate::tun_os::CaptureMode;
use crate::tun_packet::{IpProtocol, parse_l3_packet};
use crate::tun_pump_dns::synthesize_fake_ip_dns_reply;
use crate::tun_transparent::{MAX_TUN_UDP_SESSIONS, TunTransparentEngine, TunUdpSessionTable};
use crate::tun_udp::{TunLoopGuard, UdpTransportKind, build_udp_reply_packet};

/// Configuration parsed from `flx_tunnel_start_with_fd(..., config_json)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TunPumpConfig {
    pub mtu: u16,
    pub fake_ip_cidr: String,
    pub mode: RoutingMode,
    pub primary_outbound: String,
    pub dns_fake_ip_enabled: bool,
    pub udp_forward_target: Option<SocketAddr>,
    pub udp_timeout_ms: u64,
    pub utun_pi_header: Option<bool>,
    #[serde(default)]
    pub local_mesh_ipv4: Option<Ipv4Addr>,
    #[serde(default)]
    pub mesh_subnets: Vec<String>,
}

impl Default for TunPumpConfig {
    fn default() -> Self {
        Self {
            mtu: 1500,
            fake_ip_cidr: "198.18.0.0/15".to_string(),
            mode: RoutingMode::Rule,
            primary_outbound: "direct".to_string(),
            dns_fake_ip_enabled: true,
            udp_forward_target: None,
            udp_timeout_ms: 1500,
            utun_pi_header: None,
            local_mesh_ipv4: None,
            mesh_subnets: Vec::new(),
        }
    }
}

impl TunPumpConfig {
    /// Parse pump configuration from JSON object passed across FFI or desktop handoff.
    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Ok(Self::default());
        }
        let val: serde_json::Value =
            flx_core::parse_strict_json_str(trimmed).map_err(|e| e.to_string())?;
        let obj = val
            .as_object()
            .ok_or_else(|| "config_json must be a JSON object".to_string())?;
        let mut cfg = Self::default();
        let str_field = |a: &str, b: &str| {
            obj.get(a)
                .or_else(|| obj.get(b))
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        };
        if let Some(mtu) = obj.get("mtu").and_then(serde_json::Value::as_u64) {
            cfg.mtu = u16::try_from(mtu)
                .map_err(|_| "mtu out of range".to_string())?
                .clamp(576, 65_535);
        }
        if let Some(cidr) = str_field("fake_ip", "fake_ip_cidr") {
            cfg.fake_ip_cidr = cidr.to_string();
        }
        if let Some(m) = obj.get("mode").and_then(serde_json::Value::as_str) {
            cfg.mode = RoutingMode::parse(m).map_err(|e| e.to_string())?;
        }
        if let Some(out) = str_field("primary_outbound", "outbound") {
            cfg.primary_outbound = out.to_string();
        }
        if let Some(b) = obj.get("dns_fake_ip_enabled").and_then(|v| v.as_bool()) {
            cfg.dns_fake_ip_enabled = b;
        }
        if let Some(addr_str) = str_field("udp_forward_target", "dns_upstream") {
            cfg.udp_forward_target = Some(
                addr_str
                    .parse::<SocketAddr>()
                    .map_err(|e| format!("invalid udp_forward_target: {e}"))?,
            );
        }
        if let Some(ms) = obj.get("udp_timeout_ms").and_then(|v| v.as_u64()) {
            cfg.udp_timeout_ms = ms.clamp(100, 30_000);
        }
        if let Some(pi) = obj.get("utun_pi_header").and_then(|v| v.as_bool()) {
            cfg.utun_pi_header = Some(pi);
        }
        if let Some(ip_str) = str_field("local_mesh_ipv4", "mesh_ipv4") {
            cfg.local_mesh_ipv4 = Some(
                ip_str
                    .parse::<Ipv4Addr>()
                    .map_err(|e| format!("invalid local_mesh_ipv4: {e}"))?,
            );
        }
        if let Some(arr) = obj.get("mesh_subnets").and_then(|v| v.as_array()) {
            cfg.mesh_subnets = arr
                .iter()
                .filter_map(|v| v.as_str().map(str::trim).filter(|s| !s.is_empty()))
                .map(String::from)
                .collect();
        }
        Ok(cfg)
    }

    pub fn to_tun_config(&self) -> TunConfig {
        TunConfig {
            mtu: self.mtu,
            fake_ip_cidr: self.fake_ip_cidr.clone(),
            ..TunConfig::default()
        }
    }
}

/// Live snapshot of TUN packet pump telemetry.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TunPumpStats {
    pub packets_rx: u64,
    pub packets_tx: u64,
    pub udp_packets: u64,
    pub dns_packets: u64,
    pub quic_packets: u64,
    pub tcp_packets: u64,
    pub icmp_packets: u64,
    pub rejected_packets: u64,
    pub loop_bypassed: u64,
    pub dropped_invalid: u64,
    pub l3_fast_path: u64,
}

/// Action returned by `TunPacketPipeline::process_raw_frame` to the I/O pump loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TunPumpDecision {
    ReplyFrame(Vec<u8>),
    ForwardUdp {
        src: SocketAddr,
        dst: SocketAddr,
        target: SocketAddr,
        payload: Vec<u8>,
        utun_pi: Option<[u8; 4]>,
    },
    L3FastPath {
        outbound: String,
        tunnel_kind: L3TunnelKind,
        dst_ip: IpAddr,
        raw_packet: Vec<u8>,
        utun_pi: Option<[u8; 4]>,
    },
    NoReply,
    Dropped,
}

/// Strip optional 4-byte macOS/iOS `utun` protocol-family header (`AF_INET = 2`, `AF_INET6 = 30`).
pub fn strip_utun_pi_header(raw: &[u8]) -> (Option<[u8; 4]>, &[u8]) {
    if raw.len() >= 24 && raw[0] == 0 && raw[1] == 0 && raw[2] == 0 {
        let af = raw[3];
        let next_ver = raw[4] >> 4;
        if (af == 2 && next_ver == 4) || ((af == 30 || af == 10) && next_ver == 6) {
            return (Some([raw[0], raw[1], raw[2], raw[3]]), &raw[4..]);
        }
    }
    (None, raw)
}

/// Re-attach a 4-byte `utun` protocol-family header when the inbound frame carried one.
pub fn wrap_utun_pi_header(pi: Option<[u8; 4]>, l3_packet: Vec<u8>) -> Vec<u8> {
    match pi {
        Some(hdr) => {
            let mut out = Vec::with_capacity(4 + l3_packet.len());
            out.extend_from_slice(&hdr);
            out.extend_from_slice(&l3_packet);
            out
        }
        None => l3_packet,
    }
}

/// Stateful pure-safe packet pipeline driving `TunTransparentEngine` over incoming TUN frames.
#[derive(Debug)]
pub struct TunPacketPipeline {
    pub config: TunPumpConfig,
    pub engine: TunTransparentEngine,
    pub fake_ip_pool: FakeIpPool,
    pub routing: RoutingEngine,
    pub stats: TunPumpStats,
}

impl TunPacketPipeline {
    pub fn new(config: TunPumpConfig, kill_switch: KillSwitch, routing: RoutingEngine) -> Self {
        let mut l3_router = L3FastPathRouter::new(kill_switch.clone());
        l3_router.set_mesh_subnets(&config.mesh_subnets);
        let processor = TunPacketProcessor::new(l3_router, kill_switch);
        let engine = TunTransparentEngine {
            processor,
            loop_guard: TunLoopGuard::default(),
            udp_sessions: TunUdpSessionTable::with_capacity(MAX_TUN_UDP_SESSIONS),
            effective_mode: CaptureMode::TunActive,
        };
        Self {
            config,
            engine,
            fake_ip_pool: FakeIpPool::default(),
            routing,
            stats: TunPumpStats::default(),
        }
    }

    pub fn set_local_mesh_ipv4(&mut self, ip: Option<Ipv4Addr>) {
        self.config.local_mesh_ipv4 = ip;
    }

    pub fn set_mesh_subnets(&mut self, cidrs: &[String]) {
        self.config.mesh_subnets = cidrs.to_vec();
        self.engine.processor.l3_router.set_mesh_subnets(cidrs);
    }

    /// Synthesize an authentic ICMPv4 Echo Reply for an inbound Mesh Echo Request targeting
    /// this device's own `local_mesh_ipv4` (used when OS TUN echo is absent/sandboxed).
    pub fn reply_to_local_mesh_icmp(
        &mut self,
        ip_packet: &[u8],
        utun_pi: Option<[u8; 4]>,
    ) -> Option<Vec<u8>> {
        let self_ip = self.config.local_mesh_ipv4?;
        let parsed = parse_l3_packet(ip_packet).ok()?;
        if parsed.proto != IpProtocol::Icmp || parsed.dst_ip != IpAddr::V4(self_ip) {
            return None;
        }
        let reply = build_icmp_echo_reply_from_request(ip_packet, DEFAULT_ICMP_TTL)?;
        self.stats.packets_tx = self.stats.packets_tx.saturating_add(1);
        Some(wrap_utun_pi_header(utun_pi, reply))
    }

    /// Process a single raw frame read from a TUN file descriptor or socketpair.
    pub fn process_raw_frame(&mut self, raw: &[u8]) -> TunPumpDecision {
        self.stats.packets_rx = self.stats.packets_rx.saturating_add(1);
        let (detected_pi, ip_bytes) = match self.config.utun_pi_header {
            Some(false) => (None, raw),
            _ => strip_utun_pi_header(raw),
        };
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let action = self.engine.route_packet(
            ip_bytes,
            None,
            &self.fake_ip_pool,
            &self.routing,
            self.config.mode,
            &self.config.primary_outbound,
            now_ms,
        );
        match action {
            TunProcessAction::DropInvalid { .. } => {
                self.stats.dropped_invalid = self.stats.dropped_invalid.saturating_add(1);
                TunPumpDecision::Dropped
            }
            TunProcessAction::LoopBypass { .. } => {
                self.stats.loop_bypassed = self.stats.loop_bypassed.saturating_add(1);
                TunPumpDecision::NoReply
            }
            TunProcessAction::L3FastPath {
                outbound,
                tunnel_kind,
                dst_ip,
                raw_packet,
            } => {
                if parse_l3_packet(&raw_packet).is_ok_and(|p| p.proto == IpProtocol::Icmp) {
                    self.stats.icmp_packets = self.stats.icmp_packets.saturating_add(1);
                    if tunnel_kind == L3TunnelKind::Mesh
                        && let Some(reply) = self.reply_to_local_mesh_icmp(&raw_packet, detected_pi)
                    {
                        return TunPumpDecision::ReplyFrame(reply);
                    }
                }
                self.stats.l3_fast_path = self.stats.l3_fast_path.saturating_add(1);
                TunPumpDecision::L3FastPath {
                    outbound,
                    tunnel_kind,
                    dst_ip,
                    raw_packet,
                    utun_pi: detected_pi,
                }
            }
            TunProcessAction::RejectWithPacket {
                response_packet, ..
            } => {
                self.stats.rejected_packets = self.stats.rejected_packets.saturating_add(1);
                match response_packet {
                    Some(pkt) => {
                        self.stats.packets_tx = self.stats.packets_tx.saturating_add(1);
                        TunPumpDecision::ReplyFrame(wrap_utun_pi_header(detected_pi, pkt))
                    }
                    None => TunPumpDecision::NoReply,
                }
            }
            TunProcessAction::L4UserspaceProxy {
                src,
                dst_ip,
                dst_port,
                proto,
                udp_kind,
                ..
            } => self.handle_l4(
                ip_bytes,
                src,
                dst_ip,
                dst_port,
                proto,
                udp_kind,
                detected_pi,
            ),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_l4(
        &mut self,
        ip_bytes: &[u8],
        src: SocketAddr,
        dst_ip: IpAddr,
        dst_port: u16,
        proto: IpProtocol,
        udp_kind: Option<UdpTransportKind>,
        utun_pi: Option<[u8; 4]>,
    ) -> TunPumpDecision {
        match proto {
            IpProtocol::Tcp => {
                self.stats.tcp_packets = self.stats.tcp_packets.saturating_add(1);
                TunPumpDecision::NoReply
            }
            IpProtocol::Udp => {
                self.stats.udp_packets = self.stats.udp_packets.saturating_add(1);
                match udp_kind {
                    Some(UdpTransportKind::Dns) => {
                        self.stats.dns_packets = self.stats.dns_packets.saturating_add(1);
                    }
                    Some(UdpTransportKind::Quic) => {
                        self.stats.quic_packets = self.stats.quic_packets.saturating_add(1);
                    }
                    _ => {}
                }
                let Ok(parsed) = parse_l3_packet(ip_bytes) else {
                    return TunPumpDecision::Dropped;
                };
                let dst = SocketAddr::new(dst_ip, dst_port);
                if let Some(target) = self.config.udp_forward_target {
                    return TunPumpDecision::ForwardUdp {
                        src,
                        dst,
                        target,
                        payload: parsed.payload.to_vec(),
                        utun_pi,
                    };
                }
                if self.config.dns_fake_ip_enabled
                    && dst_port == 53
                    && let Some(dns_reply) =
                        synthesize_fake_ip_dns_reply(&mut self.fake_ip_pool, parsed.payload)
                    && let Some(reply_pkt) = build_udp_reply_packet(src, dst, &dns_reply)
                {
                    self.stats.packets_tx = self.stats.packets_tx.saturating_add(1);
                    return TunPumpDecision::ReplyFrame(wrap_utun_pi_header(utun_pi, reply_pkt));
                }
                TunPumpDecision::NoReply
            }
            _ => TunPumpDecision::NoReply,
        }
    }
}
