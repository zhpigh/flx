//! NAT classification types (`NatMappingBehavior`, `DetailedNatType`, `NatStridePattern`)
//! and pure multi-STUN classifiers.

use flx_core::VecSet;
use std::net::SocketAddr;

use serde::{Deserialize, Serialize};

use crate::stun_client::{NatType, is_globally_routable_ip};

/// RFC 4787 NAT mapping behavior classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NatMappingBehavior {
    EndpointIndependent,
    AddressPortDependent,
    Blocked,
    #[default]
    Unknown,
}

/// Fine-grained NAT mapping and filtering behavior classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DetailedNatType {
    OpenInternet,
    FullCone,
    RestrictedCone,
    PortRestrictedCone,
    Symmetric,
    UdpBlocked,
    #[default]
    Unknown,
}

impl DetailedNatType {
    pub const fn can_assist_peer_relay(self) -> bool {
        matches!(
            self,
            Self::OpenInternet | Self::FullCone | Self::RestrictedCone
        )
    }

    pub const fn is_cone(self) -> bool {
        matches!(
            self,
            Self::FullCone | Self::RestrictedCone | Self::PortRestrictedCone
        )
    }

    pub const fn needs_birthday_punch(self) -> bool {
        matches!(self, Self::Symmetric)
    }

    pub const fn mapping_behavior(self) -> NatMappingBehavior {
        match self {
            Self::OpenInternet
            | Self::FullCone
            | Self::RestrictedCone
            | Self::PortRestrictedCone => NatMappingBehavior::EndpointIndependent,
            Self::Symmetric => NatMappingBehavior::AddressPortDependent,
            Self::UdpBlocked => NatMappingBehavior::Blocked,
            Self::Unknown => NatMappingBehavior::Unknown,
        }
    }

    pub const fn to_coarse(self) -> NatType {
        match self {
            Self::OpenInternet => NatType::OpenInternet,
            Self::FullCone | Self::RestrictedCone | Self::PortRestrictedCone => {
                NatType::FullOrRestrictedCone
            }
            Self::Symmetric => NatType::Symmetric,
            Self::UdpBlocked => NatType::UdpBlocked,
            Self::Unknown => NatType::Unknown,
        }
    }
}

/// Port allocation stride inferred across distinct STUN server observations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NatStridePattern {
    Fixed,
    Sequential { delta: i32 },
    Random,
}

impl NatStridePattern {
    pub const fn port_stride(self) -> Option<i32> {
        match self {
            Self::Fixed => Some(0),
            Self::Sequential { delta } => Some(delta),
            Self::Random => None,
        }
    }
}

/// Single verified STUN server reflexive observation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StunObservation {
    pub server: SocketAddr,
    pub mapped_addr: SocketAddr,
    pub rtt_ms: u32,
}

/// Result of multi-STUN probing and NAT classification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConcurrentStunReport {
    pub local_addr: SocketAddr,
    pub observations: Vec<StunObservation>,
    pub nat_type: DetailedNatType,
    pub stride: NatStridePattern,
    pub change_ip_supported: bool,
    pub change_port_supported: bool,
    pub probes_attempted: usize,
    pub probes_succeeded: usize,
    pub best_rtt_ms: Option<u32>,
}

impl ConcurrentStunReport {
    pub const fn mapping_behavior(&self) -> NatMappingBehavior {
        self.nat_type.mapping_behavior()
    }

    pub const fn port_stride(&self) -> Option<i32> {
        self.stride.port_stride()
    }

    pub fn latest_mapped_addr(&self) -> Option<SocketAddr> {
        self.observations.last().map(|o| o.mapped_addr)
    }
}

/// Pure classifier returning `(DetailedNatType, NatStridePattern)`.
pub fn classify_detailed_nat(
    local_addr: SocketAddr,
    observations: &[StunObservation],
    change_ip_ok: bool,
    change_port_ok: bool,
    probes_attempted: usize,
) -> (DetailedNatType, NatStridePattern) {
    if probes_attempted == 0 {
        return (DetailedNatType::Unknown, NatStridePattern::Fixed);
    }
    if observations.is_empty() {
        return (DetailedNatType::UdpBlocked, NatStridePattern::Fixed);
    }
    let unique_mapped: VecSet<SocketAddr> = observations.iter().map(|o| o.mapped_addr).collect();
    if unique_mapped.len() >= 2 {
        let stride = infer_port_stride(observations);
        return (DetailedNatType::Symmetric, stride);
    }
    let mapped = observations[0].mapped_addr;
    if mapped == local_addr && is_globally_routable_ip(mapped.ip()) {
        return (DetailedNatType::OpenInternet, NatStridePattern::Fixed);
    }
    if change_ip_ok {
        return (DetailedNatType::FullCone, NatStridePattern::Fixed);
    }
    if change_port_ok {
        return (DetailedNatType::RestrictedCone, NatStridePattern::Fixed);
    }
    (DetailedNatType::PortRestrictedCone, NatStridePattern::Fixed)
}

/// Infer port allocation stride from ordered multi-STUN observations.
pub fn infer_port_stride(observations: &[StunObservation]) -> NatStridePattern {
    if observations.len() < 2 {
        return NatStridePattern::Fixed;
    }
    let ports: Vec<i32> = observations
        .iter()
        .map(|o| i32::from(o.mapped_addr.port()))
        .collect();
    if ports.iter().all(|&p| p == ports[0]) {
        return NatStridePattern::Fixed;
    }
    let first_delta = ports[1] - ports[0];
    if first_delta != 0
        && first_delta.abs() <= 64
        && ports.windows(2).all(|w| w[1] - w[0] == first_delta)
    {
        return NatStridePattern::Sequential { delta: first_delta };
    }
    NatStridePattern::Random
}
