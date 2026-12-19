//! Single-master-switch `utun` full-traffic anti-loop guard & lease state (0 `unsafe`).
//!
//! Exempts local outbound proxy sockets, UDS control-plane paths, loopback, RFC1918/ULA LAN,
//! link-local, CGNAT/Mesh, multicast/broadcast, upstream proxy node IPs, and DoH/DoT upstream
//! DNS resolver IPs across TCP, UDP, QUIC, and UDS so transparent takeover never self-loops.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use serde::Serialize;

use crate::dns::UnifiedDnsConfig;

/// Default outbound bypass mark matching `flx-capture::DEFAULT_TUN_BYPASS_FWMARK`.
pub const DEFAULT_UTUN_BYPASS_FWMARK: u32 = 0x0000_0001;

/// SLA ceiling (milliseconds) for sleep-wake / Wi-Fi↔5G `utun` self-healing recovery.
pub const UTUN_SELFHEAL_SLA_MS: u64 = 300;

/// Transport protocol classified by the `utun` anti-loop guard (RSI #06 Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UtunProtocol {
    Tcp,
    Udp,
    Quic,
    Uds,
}

/// Authoritative reason a flow is exempted from `utun` transparent capture (RSI #06 Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UtunLoopBypassReason {
    UdsControlPlane,
    FwmarkBypass,
    TtlLoopGuard,
    LocalOutboundProxy,
    Loopback,
    MulticastOrBroadcast,
    LinkLocal,
    PrivateLan,
    CgnatMesh,
    UpstreamNodeIp,
    DohDotResolver,
}

/// Anti-loop classification result for a single flow/packet (RSI #06 Serialize-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum UtunLoopDecision {
    Capture {
        protocol: UtunProtocol,
    },
    Bypass {
        protocol: UtunProtocol,
        reason: UtunLoopBypassReason,
    },
}

impl UtunLoopDecision {
    pub const fn is_bypass(&self) -> bool {
        matches!(self, Self::Bypass { .. })
    }

    pub const fn bypass_reason(&self) -> Option<UtunLoopBypassReason> {
        match *self {
            Self::Bypass { reason, .. } => Some(reason),
            Self::Capture { .. } => None,
        }
    }
}

/// Flow metadata inspected by [`UtunAntiLoopPolicy::classify_flow`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UtunFlowMeta<'a> {
    pub protocol: UtunProtocol,
    pub src: Option<SocketAddr>,
    pub dst: Option<SocketAddr>,
    pub ttl_or_hop_limit: u8,
    pub fwmark: Option<u32>,
    pub uds_path: Option<&'a str>,
}

impl<'a> UtunFlowMeta<'a> {
    pub const fn ip_flow(protocol: UtunProtocol, src: SocketAddr, dst: SocketAddr) -> Self {
        Self {
            protocol,
            src: Some(src),
            dst: Some(dst),
            ttl_or_hop_limit: 64,
            fwmark: None,
            uds_path: None,
        }
    }

    pub const fn uds(path: &'a str) -> Self {
        Self {
            protocol: UtunProtocol::Uds,
            src: None,
            dst: None,
            ttl_or_hop_limit: 64,
            fwmark: None,
            uds_path: Some(path),
        }
    }

    pub const fn with_ttl(mut self, ttl: u8) -> Self {
        self.ttl_or_hop_limit = ttl;
        self
    }

    pub const fn with_fwmark(mut self, fwmark: u32) -> Self {
        self.fwmark = Some(fwmark);
        self
    }
}

/// Dynamic anti-loop exemption policy synchronized with live daemon state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UtunAntiLoopPolicy {
    pub bypass_fwmark: u32,
    pub min_ttl_or_hop_limit: u8,
    pub local_proxy_addrs: Vec<SocketAddr>,
    pub upstream_node_ips: Vec<IpAddr>,
    pub doh_dot_resolver_ips: Vec<IpAddr>,
    pub uds_paths: Vec<String>,
}

impl Default for UtunAntiLoopPolicy {
    fn default() -> Self {
        Self {
            bypass_fwmark: DEFAULT_UTUN_BYPASS_FWMARK,
            min_ttl_or_hop_limit: 1,
            local_proxy_addrs: Vec::new(),
            upstream_node_ips: Vec::new(),
            doh_dot_resolver_ips: extract_dns_upstream_ips(&UnifiedDnsConfig::default()),
            uds_paths: Vec::new(),
        }
    }
}

impl UtunAntiLoopPolicy {
    /// Replace dynamic exemption sets atomically from normalized daemon state.
    pub fn refresh(
        &mut self,
        local_proxy_addrs: Vec<SocketAddr>,
        upstream_node_ips: Vec<IpAddr>,
        doh_dot_resolver_ips: Vec<IpAddr>,
        uds_paths: Vec<String>,
    ) {
        self.local_proxy_addrs = dedup_addrs(local_proxy_addrs);
        self.upstream_node_ips = dedup_ips(upstream_node_ips);
        self.doh_dot_resolver_ips = dedup_ips(doh_dot_resolver_ips);
        self.uds_paths = uds_paths;
    }

    /// Classify a TCP, UDP, QUIC, or UDS flow against all mandatory anti-loop invariants.
    pub fn classify_flow(&self, flow: &UtunFlowMeta<'_>) -> UtunLoopDecision {
        let bp = |reason| UtunLoopDecision::Bypass {
            protocol: flow.protocol,
            reason,
        };
        if flow.protocol == UtunProtocol::Uds || flow.uds_path.is_some() {
            return bp(UtunLoopBypassReason::UdsControlPlane);
        }
        if self.bypass_fwmark != 0 && flow.fwmark == Some(self.bypass_fwmark) {
            return bp(UtunLoopBypassReason::FwmarkBypass);
        }
        if flow.ttl_or_hop_limit <= self.min_ttl_or_hop_limit {
            return bp(UtunLoopBypassReason::TtlLoopGuard);
        }
        let (src, dst) = (flow.src.map(normalize_addr), flow.dst.map(normalize_addr));
        if src.is_some_and(|s| self.local_proxy_addrs.contains(&s))
            || dst.is_some_and(|d| self.local_proxy_addrs.contains(&d))
        {
            return bp(UtunLoopBypassReason::LocalOutboundProxy);
        }
        if src.is_some_and(|s| s.ip().is_loopback()) || dst.is_some_and(|d| d.ip().is_loopback()) {
            return bp(UtunLoopBypassReason::Loopback);
        }
        if let Some(ip) = dst.map(|d| d.ip()) {
            if is_multicast_or_broadcast_or_unspecified(ip) {
                return bp(UtunLoopBypassReason::MulticastOrBroadcast);
            }
            if is_link_local(ip) {
                return bp(UtunLoopBypassReason::LinkLocal);
            }
            if is_private_lan(ip) {
                return bp(UtunLoopBypassReason::PrivateLan);
            }
            if is_cgnat_mesh(ip) {
                return bp(UtunLoopBypassReason::CgnatMesh);
            }
            if self.upstream_node_ips.contains(&ip) {
                return bp(UtunLoopBypassReason::UpstreamNodeIp);
            }
            if self.doh_dot_resolver_ips.contains(&ip) {
                return bp(UtunLoopBypassReason::DohDotResolver);
            }
        }
        UtunLoopDecision::Capture {
            protocol: flow.protocol,
        }
    }
}

/// Read-only `utun` single-switch lease & self-heal telemetry snapshot (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UtunLeaseSnapshot {
    pub active: bool,
    pub lease_generation: u64,
    pub dns_lease_epoch: u64,
    pub egress_iface: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gateway_v4: Option<Ipv4Addr>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gateway_v6: Option<Ipv6Addr>,
    pub local_proxy_exempt_count: usize,
    pub upstream_node_exempt_count: usize,
    pub doh_dot_exempt_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_heal_reason: Option<String>,
    pub last_heal_duration_us: u64,
    pub total_heals: u64,
    pub startup_recovered: bool,
    pub snapshot_present: bool,
}

/// Extract deduplicated IP literals from all configured DNS/DoH/DoT upstream URLs and socket specs.
pub fn extract_dns_upstream_ips(cfg: &UnifiedDnsConfig) -> Vec<IpAddr> {
    let mut ips = Vec::new();
    for raw in cfg
        .china_upstreams
        .iter()
        .chain(&cfg.overseas_upstreams)
        .chain(&cfg.overseas_fallback_upstreams)
    {
        if let Some(ip) = parse_upstream_spec_ip(raw).map(normalize_ip)
            && !ips.contains(&ip)
        {
            ips.push(ip);
        }
    }
    ips
}

/// Parse an IP address from a DNS/DoH/DoT endpoint spec (`https://1.1.1.1/dns-query`,
/// `tls://1.1.1.1:853`, `https://[2606:4700:4700::1111]/dns-query`, `223.5.5.5:53`, or bare IP).
pub fn parse_upstream_spec_ip(raw: &str) -> Option<IpAddr> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let after = trimmed.split_once("://").map_or(trimmed, |(_, r)| r);
    let auth = after.split(['/', '?', '#']).next().unwrap_or("").trim();
    if let Ok(ip) = auth.parse::<IpAddr>() {
        return Some(ip);
    }
    if let Ok(sa) = auth.parse::<SocketAddr>() {
        return Some(sa.ip());
    }
    if let Some(rest) = auth.strip_prefix('[')
        && let Some((host, _)) = rest.split_once(']')
    {
        return host.parse::<IpAddr>().ok();
    }
    auth.rsplit_once(':')?.0.parse::<IpAddr>().ok()
}

pub fn normalize_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        IpAddr::V4(_) => ip,
    }
}

fn normalize_addr(addr: SocketAddr) -> SocketAddr {
    SocketAddr::new(normalize_ip(addr.ip()), addr.port())
}

fn dedup_ips(ips: Vec<IpAddr>) -> Vec<IpAddr> {
    let mut out = Vec::with_capacity(ips.len());
    for ip in ips.into_iter().map(normalize_ip) {
        if !out.contains(&ip) {
            out.push(ip);
        }
    }
    out
}

fn dedup_addrs(addrs: Vec<SocketAddr>) -> Vec<SocketAddr> {
    let mut out = Vec::with_capacity(addrs.len());
    for a in addrs.into_iter().map(normalize_addr) {
        if !out.contains(&a) {
            out.push(a);
        }
    }
    out
}

fn is_multicast_or_broadcast_or_unspecified(ip: IpAddr) -> bool {
    ip.is_multicast() || ip.is_unspecified() || matches!(ip, IpAddr::V4(v4) if v4.is_broadcast())
}

fn is_link_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_link_local(),
        IpAddr::V6(v6) => (v6.segments()[0] & 0xffc0) == 0xfe80,
    }
}

fn is_private_lan(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_private(),
        IpAddr::V6(v6) => (v6.segments()[0] & 0xfe00) == 0xfc00,
    }
}

fn is_cgnat_mesh(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(v4) if v4.octets()[0] == 100 && (64..=127).contains(&v4.octets()[1]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_default_doh_dot_and_china_dns_ips() {
        let ips = extract_dns_upstream_ips(&UnifiedDnsConfig::default());
        for expected in ["223.5.5.5", "119.29.29.29", "1.1.1.1", "8.8.8.8", "9.9.9.9"] {
            assert!(ips.contains(&expected.parse::<IpAddr>().unwrap()));
        }
        assert_eq!(
            parse_upstream_spec_ip("https://[2606:4700:4700::1111]/dns-query"),
            Some("2606:4700:4700::1111".parse().unwrap())
        );
    }

    #[test]
    fn classifies_tcp_udp_quic_uds_anti_loop_exemptions_and_captures() {
        let mut policy = UtunAntiLoopPolicy::default();
        let mixed: SocketAddr = "127.0.0.1:7890".parse().unwrap();
        policy.refresh(
            vec![mixed],
            vec!["198.51.100.88".parse().unwrap()],
            extract_dns_upstream_ips(&UnifiedDnsConfig::default()),
            vec!["/tmp/flx.sock".into()],
        );
        let src: SocketAddr = "198.18.0.2:50000".parse().unwrap();
        let pub_dst: SocketAddr = "93.184.216.34:443".parse().unwrap();
        assert_eq!(
            policy
                .classify_flow(&UtunFlowMeta::uds("/tmp/flx.sock"))
                .bypass_reason(),
            Some(UtunLoopBypassReason::UdsControlPlane)
        );
        for proto in [UtunProtocol::Tcp, UtunProtocol::Udp, UtunProtocol::Quic] {
            let base = UtunFlowMeta::ip_flow(proto, src, pub_dst);
            assert_eq!(
                policy.classify_flow(&base),
                UtunLoopDecision::Capture { protocol: proto }
            );
            assert_eq!(
                policy.classify_flow(&base.with_fwmark(1)).bypass_reason(),
                Some(UtunLoopBypassReason::FwmarkBypass)
            );
            assert_eq!(
                policy.classify_flow(&base.with_ttl(1)).bypass_reason(),
                Some(UtunLoopBypassReason::TtlLoopGuard)
            );
            assert_eq!(
                policy
                    .classify_flow(&UtunFlowMeta::ip_flow(proto, src, mixed))
                    .bypass_reason(),
                Some(UtunLoopBypassReason::LocalOutboundProxy)
            );
            for (dst, want) in [
                ("127.0.0.1:443", UtunLoopBypassReason::Loopback),
                ("[::1]:443", UtunLoopBypassReason::Loopback),
                ("[::ffff:127.0.0.1]:443", UtunLoopBypassReason::Loopback),
                ("10.0.0.5:443", UtunLoopBypassReason::PrivateLan),
                ("172.16.2.3:443", UtunLoopBypassReason::PrivateLan),
                ("192.168.1.10:443", UtunLoopBypassReason::PrivateLan),
                ("[fd00::1]:443", UtunLoopBypassReason::PrivateLan),
                ("169.254.1.1:443", UtunLoopBypassReason::LinkLocal),
                ("[fe80::1]:443", UtunLoopBypassReason::LinkLocal),
                ("100.64.0.5:443", UtunLoopBypassReason::CgnatMesh),
                ("198.51.100.88:443", UtunLoopBypassReason::UpstreamNodeIp),
                ("1.1.1.1:443", UtunLoopBypassReason::DohDotResolver),
                ("1.1.1.1:853", UtunLoopBypassReason::DohDotResolver),
                ("8.8.8.8:443", UtunLoopBypassReason::DohDotResolver),
                ("223.5.5.5:53", UtunLoopBypassReason::DohDotResolver),
            ] {
                let f = UtunFlowMeta::ip_flow(proto, src, dst.parse().unwrap());
                assert_eq!(policy.classify_flow(&f).bypass_reason(), Some(want));
            }
        }
    }
}
