use std::fmt;
use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use flx_core::routing::trie::IpCidr;
use flx_core::{RouteQuery, VecMap};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::killswitch::{KillSwitch, KillSwitchDecision};

/// Native OS TUN backend target.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TunBackend {
    MacOsUtun,
    LinuxTun,
    WindowsWintun,
}

impl TunBackend {
    pub const fn host_default() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOsUtun
        } else if cfg!(target_os = "windows") {
            Self::WindowsWintun
        } else {
            Self::LinuxTun
        }
    }
}

/// Cross-platform virtual NIC configuration (`utun`, `/dev/net/tun`, `Wintun`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TunConfig {
    pub name: String,
    pub backend: TunBackend,
    pub mtu: u16,
    pub ipv4: Ipv4Addr,
    pub fake_ip_cidr: String,
    pub auto_route: bool,
}

impl Default for TunConfig {
    fn default() -> Self {
        Self {
            name: if cfg!(target_os = "macos") {
                "utun9".to_string()
            } else {
                "flx0".to_string()
            },
            backend: TunBackend::host_default(),
            mtu: 1500,
            ipv4: Ipv4Addr::new(198, 18, 0, 1),
            fake_ip_cidr: "198.18.0.0/16".to_string(),
            auto_route: true,
        }
    }
}

/// Clean cross-platform TUN virtual NIC abstraction (zero unsafe FFI in core logic).
pub trait TunDevice: Send + fmt::Debug {
    fn config(&self) -> &TunConfig;
    fn try_read_packet(&mut self) -> Result<Option<Vec<u8>>, Error>;
    fn write_packet(&mut self, packet: &[u8]) -> Result<usize, Error>;
}

/// Real channel-backed virtual TUN device pair for deterministic L3 packet pipeline testing.
#[derive(Debug)]
pub struct VirtualTunDevice {
    config: TunConfig,
    rx: mpsc::Receiver<Vec<u8>>,
    tx: mpsc::Sender<Vec<u8>>,
}

impl VirtualTunDevice {
    pub fn pair(config: TunConfig, capacity: usize) -> (Self, Self) {
        let (tx_a, rx_b) = mpsc::channel(capacity.max(16));
        let (tx_b, rx_a) = mpsc::channel(capacity.max(16));
        let a = Self {
            config: config.clone(),
            rx: rx_a,
            tx: tx_a,
        };
        let b = Self {
            config,
            rx: rx_b,
            tx: tx_b,
        };
        (a, b)
    }

    pub async fn read_packet_async(&mut self) -> Option<Vec<u8>> {
        self.rx.recv().await
    }
}

impl TunDevice for VirtualTunDevice {
    fn config(&self) -> &TunConfig {
        &self.config
    }

    fn try_read_packet(&mut self) -> Result<Option<Vec<u8>>, Error> {
        match self.rx.try_recv() {
            Ok(pkt) => Ok(Some(pkt)),
            Err(mpsc::error::TryRecvError::Empty) => Ok(None),
            Err(mpsc::error::TryRecvError::Disconnected) => {
                Err(Error::new(ErrorKind::BrokenPipe, "virtual TUN peer closed"))
            }
        }
    }

    fn write_packet(&mut self, packet: &[u8]) -> Result<usize, Error> {
        if packet.len() > self.config.mtu as usize {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "packet exceeds TUN MTU",
            ));
        }
        self.tx
            .try_send(packet.to_vec())
            .map_err(|e| Error::new(ErrorKind::WouldBlock, e.to_string()))?;
        Ok(packet.len())
    }
}

/// Linux `nftables` TProxy configuration parameters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NftablesTproxyConfig {
    pub table_name: String,
    pub tproxy_port: u16,
    pub fwmark: u32,
    pub bypass_cidrs: Vec<String>,
}

impl Default for NftablesTproxyConfig {
    fn default() -> Self {
        Self {
            table_name: "flx_tproxy".to_string(),
            tproxy_port: 7893,
            fwmark: 0x0000_0001,
            bypass_cidrs: vec![
                "127.0.0.0/8".into(),
                "10.0.0.0/8".into(),
                "172.16.0.0/12".into(),
                "192.168.0.0/16".into(),
                "224.0.0.0/4".into(),
            ],
        }
    }
}

/// Generate an atomic Linux `nftables` TProxy ruleset bypassing loopback/LAN and marking outbound proxy traffic.
pub fn generate_nftables_tproxy_rules(cfg: &NftablesTproxyConfig) -> String {
    let bypass_set = cfg.bypass_cidrs.join(", ");
    format!(
        "table inet {table} {{\n\
         \tset bypass_v4 {{\n\
         \t\ttype ipv4_addr\n\
         \t\tflags interval\n\
         \t\telements = {{ {bypass} }}\n\
         \t}}\n\
         \tchain prerouting {{\n\
         \t\ttype filter hook prerouting priority mangle; policy accept;\n\
         \t\tip daddr @bypass_v4 return\n\
         \t\tmeta mark 0x{mark:x} return\n\
         \t\tmeta l4proto {{ tcp, udp }} tproxy to :{port} meta mark set 0x{mark:x} accept\n\
         \t}}\n\
         }}\n",
        table = cfg.table_name,
        bypass = bypass_set,
        mark = cfg.fwmark,
        port = cfg.tproxy_port
    )
}

/// L3 tunnel protocol eligible for zero-unpack direct forwarding (skipping userspace TCP/IP stack).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum L3TunnelKind {
    WireGuard,
    MasqueIp,
    Mesh,
}

/// Decision produced by `L3FastPathRouter::classify_packet`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum L3RouteDecision {
    /// Zero-unpack fast path: forward raw L3 IP packet straight to WireGuard or MASQUE-IP tunnel.
    DirectBypassL3 {
        outbound: String,
        tunnel_kind: L3TunnelKind,
        dst_ip: IpAddr,
    },
    /// Send packet to userspace TCP/UDP stack (Mixed/Fake-IP/L4 protocol outbounds).
    UserspaceStack { dst_ip: IpAddr, ip_proto: u8 },
    /// Drop packet due to armed Kill Switch with unhealthy tunnel.
    DropKillSwitch { dst_ip: IpAddr },
    /// Malformed or unsupported IP packet header.
    InvalidPacket,
}

/// L3 zero-unpack fast-path router classifying raw IPv4/IPv6 packets before userspace TCP/IP termination.
#[derive(Debug, Clone)]
pub struct L3FastPathRouter {
    l3_endpoints: VecMap<SocketAddr, (String, L3TunnelKind)>,
    mesh_subnets: Vec<IpCidr>,
    default_l3_outbound: Option<(String, L3TunnelKind)>,
    kill_switch: KillSwitch,
}

impl L3FastPathRouter {
    pub fn new(kill_switch: KillSwitch) -> Self {
        Self {
            l3_endpoints: VecMap::new(),
            mesh_subnets: Vec::new(),
            default_l3_outbound: None,
            kill_switch,
        }
    }

    /// Register an approved remote peer subnet CIDR for Mesh L3 passthrough (all L3 protocols incl. ICMP).
    /// Rejects default routes, loopback, link-local, Fake-IP (`198.18.0.0/15`), and invalid CIDRs.
    pub fn register_mesh_subnet(&mut self, cidr_str: &str) -> Result<(), String> {
        let parsed = IpCidr::parse(cidr_str.trim())
            .ok_or_else(|| format!("invalid mesh subnet CIDR '{cidr_str}'"))?;
        let prefix = match parsed {
            IpCidr::V4 { prefix, .. } | IpCidr::V6 { prefix, .. } => prefix,
        };
        if prefix <= 1 {
            return Err("default or split-default CIDR forbidden as mesh subnet".to_string());
        }
        const FORBIDDEN: &[&str] = &[
            "127.0.0.0/8",
            "169.254.0.0/16",
            "198.18.0.0/15",
            "224.0.0.0/4",
            "::1/128",
            "fe80::/10",
            "ff00::/8",
        ];
        if FORBIDDEN
            .iter()
            .filter_map(|s| IpCidr::parse(s))
            .any(|f| f.subsumes(&parsed) || parsed.subsumes(&f))
        {
            return Err(format!(
                "mesh subnet '{cidr_str}' overlaps forbidden/Fake-IP range"
            ));
        }
        if !self.mesh_subnets.contains(&parsed) {
            self.mesh_subnets.push(parsed);
        }
        Ok(())
    }

    pub fn clear_mesh_subnets(&mut self) {
        self.mesh_subnets.clear();
    }

    pub fn set_mesh_subnets(&mut self, cidrs: &[String]) {
        self.mesh_subnets.clear();
        for c in cidrs {
            let _ = self.register_mesh_subnet(c);
        }
    }

    pub fn matches_mesh_subnet(&self, ip: IpAddr) -> bool {
        self.mesh_subnets.iter().any(|c| c.contains(ip))
    }

    pub fn mesh_subnets(&self) -> &[IpCidr] {
        &self.mesh_subnets
    }

    /// Register a WireGuard or MASQUE peer endpoint for direct L3 bypass.
    pub fn register_l3_endpoint(&mut self, addr: SocketAddr, outbound: String, kind: L3TunnelKind) {
        self.l3_endpoints.insert(addr, (outbound, kind));
    }

    /// Set a global L3 tunnel (e.g. WireGuard or MASQUE `CONNECT-IP`) to forward raw L3 IP packets
    /// directly without userspace TCP/IP unpacking.
    pub fn set_default_l3_tunnel(&mut self, outbound: Option<(String, L3TunnelKind)>) {
        self.default_l3_outbound = outbound;
    }

    /// Inspect raw IPv4/IPv6 packet header and decide between L3 fast-path bypass, userspace stack, or Kill Switch drop.
    pub fn classify_packet(&self, packet: &[u8]) -> L3RouteDecision {
        let Some((dst_ip, ip_proto, dst_port)) = parse_ip_header(packet) else {
            return L3RouteDecision::InvalidPacket;
        };

        let query = RouteQuery::new(None, Some(dst_ip));
        if let KillSwitchDecision::Block { .. } = self.kill_switch.check_query(&query) {
            return L3RouteDecision::DropKillSwitch { dst_ip };
        }

        if self.matches_mesh_subnet(dst_ip) {
            return L3RouteDecision::DirectBypassL3 {
                outbound: "mesh".to_string(),
                tunnel_kind: L3TunnelKind::Mesh,
                dst_ip,
            };
        }

        if let Some(port) = dst_port {
            let sa = SocketAddr::new(dst_ip, port);
            if let Some((outbound, kind)) = self.l3_endpoints.get(&sa) {
                return L3RouteDecision::DirectBypassL3 {
                    outbound: outbound.clone(),
                    tunnel_kind: *kind,
                    dst_ip,
                };
            }
        }

        if let Some((ref outbound, kind)) = self.default_l3_outbound {
            return L3RouteDecision::DirectBypassL3 {
                outbound: outbound.clone(),
                tunnel_kind: kind,
                dst_ip,
            };
        }

        L3RouteDecision::UserspaceStack { dst_ip, ip_proto }
    }
}

fn parse_ip_header(pkt: &[u8]) -> Option<(IpAddr, u8, Option<u16>)> {
    if pkt.is_empty() {
        return None;
    }
    match pkt[0] >> 4 {
        4 => {
            if pkt.len() < 20 {
                return None;
            }
            let ihl = ((pkt[0] & 0x0f) as usize) * 4;
            if ihl < 20 || pkt.len() < ihl {
                return None;
            }
            let proto = pkt[9];
            let dst = IpAddr::V4(Ipv4Addr::new(pkt[16], pkt[17], pkt[18], pkt[19]));
            let dst_port = if matches!(proto, 6 | 17) && pkt.len() >= ihl + 4 {
                Some(u16::from_be_bytes([pkt[ihl + 2], pkt[ihl + 3]]))
            } else {
                None
            };
            Some((dst, proto, dst_port))
        }
        6 => {
            if pkt.len() < 40 {
                return None;
            }
            let proto = pkt[6];
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&pkt[24..40]);
            let dst = IpAddr::V6(Ipv6Addr::from(octets));
            let dst_port = if matches!(proto, 6 | 17) && pkt.len() >= 44 {
                Some(u16::from_be_bytes([pkt[42], pkt[43]]))
            } else {
                None
            };
            Some((dst, proto, dst_port))
        }
        _ => None,
    }
}
