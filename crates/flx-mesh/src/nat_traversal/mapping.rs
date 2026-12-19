//! RFC 6887 PCP and RFC 6886 NAT-PMP typed result codes and response wire codecs.

use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv6Addr};

use serde::{Deserialize, Serialize};

use crate::port_mapping::{PCP_MAP_PACKET_LEN, PCP_OPCODE_MAP, PCP_VERSION};

/// RFC 6887 Section 7.4 PCP result codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PcpResultCode {
    Success,
    UnsupportedVersion,
    NotAuthorized,
    MalformedRequest,
    UnsupportedOpcode,
    UnsupportedOption,
    MalformedOption,
    NetworkFailure,
    NoResources,
    UnsupportedProtocol,
    UserExceededQuota,
    CannotProvideExternal,
    AddressMismatch,
    ExcessiveRemotePeers,
    Other(u8),
}

impl PcpResultCode {
    pub const fn from_u8(raw: u8) -> Self {
        match raw {
            0 => Self::Success,
            1 => Self::UnsupportedVersion,
            2 => Self::NotAuthorized,
            3 => Self::MalformedRequest,
            4 => Self::UnsupportedOpcode,
            5 => Self::UnsupportedOption,
            6 => Self::MalformedOption,
            7 => Self::NetworkFailure,
            8 => Self::NoResources,
            9 => Self::UnsupportedProtocol,
            10 => Self::UserExceededQuota,
            11 => Self::CannotProvideExternal,
            12 => Self::AddressMismatch,
            13 => Self::ExcessiveRemotePeers,
            other => Self::Other(other),
        }
    }

    pub const fn as_u8(self) -> u8 {
        match self {
            Self::Success => 0,
            Self::UnsupportedVersion => 1,
            Self::NotAuthorized => 2,
            Self::MalformedRequest => 3,
            Self::UnsupportedOpcode => 4,
            Self::UnsupportedOption => 5,
            Self::MalformedOption => 6,
            Self::NetworkFailure => 7,
            Self::NoResources => 8,
            Self::UnsupportedProtocol => 9,
            Self::UserExceededQuota => 10,
            Self::CannotProvideExternal => 11,
            Self::AddressMismatch => 12,
            Self::ExcessiveRemotePeers => 13,
            Self::Other(v) => v,
        }
    }
}

/// RFC 6886 Section 3.5 NAT-PMP result codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NatPmpResultCode {
    Success,
    UnsupportedVersion,
    NotAuthorizedRefused,
    NetworkFailure,
    OutOfResources,
    UnsupportedOpcode,
    Other(u16),
}

impl NatPmpResultCode {
    pub const fn from_u16(raw: u16) -> Self {
        match raw {
            0 => Self::Success,
            1 => Self::UnsupportedVersion,
            2 => Self::NotAuthorizedRefused,
            3 => Self::NetworkFailure,
            4 => Self::OutOfResources,
            5 => Self::UnsupportedOpcode,
            other => Self::Other(other),
        }
    }

    pub const fn as_u16(self) -> u16 {
        match self {
            Self::Success => 0,
            Self::UnsupportedVersion => 1,
            Self::NotAuthorizedRefused => 2,
            Self::NetworkFailure => 3,
            Self::OutOfResources => 4,
            Self::UnsupportedOpcode => 5,
            Self::Other(v) => v,
        }
    }
}

/// Decoded RFC 6887 PCP `MAP` response carrying typed result code and assigned mapping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PcpMapResponse {
    pub result_code: PcpResultCode,
    pub lifetime_secs: u32,
    pub epoch_secs: u32,
    pub nonce: [u8; 12],
    pub protocol: u8,
    pub internal_port: u16,
    pub assigned_external_port: u16,
    pub assigned_external_ip: IpAddr,
}

/// Decoded RFC 6886 NAT-PMP UDP `MAP` response carrying typed result code and assigned mapping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NatPmpMapResponse {
    pub result_code: NatPmpResultCode,
    pub epoch_secs: u32,
    pub internal_port: u16,
    pub assigned_external_port: u16,
    pub lifetime_secs: u32,
}

fn ip_to_pcp_16(ip: IpAddr) -> [u8; 16] {
    match ip {
        IpAddr::V6(v6) => v6.octets(),
        IpAddr::V4(v4) => v4.to_ipv6_mapped().octets(),
    }
}

/// Encode a 60-byte RFC 6887 PCP `MAP` response frame (both `Success` and explicit error replies).
pub fn encode_pcp_map_response(resp: &PcpMapResponse) -> [u8; PCP_MAP_PACKET_LEN] {
    let mut buf = [0u8; PCP_MAP_PACKET_LEN];
    buf[0] = PCP_VERSION;
    buf[1] = 0x80 | (PCP_OPCODE_MAP & 0x7F);
    buf[3] = resp.result_code.as_u8();
    buf[4..8].copy_from_slice(&resp.lifetime_secs.to_be_bytes());
    buf[8..12].copy_from_slice(&resp.epoch_secs.to_be_bytes());
    buf[24..36].copy_from_slice(&resp.nonce);
    buf[36] = resp.protocol;
    buf[40..42].copy_from_slice(&resp.internal_port.to_be_bytes());
    buf[42..44].copy_from_slice(&resp.assigned_external_port.to_be_bytes());
    buf[44..60].copy_from_slice(&ip_to_pcp_16(resp.assigned_external_ip));
    buf
}

/// Decode a 60-byte RFC 6887 PCP `MAP` response preserving typed error codes while verifying
/// protocol version, response bit, opcode, and 96-bit mapping nonce.
pub fn decode_pcp_map_response_detailed(
    buf: &[u8],
    expected_nonce: &[u8; 12],
) -> Result<PcpMapResponse, Error> {
    if buf.len() < PCP_MAP_PACKET_LEN {
        return Err(Error::new(
            ErrorKind::UnexpectedEof,
            "truncated PCP MAP response",
        ));
    }
    if buf[0] != PCP_VERSION || buf[1] != (0x80 | PCP_OPCODE_MAP) {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "unexpected PCP version or opcode",
        ));
    }
    let mut nonce = [0u8; 12];
    nonce.copy_from_slice(&buf[24..36]);
    if &nonce != expected_nonce {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "PCP response mapping nonce mismatch",
        ));
    }
    let result_code = PcpResultCode::from_u8(buf[3]);
    let lifetime_secs = u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]);
    let epoch_secs = u32::from_be_bytes([buf[8], buf[9], buf[10], buf[11]]);
    let protocol = buf[36];
    let internal_port = u16::from_be_bytes([buf[40], buf[41]]);
    let assigned_external_port = u16::from_be_bytes([buf[42], buf[43]]);
    let mut ip_octets = [0u8; 16];
    ip_octets.copy_from_slice(&buf[44..60]);
    let v6 = Ipv6Addr::from(ip_octets);
    let assigned_external_ip = v6.to_ipv4_mapped().map_or(IpAddr::V6(v6), IpAddr::V4);
    if result_code == PcpResultCode::Success && assigned_external_port == 0 {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "PCP success returned external port 0",
        ));
    }
    Ok(PcpMapResponse {
        result_code,
        lifetime_secs,
        epoch_secs,
        nonce,
        protocol,
        internal_port,
        assigned_external_port,
        assigned_external_ip,
    })
}

/// Encode a 16-byte RFC 6886 NAT-PMP UDP mapping response.
pub fn encode_nat_pmp_udp_response(resp: &NatPmpMapResponse) -> [u8; 16] {
    let mut out = [0u8; 16];
    out[0] = 0;
    out[1] = 129; // 128 | 1 (UDP)
    out[2..4].copy_from_slice(&resp.result_code.as_u16().to_be_bytes());
    out[4..8].copy_from_slice(&resp.epoch_secs.to_be_bytes());
    out[8..10].copy_from_slice(&resp.internal_port.to_be_bytes());
    out[10..12].copy_from_slice(&resp.assigned_external_port.to_be_bytes());
    out[12..16].copy_from_slice(&resp.lifetime_secs.to_be_bytes());
    out
}

/// Decode a 16-byte RFC 6886 NAT-PMP UDP response preserving typed router error codes.
pub fn decode_nat_pmp_udp_response_detailed(buf: &[u8]) -> Result<NatPmpMapResponse, Error> {
    if buf.len() < 16 {
        return Err(Error::new(
            ErrorKind::UnexpectedEof,
            "truncated NAT-PMP response",
        ));
    }
    if buf[0] != 0 || buf[1] != 129 {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "unexpected NAT-PMP version or opcode",
        ));
    }
    let result_code = NatPmpResultCode::from_u16(u16::from_be_bytes([buf[2], buf[3]]));
    let epoch_secs = u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]);
    let internal_port = u16::from_be_bytes([buf[8], buf[9]]);
    let assigned_external_port = u16::from_be_bytes([buf[10], buf[11]]);
    let lifetime_secs = u32::from_be_bytes([buf[12], buf[13], buf[14], buf[15]]);
    if result_code == NatPmpResultCode::Success && assigned_external_port == 0 {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "NAT-PMP success returned external port 0",
        ));
    }
    Ok(NatPmpMapResponse {
        result_code,
        epoch_secs,
        internal_port,
        assigned_external_port,
        lifetime_secs,
    })
}
