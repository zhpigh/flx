//! NAT traversal codecs & candidate ranking:
//! - RFC 5389 STUN Binding Request / Success Response (XOR-MAPPED-ADDRESS IPv4 & IPv6)
//! - UPnP / NAT-PMP / PCP port-mapping descriptors
//! - RFC 8445 ICE candidate priority ordering (`IPv6 Direct > LAN Direct > STUN Hole-Punch > 443 Relay`)
//! - Disco real-time probe wire frames (`DiscoPing`, `DiscoPong`, `DiscoCallMeMaybe`)

use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use serde::{Deserialize, Serialize};

pub const STUN_MAGIC_COOKIE: u32 = 0x2112_A442;
pub const STUN_BINDING_REQUEST: u16 = 0x0001;
pub const STUN_BINDING_SUCCESS: u16 = 0x0101;
pub const STUN_ATTR_XOR_MAPPED_ADDRESS: u16 = 0x0020;
pub const MAX_STUN_PACKET_BYTES: usize = 1280;
pub const MAX_DISCO_PACKET_BYTES: usize = 1024;

/// Decoded RFC 5389 STUN Binding packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StunPacket {
    pub msg_type: u16,
    pub transaction_id: [u8; 12],
    pub xor_mapped_addr: Option<SocketAddr>,
}

impl StunPacket {
    pub fn binding_request(transaction_id: [u8; 12]) -> Self {
        Self {
            msg_type: STUN_BINDING_REQUEST,
            transaction_id,
            xor_mapped_addr: None,
        }
    }

    pub fn binding_success(transaction_id: [u8; 12], mapped: SocketAddr) -> Self {
        Self {
            msg_type: STUN_BINDING_SUCCESS,
            transaction_id,
            xor_mapped_addr: Some(mapped),
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut attr = Vec::new();
        if let Some(addr) = self.xor_mapped_addr {
            let xport = addr.port() ^ ((STUN_MAGIC_COOKIE >> 16) as u16);
            match addr.ip() {
                IpAddr::V4(v4) => {
                    attr.extend_from_slice(&STUN_ATTR_XOR_MAPPED_ADDRESS.to_be_bytes());
                    attr.extend_from_slice(&8u16.to_be_bytes());
                    attr.push(0x00);
                    attr.push(0x01); // IPv4
                    attr.extend_from_slice(&xport.to_be_bytes());
                    let xip = u32::from(v4) ^ STUN_MAGIC_COOKIE;
                    attr.extend_from_slice(&xip.to_be_bytes());
                }
                IpAddr::V6(v6) => {
                    attr.extend_from_slice(&STUN_ATTR_XOR_MAPPED_ADDRESS.to_be_bytes());
                    attr.extend_from_slice(&20u16.to_be_bytes());
                    attr.push(0x00);
                    attr.push(0x02); // IPv6
                    attr.extend_from_slice(&xport.to_be_bytes());
                    let mut mask = [0u8; 16];
                    mask[..4].copy_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
                    mask[4..16].copy_from_slice(&self.transaction_id);
                    let octs = v6.octets();
                    for i in 0..16 {
                        attr.push(octs[i] ^ mask[i]);
                    }
                }
            }
        }

        let mut out = Vec::with_capacity(20 + attr.len());
        out.extend_from_slice(&self.msg_type.to_be_bytes());
        out.extend_from_slice(&(attr.len() as u16).to_be_bytes());
        out.extend_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
        out.extend_from_slice(&self.transaction_id);
        out.extend_from_slice(&attr);
        out
    }

    /// Strict bounded RFC 5389 decoder (enforces L-007 length/overflow bounds).
    pub fn decode(buf: &[u8]) -> Result<Self, Error> {
        if buf.len() < 20 || buf.len() > MAX_STUN_PACKET_BYTES {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "invalid STUN packet length",
            ));
        }
        let msg_type = u16::from_be_bytes([buf[0], buf[1]]);
        let msg_len = u16::from_be_bytes([buf[2], buf[3]]) as usize;
        let cookie = u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]);
        if cookie != STUN_MAGIC_COOKIE {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "invalid STUN magic cookie",
            ));
        }
        let total = 20usize
            .checked_add(msg_len)
            .ok_or_else(|| Error::new(ErrorKind::InvalidData, "STUN length overflow"))?;
        if total > buf.len() {
            return Err(Error::new(ErrorKind::UnexpectedEof, "truncated STUN body"));
        }
        let mut tx_id = [0u8; 12];
        tx_id.copy_from_slice(&buf[8..20]);

        let mut xor_mapped_addr = None;
        let mut pos = 20usize;
        while pos + 4 <= total {
            let attr_type = u16::from_be_bytes([buf[pos], buf[pos + 1]]);
            let attr_len = u16::from_be_bytes([buf[pos + 2], buf[pos + 3]]) as usize;
            let val_start = pos + 4;
            let val_end = val_start
                .checked_add(attr_len)
                .ok_or_else(|| Error::new(ErrorKind::InvalidData, "STUN attr length overflow"))?;
            if val_end > total {
                return Err(Error::new(
                    ErrorKind::UnexpectedEof,
                    "truncated STUN attribute",
                ));
            }
            if attr_type == STUN_ATTR_XOR_MAPPED_ADDRESS {
                xor_mapped_addr = parse_xor_mapped(&buf[val_start..val_end], &tx_id)?;
            }
            let padded = (attr_len + 3) & !3;
            pos = val_start
                .checked_add(padded)
                .ok_or_else(|| Error::new(ErrorKind::InvalidData, "STUN padding overflow"))?;
        }

        Ok(Self {
            msg_type,
            transaction_id: tx_id,
            xor_mapped_addr,
        })
    }
}

fn parse_xor_mapped(val: &[u8], tx_id: &[u8; 12]) -> Result<Option<SocketAddr>, Error> {
    if val.len() < 4 {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "truncated XOR-MAPPED-ADDRESS",
        ));
    }
    let family = val[1];
    let xport = u16::from_be_bytes([val[2], val[3]]);
    let port = xport ^ ((STUN_MAGIC_COOKIE >> 16) as u16);
    match family {
        0x01 if val.len() >= 8 => {
            let xip = u32::from_be_bytes([val[4], val[5], val[6], val[7]]);
            let ip = Ipv4Addr::from(xip ^ STUN_MAGIC_COOKIE);
            Ok(Some(SocketAddr::new(IpAddr::V4(ip), port)))
        }
        0x02 if val.len() >= 20 => {
            let mut mask = [0u8; 16];
            mask[..4].copy_from_slice(&STUN_MAGIC_COOKIE.to_be_bytes());
            mask[4..16].copy_from_slice(tx_id);
            let mut ip_bytes = [0u8; 16];
            for i in 0..16 {
                ip_bytes[i] = val[4 + i] ^ mask[i];
            }
            Ok(Some(SocketAddr::new(
                IpAddr::V6(Ipv6Addr::from(ip_bytes)),
                port,
            )))
        }
        _ => Err(Error::new(
            ErrorKind::InvalidData,
            "unsupported XOR-MAPPED-ADDRESS family",
        )),
    }
}

/// Traditional router port-mapping protocol descriptor (UPnP IGD / NAT-PMP / PCP).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NatPortMappingProto {
    UpnpIgd,
    NatPmp,
    Pcp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NatPortMapping {
    pub protocol: NatPortMappingProto,
    pub internal_port: u16,
    pub external_port: u16,
    pub lease_secs: u32,
}

/// RFC 8445 ICE candidate kinds ordered IPv6-first -> LAN -> STUN Hole-Punch -> 443 Relay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IceCandidateKind {
    Ipv6Direct,
    LanDirect,
    StunHolePunch,
    Relay443,
}

impl IceCandidateKind {
    /// RFC 8445 type preference ensuring strict priority:
    /// `IPv6 Direct > LAN Direct > STUN Hole-Punch > 443 DERP/QUIC Relay`.
    pub const fn type_preference(self) -> u32 {
        match self {
            Self::Ipv6Direct => 126,
            Self::LanDirect => 118,
            Self::StunHolePunch => 100,
            Self::Relay443 => 20,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IceCandidate {
    pub kind: IceCandidateKind,
    pub addr: SocketAddr,
    pub priority: u32,
}

impl IceCandidate {
    pub fn new(kind: IceCandidateKind, addr: SocketAddr, local_pref: u16) -> Self {
        let ipv6_bonus: u32 = if addr.is_ipv6() { 1024 } else { 0 };
        let priority = (kind.type_preference() << 24)
            | ((u32::from(local_pref) + ipv6_bonus).min(0xFFFF) << 8)
            | 255;
        Self {
            kind,
            addr,
            priority,
        }
    }
}

/// Sort RFC 8445 ICE candidates in descending priority order (`IPv6 Direct > LAN Direct > STUN > 443 Relay`).
pub fn rank_ice_candidates(mut candidates: Vec<IceCandidate>) -> Vec<IceCandidate> {
    flx_core::compact_sort_by_key(&mut candidates, |a| std::cmp::Reverse(a.priority));
    candidates
}

/// Disco real-time probe wire frame (`"FLXD"` magic + kind + 8-byte nonce + bounded payload).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiscoFrame {
    Ping {
        nonce: [u8; 8],
        sender_tag: [u8; 8],
    },
    Pong {
        nonce: [u8; 8],
        responder_tag: [u8; 8],
    },
    CallMeMaybe {
        nonce: [u8; 8],
    },
}

impl DiscoFrame {
    const MAGIC: &'static [u8; 4] = b"FLXD";
    const KIND_PING: u8 = 0x01;
    const KIND_PONG: u8 = 0x02;
    const KIND_CALL_ME_MAYBE: u8 = 0x03;

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(21);
        out.extend_from_slice(Self::MAGIC);
        match self {
            Self::Ping { nonce, sender_tag } => {
                out.push(Self::KIND_PING);
                out.extend_from_slice(nonce);
                out.extend_from_slice(sender_tag);
            }
            Self::Pong {
                nonce,
                responder_tag,
            } => {
                out.push(Self::KIND_PONG);
                out.extend_from_slice(nonce);
                out.extend_from_slice(responder_tag);
            }
            Self::CallMeMaybe { nonce } => {
                out.push(Self::KIND_CALL_ME_MAYBE);
                out.extend_from_slice(nonce);
            }
        }
        out
    }

    pub fn decode(buf: &[u8]) -> Result<Self, Error> {
        if buf.len() < 13 || buf.len() > MAX_DISCO_PACKET_BYTES {
            return Err(Error::new(ErrorKind::InvalidData, "invalid Disco length"));
        }
        if &buf[0..4] != Self::MAGIC {
            return Err(Error::new(ErrorKind::InvalidData, "invalid Disco magic"));
        }
        let mut nonce = [0u8; 8];
        nonce.copy_from_slice(&buf[5..13]);
        match buf[4] {
            Self::KIND_PING if buf.len() >= 21 => {
                let mut tag = [0u8; 8];
                tag.copy_from_slice(&buf[13..21]);
                Ok(Self::Ping {
                    nonce,
                    sender_tag: tag,
                })
            }
            Self::KIND_PONG if buf.len() >= 21 => {
                let mut tag = [0u8; 8];
                tag.copy_from_slice(&buf[13..21]);
                Ok(Self::Pong {
                    nonce,
                    responder_tag: tag,
                })
            }
            Self::KIND_CALL_ME_MAYBE => Ok(Self::CallMeMaybe { nonce }),
            _ => Err(Error::new(
                ErrorKind::InvalidData,
                "unsupported or truncated Disco frame",
            )),
        }
    }
}
