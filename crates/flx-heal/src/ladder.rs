use std::net::SocketAddr;

use serde::{Deserialize, Serialize};

/// Ordered automatic protocol escalation ladder:
/// `Direct (IPv6/IPv4)` -> `UDP/QUIC` -> `TCP+TLS` -> `443 WSS/H3/Chain/Decentralized Relay`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EscalationTier {
    Direct = 1,
    UdpQuic = 2,
    TcpTls = 3,
    #[serde(alias = "relay_443")]
    Relay443 = 4,
}

impl EscalationTier {
    /// Complete ordered list of all escalation tiers for exhaustive round-trip verification.
    pub const ALL: [Self; 4] = [Self::Direct, Self::UdpQuic, Self::TcpTls, Self::Relay443];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::UdpQuic => "udp_quic",
            Self::TcpTls => "tcp_tls",
            Self::Relay443 => "relay_443",
        }
    }

    /// Parse a wire tier string (matching both serde `snake_case` output like `"relay443"`
    /// and human/legacy aliases like `"relay_443"` / `"relay"`). Returns `None` on unknown values.
    pub fn parse_wire(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "direct" => Some(Self::Direct),
            "udp_quic" | "udp" => Some(Self::UdpQuic),
            "tcp_tls" | "tls" => Some(Self::TcpTls),
            "relay443" | "relay_443" | "relay" => Some(Self::Relay443),
            _ => None,
        }
    }
}

/// End-state truth for `flx-heal` (never claims HealthyVerified before real bidirectional probe receipt).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HealState {
    #[default]
    PendingVerify,
    Connecting,
    HealthyVerified,
    CaptivePortalAuth,
    Degraded,
    Failed,
}

/// Root-cause classification covering all 8 disconnect classes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureRootCause {
    None,
    UdpBlocked,
    DpiFirstPacketRst,
    IspThrottled,
    DnsPoisoned,
    CaptivePortalDetected,
    PrimaryRelayDown,
    PmtuBlackhole,
    UpstreamFirewallRequiresProxy,
    AllCandidatesExhausted,
}

/// Concrete transport mechanism used to verify a candidate channel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CandidateTransport {
    DirectTcp,
    UdpQuicProbe,
    TcpTlsStream {
        /// Optional ClientHello/first-write fragmentation size to bypass stateless DPI RST.
        fragment_bytes: Option<usize>,
    },
    HttpConnectProxy {
        proxy_addr: SocketAddr,
        target_host: String,
        target_port: u16,
    },
    Relay443 {
        is_primary: bool,
    },
}

/// A single concrete candidate on the escalation ladder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EscalationCandidate {
    pub name: String,
    pub tier: EscalationTier,
    pub protocol_label: String,
    pub addr: SocketAddr,
    pub transport: CandidateTransport,
}

impl EscalationCandidate {
    pub fn direct(name: impl Into<String>, addr: SocketAddr) -> Self {
        Self {
            name: name.into(),
            tier: EscalationTier::Direct,
            protocol_label: "direct_ipv6_ipv4".to_string(),
            addr,
            transport: CandidateTransport::DirectTcp,
        }
    }

    pub fn udp_quic(
        name: impl Into<String>,
        protocol_label: impl Into<String>,
        addr: SocketAddr,
    ) -> Self {
        Self {
            name: name.into(),
            tier: EscalationTier::UdpQuic,
            protocol_label: protocol_label.into(),
            addr,
            transport: CandidateTransport::UdpQuicProbe,
        }
    }

    pub fn tcp_tls(
        name: impl Into<String>,
        protocol_label: impl Into<String>,
        addr: SocketAddr,
        fragment_bytes: Option<usize>,
    ) -> Self {
        Self {
            name: name.into(),
            tier: EscalationTier::TcpTls,
            protocol_label: protocol_label.into(),
            addr,
            transport: CandidateTransport::TcpTlsStream { fragment_bytes },
        }
    }

    pub fn relay_443(
        name: impl Into<String>,
        protocol_label: impl Into<String>,
        addr: SocketAddr,
        is_primary: bool,
    ) -> Self {
        Self {
            name: name.into(),
            tier: EscalationTier::Relay443,
            protocol_label: protocol_label.into(),
            addr,
            transport: CandidateTransport::Relay443 { is_primary },
        }
    }

    pub fn http_connect_chain(
        name: impl Into<String>,
        proxy_addr: SocketAddr,
        target_host: impl Into<String>,
        target_port: u16,
    ) -> Self {
        Self {
            name: name.into(),
            tier: EscalationTier::Relay443,
            protocol_label: "http_connect_proxy_chain".to_string(),
            addr: proxy_addr,
            transport: CandidateTransport::HttpConnectProxy {
                proxy_addr,
                target_host: target_host.into(),
                target_port,
            },
        }
    }
}

/// Audit record of each real probe attempt along the ladder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProbeAttemptRecord {
    pub candidate: String,
    pub tier: EscalationTier,
    pub protocol_label: String,
    pub ok: bool,
    pub root_cause: FailureRootCause,
    pub rtt_ms: Option<u32>,
    pub throughput_kbps: Option<u32>,
    pub verified_bytes: usize,
    pub detail: String,
}
