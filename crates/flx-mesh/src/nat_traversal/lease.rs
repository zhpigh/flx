//! Bounded-timeout PCP -> NAT-PMP port-mapping probe cascade and fail-closed lease manager.

use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use tokio::net::UdpSocket;
use tokio::time::timeout;

use crate::nat::{NatPortMapping, NatPortMappingProto};
use crate::port_mapping::{PCP_PROTO_UDP, PcpMapRequest, encode_pcp_map_request};
use crate::stun_client::encode_nat_pmp_udp_request;

use super::mapping::{
    NatPmpMapResponse, NatPmpResultCode, PcpMapResponse, PcpResultCode,
    decode_nat_pmp_udp_response_detailed, decode_pcp_map_response_detailed,
};

/// Minimum sane router port-mapping lease duration accepted (seconds).
pub const MIN_PORT_MAPPING_LEASE_SECS: u32 = 30;
/// Maximum router port-mapping lease duration clamped locally (seconds).
pub const MAX_PORT_MAPPING_LEASE_SECS: u32 = 86_400;
/// Maximum allowed per-probe timeout so router silence never stalls session establishment.
pub const MAX_PORT_MAPPING_PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// Active verified router port-mapping lease with monotonic renewal & expiry deadlines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortMappingLease {
    pub mapping: NatPortMapping,
    pub external_ip: Option<IpAddr>,
    pub acquired_at: Instant,
    pub renew_after: Instant,
    pub expires_at: Instant,
}

impl PortMappingLease {
    pub fn from_mapping(
        mapping: NatPortMapping,
        external_ip: Option<IpAddr>,
        now: Instant,
    ) -> Self {
        let clamped_secs = mapping
            .lease_secs
            .clamp(MIN_PORT_MAPPING_LEASE_SECS, MAX_PORT_MAPPING_LEASE_SECS);
        let ttl = Duration::from_secs(u64::from(clamped_secs));
        Self {
            mapping,
            external_ip,
            acquired_at: now,
            renew_after: now + (ttl / 2),
            expires_at: now + ttl,
        }
    }

    pub fn is_expired(&self, now: Instant) -> bool {
        now >= self.expires_at
    }

    pub fn needs_renewal(&self, now: Instant) -> bool {
        now >= self.renew_after
    }
}

/// Non-blocking fail-closed outcome of a router port-mapping probe cascade.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortMappingProbeOutcome {
    Mapped(PortMappingLease),
    Rejected {
        protocol: NatPortMappingProto,
        result_code: u16,
        detail: String,
    },
    DegradedTimeout {
        attempts: usize,
    },
}

/// Stateful router port-mapping probe & lease manager (PCP -> NAT-PMP cascade, fail-closed).
#[derive(Debug, Default)]
pub struct PortMappingLeaseManager {
    active_lease: Option<PortMappingLease>,
    last_rejection: Option<(NatPortMappingProto, u16)>,
}

impl PortMappingLeaseManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn active_lease(&self, now: Instant) -> Option<&PortMappingLease> {
        self.active_lease.as_ref().filter(|l| !l.is_expired(now))
    }

    pub fn needs_renewal(&self, now: Instant) -> bool {
        self.active_lease
            .as_ref()
            .is_some_and(|l| l.needs_renewal(now))
    }

    pub fn last_rejection(&self) -> Option<(NatPortMappingProto, u16)> {
        self.last_rejection
    }

    pub fn clear(&mut self) {
        self.active_lease = None;
    }

    /// Execute a bounded-timeout PCP -> NAT-PMP probe cascade.
    /// On router rejection or timeout, clears any stale lease and returns a non-blocking
    /// fail-closed outcome (`Rejected` or `DegradedTimeout`).
    pub async fn probe_and_acquire(
        &mut self,
        gateway_addr: SocketAddr,
        client_ip: IpAddr,
        internal_port: u16,
        requested_lease_secs: u32,
        probe_timeout: Duration,
    ) -> PortMappingProbeOutcome {
        let wait = probe_timeout.clamp(Duration::from_millis(10), MAX_PORT_MAPPING_PROBE_TIMEOUT);
        let lease_secs =
            requested_lease_secs.clamp(MIN_PORT_MAPPING_LEASE_SECS, MAX_PORT_MAPPING_LEASE_SECS);
        let mut attempts = 0usize;
        let mut rejection: Option<(NatPortMappingProto, u16, String)> = None;

        attempts += 1;
        match probe_pcp_once(gateway_addr, client_ip, internal_port, lease_secs, wait).await {
            Ok(resp) if resp.result_code == PcpResultCode::Success => {
                let mapping = NatPortMapping {
                    protocol: NatPortMappingProto::Pcp,
                    internal_port: resp.internal_port,
                    external_port: resp.assigned_external_port,
                    lease_secs: resp.lifetime_secs.max(MIN_PORT_MAPPING_LEASE_SECS),
                };
                let lease = PortMappingLease::from_mapping(
                    mapping,
                    Some(resp.assigned_external_ip),
                    Instant::now(),
                );
                self.active_lease = Some(lease.clone());
                self.last_rejection = None;
                return PortMappingProbeOutcome::Mapped(lease);
            }
            Ok(resp) => {
                let code = u16::from(resp.result_code.as_u8());
                rejection = Some((
                    NatPortMappingProto::Pcp,
                    code,
                    format!("PCP gateway rejected MAP with {:?}", resp.result_code),
                ));
            }
            Err(_) => {}
        }

        attempts += 1;
        match probe_nat_pmp_once(gateway_addr, internal_port, lease_secs, wait).await {
            Ok(resp) if resp.result_code == NatPmpResultCode::Success => {
                let mapping = NatPortMapping {
                    protocol: NatPortMappingProto::NatPmp,
                    internal_port: resp.internal_port,
                    external_port: resp.assigned_external_port,
                    lease_secs: resp.lifetime_secs.max(MIN_PORT_MAPPING_LEASE_SECS),
                };
                let lease = PortMappingLease::from_mapping(mapping, None, Instant::now());
                self.active_lease = Some(lease.clone());
                self.last_rejection = None;
                return PortMappingProbeOutcome::Mapped(lease);
            }
            Ok(resp) => {
                let code = resp.result_code.as_u16();
                rejection = Some((
                    NatPortMappingProto::NatPmp,
                    code,
                    format!("NAT-PMP gateway rejected MAP with {:?}", resp.result_code),
                ));
            }
            Err(_) => {}
        }

        self.active_lease = None;
        if let Some((protocol, result_code, detail)) = rejection {
            self.last_rejection = Some((protocol, result_code));
            PortMappingProbeOutcome::Rejected {
                protocol,
                result_code,
                detail,
            }
        } else {
            PortMappingProbeOutcome::DegradedTimeout { attempts }
        }
    }
}

async fn probe_pcp_once(
    gateway_addr: SocketAddr,
    client_ip: IpAddr,
    internal_port: u16,
    lease_secs: u32,
    wait: Duration,
) -> Result<PcpMapResponse, Error> {
    let mut nonce = [0u8; 12];
    getrandom::fill(&mut nonce).map_err(|_| Error::other("csprng failure"))?;
    let req = PcpMapRequest {
        client_ip,
        nonce,
        protocol: PCP_PROTO_UDP,
        internal_port,
        suggested_external_port: internal_port,
        suggested_external_ip: IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        lifetime_secs: lease_secs,
    };
    let bind = if gateway_addr.is_ipv6() {
        "[::]:0"
    } else {
        "0.0.0.0:0"
    };
    let sock = UdpSocket::bind(bind).await?;
    sock.send_to(&encode_pcp_map_request(&req), gateway_addr)
        .await?;
    let mut buf = [0u8; 128];
    let (n, _) = timeout(wait, sock.recv_from(&mut buf))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "PCP probe timed out"))??;
    decode_pcp_map_response_detailed(&buf[..n], &nonce)
}

async fn probe_nat_pmp_once(
    gateway_addr: SocketAddr,
    internal_port: u16,
    lease_secs: u32,
    wait: Duration,
) -> Result<NatPmpMapResponse, Error> {
    let bind = if gateway_addr.is_ipv6() {
        "[::]:0"
    } else {
        "0.0.0.0:0"
    };
    let sock = UdpSocket::bind(bind).await?;
    let wire = encode_nat_pmp_udp_request(internal_port, internal_port, lease_secs);
    sock.send_to(&wire, gateway_addr).await?;
    let mut buf = [0u8; 64];
    let (n, _) = timeout(wait, sock.recv_from(&mut buf))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "NAT-PMP probe timed out"))??;
    decode_nat_pmp_udp_response_detailed(&buf[..n])
}
