//! P1 OpenVPN lossless `.ovpn` importer & UDP/TCP wire framing (Apache-2.0, zero GPL).

use std::collections::BTreeMap;
use std::io::{Error, ErrorKind};

use flx_core::{OutboundNode, OutboundProtocol};
use serde::{Deserialize, Serialize};

pub const MAX_OVPN_PACKET: usize = 16_384;
pub const MAX_CSTP_PAYLOAD: usize = 16_384;
pub const MAX_IKE_PACKET: usize = 16_384;
pub const MAX_XML_DOC_BYTES: usize = 65_536;

/// OpenVPN transport protocol parsed from `.ovpn`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OvpnProto {
    Udp,
    Tcp,
}

/// Lossless `.ovpn` profile fields imported without invoking GPL OpenVPN binaries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OvpnConfig {
    pub remote_host: String,
    pub remote_port: u16,
    pub proto: OvpnProto,
    pub cipher: String,
    pub auth: Option<String>,
    pub ca_ref: Option<String>,
    pub ca_inline_pem: Option<String>,
    pub dev: String,
}

impl OvpnConfig {
    /// Parse an `.ovpn` configuration file losslessly (`remote`/`proto`/`cipher`/`auth`/`ca`).
    pub fn parse(raw: &str) -> Result<Self, Error> {
        if raw.len() > MAX_XML_DOC_BYTES {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "ovpn config exceeds 64 KiB cap",
            ));
        }
        let mut remote_host: Option<String> = None;
        let mut remote_port: u16 = 1194;
        let mut proto = OvpnProto::Udp;
        let mut cipher = "AES-256-GCM".to_string();
        let mut auth: Option<String> = None;
        let mut ca_ref: Option<String> = None;
        let mut ca_inline_pem: Option<String> = None;
        let mut dev = "tun".to_string();

        let mut in_ca_block = false;
        let mut ca_buf = String::new();

        for line in raw.lines() {
            let trimmed = line.trim();
            if in_ca_block {
                if trimmed.eq_ignore_ascii_case("</ca>") {
                    in_ca_block = false;
                    ca_inline_pem = Some(ca_buf.trim().to_string());
                } else {
                    ca_buf.push_str(line);
                    ca_buf.push('\n');
                }
                continue;
            }
            if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
                continue;
            }
            if trimmed.eq_ignore_ascii_case("<ca>") {
                in_ca_block = true;
                ca_buf.clear();
                continue;
            }
            let parts: Vec<&str> = trimmed.split_whitespace().collect();
            if parts.is_empty() {
                continue;
            }
            match parts[0].to_ascii_lowercase().as_str() {
                "remote" if parts.len() >= 2 => {
                    remote_host = Some(parts[1].to_string());
                    if let Some(p) = parts.get(2) {
                        remote_port = p.parse::<u16>().map_err(|_| {
                            Error::new(ErrorKind::InvalidData, format!("invalid ovpn port '{p}'"))
                        })?;
                    }
                    if let Some(pr) = parts.get(3) {
                        proto = parse_ovpn_proto(pr)?;
                    }
                }
                "proto" if parts.len() >= 2 => {
                    proto = parse_ovpn_proto(parts[1])?;
                }
                "cipher" | "data-ciphers" if parts.len() >= 2 => {
                    cipher = parts[1].to_string();
                }
                "auth" if parts.len() >= 2 => {
                    auth = Some(parts[1].to_string());
                }
                "ca" if parts.len() >= 2 => {
                    ca_ref = Some(parts[1..].join(" "));
                }
                "dev" if parts.len() >= 2 => {
                    dev = parts[1].to_string();
                }
                _ => {}
            }
        }
        if in_ca_block {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "unterminated <ca> block in .ovpn",
            ));
        }
        let host = remote_host
            .ok_or_else(|| Error::new(ErrorKind::InvalidData, "missing remote in .ovpn"))?;
        Ok(Self {
            remote_host: host,
            remote_port,
            proto,
            cipher,
            auth,
            ca_ref,
            ca_inline_pem,
            dev,
        })
    }

    pub fn to_outbound_node(&self, name: impl Into<String>) -> OutboundNode {
        let mut opts = BTreeMap::new();
        opts.insert(
            "proto".into(),
            match self.proto {
                OvpnProto::Udp => "udp".into(),
                OvpnProto::Tcp => "tcp".into(),
            },
        );
        opts.insert("cipher".into(), self.cipher.clone());
        opts.insert("dev".into(), self.dev.clone());
        if let Some(ref auth) = self.auth {
            opts.insert("auth".into(), auth.clone());
        }
        if let Some(ref ca) = self.ca_ref {
            opts.insert("ca".into(), ca.clone());
        } else if self.ca_inline_pem.is_some() {
            opts.insert("ca_inline".into(), "true".into());
        }
        OutboundNode {
            name: name.into(),
            protocol: OutboundProtocol::OpenVpn,
            server: self.remote_host.clone(),
            port: self.remote_port,
            credential_ref: None,
            transport_options: opts,
        }
    }
}

fn parse_ovpn_proto(raw: &str) -> Result<OvpnProto, Error> {
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with("tcp") {
        Ok(OvpnProto::Tcp)
    } else if lower.starts_with("udp") {
        Ok(OvpnProto::Udp)
    } else {
        Err(Error::new(
            ErrorKind::InvalidData,
            format!("unsupported ovpn proto '{raw}'"),
        ))
    }
}

/// OpenVPN packet opcodes (upper 5 bits of leading byte).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum OvpnOpcode {
    PControlHardResetClientV2 = 7,
    PControlHardResetServerV2 = 8,
    PDataV2 = 9,
}

/// Wire representation of OpenVPN `P_CONTROL_HARD_RESET_CLIENT_V2` and `P_DATA_V2` frames.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OvpnPacket {
    ControlHardResetClientV2 {
        key_id: u8,
        session_id: u64,
        packet_id: u32,
        payload: Vec<u8>,
    },
    DataV2 {
        key_id: u8,
        peer_id: u32,
        payload: Vec<u8>,
    },
}

impl OvpnPacket {
    pub fn encode_udp(&self) -> Result<Vec<u8>, Error> {
        match self {
            Self::ControlHardResetClientV2 {
                key_id,
                session_id,
                packet_id,
                payload,
            } => {
                if *key_id > 0x07 {
                    return Err(Error::new(ErrorKind::InvalidInput, "ovpn key_id > 7"));
                }
                let total = 14usize
                    .checked_add(payload.len())
                    .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "ovpn length overflow"))?;
                if total > MAX_OVPN_PACKET {
                    return Err(Error::new(ErrorKind::InvalidInput, "ovpn packet > cap"));
                }
                let mut out = Vec::with_capacity(total);
                out.push(((OvpnOpcode::PControlHardResetClientV2 as u8) << 3) | (*key_id & 0x07));
                out.extend_from_slice(&session_id.to_be_bytes());
                out.push(0);
                out.extend_from_slice(&packet_id.to_be_bytes());
                out.extend_from_slice(payload);
                Ok(out)
            }
            Self::DataV2 {
                key_id,
                peer_id,
                payload,
            } => {
                if *key_id > 0x07 || *peer_id > 0x00FF_FFFF {
                    return Err(Error::new(
                        ErrorKind::InvalidInput,
                        "ovpn key_id/peer_id out of range",
                    ));
                }
                let total = 4usize
                    .checked_add(payload.len())
                    .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "ovpn length overflow"))?;
                if total > MAX_OVPN_PACKET {
                    return Err(Error::new(ErrorKind::InvalidInput, "ovpn packet > cap"));
                }
                let mut out = Vec::with_capacity(total);
                out.push(((OvpnOpcode::PDataV2 as u8) << 3) | (*key_id & 0x07));
                let pid = peer_id.to_be_bytes();
                out.extend_from_slice(&pid[1..4]);
                out.extend_from_slice(payload);
                Ok(out)
            }
        }
    }

    pub fn decode_udp(buf: &[u8]) -> Result<Self, Error> {
        if buf.is_empty() || buf.len() > MAX_OVPN_PACKET {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "invalid ovpn packet length",
            ));
        }
        let opcode = buf[0] >> 3;
        let key_id = buf[0] & 0x07;
        match opcode {
            7 => {
                if buf.len() < 14 {
                    return Err(Error::new(
                        ErrorKind::UnexpectedEof,
                        "truncated P_CONTROL_HARD_RESET_CLIENT_V2",
                    ));
                }
                let session_id = u64::from_be_bytes(buf[1..9].try_into().unwrap());
                let ack_len = buf[9] as usize;
                let ack_bytes = ack_len
                    .checked_mul(4)
                    .and_then(|v| v.checked_add(if ack_len > 0 { 8 } else { 0 }))
                    .ok_or_else(|| Error::new(ErrorKind::InvalidData, "ovpn ack overflow"))?;
                let pkt_id_off = 10usize
                    .checked_add(ack_bytes)
                    .ok_or_else(|| Error::new(ErrorKind::InvalidData, "ovpn offset overflow"))?;
                let payload_off = pkt_id_off
                    .checked_add(4)
                    .ok_or_else(|| Error::new(ErrorKind::InvalidData, "ovpn offset overflow"))?;
                if buf.len() < payload_off {
                    return Err(Error::new(
                        ErrorKind::UnexpectedEof,
                        "truncated ovpn ack array",
                    ));
                }
                let packet_id =
                    u32::from_be_bytes(buf[pkt_id_off..payload_off].try_into().unwrap());
                Ok(Self::ControlHardResetClientV2 {
                    key_id,
                    session_id,
                    packet_id,
                    payload: buf[payload_off..].to_vec(),
                })
            }
            9 => {
                if buf.len() < 4 {
                    return Err(Error::new(ErrorKind::UnexpectedEof, "truncated P_DATA_V2"));
                }
                let peer_id = u32::from_be_bytes([0, buf[1], buf[2], buf[3]]);
                Ok(Self::DataV2 {
                    key_id,
                    peer_id,
                    payload: buf[4..].to_vec(),
                })
            }
            other => Err(Error::new(
                ErrorKind::InvalidData,
                format!("unsupported ovpn opcode {other}"),
            )),
        }
    }

    pub fn encode_tcp(&self) -> Result<Vec<u8>, Error> {
        let inner = self.encode_udp()?;
        let len = u16::try_from(inner.len())
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "ovpn tcp frame > 65535"))?;
        let mut out = Vec::with_capacity(2 + inner.len());
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(&inner);
        Ok(out)
    }

    pub fn decode_tcp(buf: &[u8]) -> Result<(Self, usize), Error> {
        if buf.len() < 2 {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated ovpn tcp length prefix",
            ));
        }
        let frame_len = u16::from_be_bytes([buf[0], buf[1]]) as usize;
        if frame_len == 0 || frame_len > MAX_OVPN_PACKET {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "invalid ovpn tcp frame length",
            ));
        }
        let end = 2usize
            .checked_add(frame_len)
            .ok_or_else(|| Error::new(ErrorKind::InvalidData, "ovpn tcp length overflow"))?;
        if buf.len() < end {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated ovpn tcp frame body",
            ));
        }
        Ok((Self::decode_udp(&buf[2..end])?, end))
    }
}
