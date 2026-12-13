//! P1 OpenConnect (AnyConnect CSTP + XML auth) and IKEv2 (RFC 7296) wire codecs.

use std::io::{Error, ErrorKind};

use serde::{Deserialize, Serialize};

use crate::enterprise::{MAX_CSTP_PAYLOAD, MAX_IKE_PACKET, MAX_XML_DOC_BYTES};

/// OpenConnect (AnyConnect) CSTP frame types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CstpType {
    Data = 0x00,
    DpdReq = 0x03,
    DpdResp = 0x04,
    Disconnect = 0x05,
    Keepalive = 0x07,
    Compressed = 0x08,
}

/// OpenConnect CSTP wire frame (`STF\x01 | len(u16 be) | type(u8) | reserved(0x00) | payload`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CstpFrame {
    pub frame_type: CstpType,
    pub payload: Vec<u8>,
}

impl CstpFrame {
    pub const MAGIC: [u8; 4] = [b'S', b'T', b'F', 0x01];

    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        if self.payload.len() > MAX_CSTP_PAYLOAD {
            return Err(Error::new(ErrorKind::InvalidInput, "CSTP payload > cap"));
        }
        let len = self.payload.len() as u16;
        let mut out = Vec::with_capacity(8 + self.payload.len());
        out.extend_from_slice(&Self::MAGIC);
        out.extend_from_slice(&len.to_be_bytes());
        out.push(self.frame_type as u8);
        out.push(0x00);
        out.extend_from_slice(&self.payload);
        Ok(out)
    }

    pub fn decode(buf: &[u8]) -> Result<(Self, usize), Error> {
        if buf.len() < 8 {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated CSTP header",
            ));
        }
        if buf[0..4] != Self::MAGIC {
            return Err(Error::new(ErrorKind::InvalidData, "invalid CSTP magic"));
        }
        let len = u16::from_be_bytes([buf[4], buf[5]]) as usize;
        if len > MAX_CSTP_PAYLOAD {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "CSTP payload exceeds cap",
            ));
        }
        let frame_type = match buf[6] {
            0x00 => CstpType::Data,
            0x03 => CstpType::DpdReq,
            0x04 => CstpType::DpdResp,
            0x05 => CstpType::Disconnect,
            0x07 => CstpType::Keepalive,
            0x08 => CstpType::Compressed,
            other => {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    format!("unknown CSTP frame type 0x{other:02x}"),
                ));
            }
        };
        let end = 8usize
            .checked_add(len)
            .ok_or_else(|| Error::new(ErrorKind::InvalidData, "CSTP length overflow"))?;
        if buf.len() < end {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated CSTP payload",
            ));
        }
        Ok((
            Self {
                frame_type,
                payload: buf[8..end].to_vec(),
            },
            end,
        ))
    }
}

/// Parsed OpenConnect XML `<config-auth>` challenge or login envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenConnectAuthXml {
    pub auth_type: String,
    pub group_access: Option<String>,
    pub auth_id: Option<String>,
    pub username: Option<String>,
    pub session_token: Option<String>,
}

impl OpenConnectAuthXml {
    pub fn build_init_request(group_access: &str) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<config-auth client=\"vpn\" type=\"init\"><version who=\"vpn\">4.10</version><group-access>{group_access}</group-access></config-auth>"
        )
    }

    pub fn parse(xml: &str) -> Result<Self, Error> {
        if xml.len() > MAX_XML_DOC_BYTES {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "OpenConnect XML exceeds 64 KiB cap",
            ));
        }
        if xml.contains("<!ENTITY") || xml.contains("<!DOCTYPE") {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "DTD/ENTITY declarations forbidden in OpenConnect XML",
            ));
        }
        let open_tag = extract_open_tag(xml, "config-auth").ok_or_else(|| {
            Error::new(ErrorKind::InvalidData, "missing <config-auth> root element")
        })?;
        let auth_type = extract_attr(open_tag, "type")
            .ok_or_else(|| Error::new(ErrorKind::InvalidData, "missing config-auth type attr"))?;
        let auth_id = extract_open_tag(xml, "auth").and_then(|t| extract_attr(t, "id"));
        Ok(Self {
            auth_type,
            group_access: extract_tag_text(xml, "group-access"),
            auth_id,
            username: extract_tag_text(xml, "username"),
            session_token: extract_tag_text(xml, "session-token"),
        })
    }
}

fn extract_open_tag<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    let needle = format!("<{tag}");
    let start = xml.find(&needle)?;
    let rest = &xml[start..];
    let end = rest.find('>')?;
    Some(&rest[..=end])
}

fn extract_attr(tag_slice: &str, attr: &str) -> Option<String> {
    let key = format!("{attr}=\"");
    let pos = tag_slice.find(&key)? + key.len();
    let rest = &tag_slice[pos..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn extract_tag_text(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = xml.find(&open)? + open.len();
    let end = xml[start..].find(&close)?;
    Some(xml[start..start + end].trim().to_string())
}

/// RFC 7296 IKEv2 exchange types and constants.
pub const IKEV2_EXCHANGE_SA_INIT: u8 = 34;
pub const IKEV2_EXCHANGE_AUTH: u8 = 35;
pub const IKEV2_VERSION_2_0: u8 = 0x20;
pub const IKEV2_FLAG_INITIATOR: u8 = 0x08;

/// RFC 7296 IKEv2 generic payload (`next_payload(1) | flags(1) | length(2) | body`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IkeV2Payload {
    pub payload_type: u8,
    pub critical: bool,
    pub body: Vec<u8>,
}

/// RFC 7296 28-byte IKEv2 Header + Payload chain (`IKE_SA_INIT` / `IKE_AUTH`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IkeV2Message {
    pub initiator_spi: u64,
    pub responder_spi: u64,
    pub version: u8,
    pub exchange_type: u8,
    pub flags: u8,
    pub message_id: u32,
    pub payloads: Vec<IkeV2Payload>,
}

impl IkeV2Message {
    pub const HEADER_LEN: usize = 28;

    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        let mut body_len = 0usize;
        for p in &self.payloads {
            let plen = 4usize
                .checked_add(p.body.len())
                .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "IKEv2 payload overflow"))?;
            if plen > u16::MAX as usize {
                return Err(Error::new(ErrorKind::InvalidInput, "IKEv2 payload > 65535"));
            }
            body_len = body_len
                .checked_add(plen)
                .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "IKEv2 total overflow"))?;
        }
        let total = Self::HEADER_LEN
            .checked_add(body_len)
            .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "IKEv2 length overflow"))?;
        if total > MAX_IKE_PACKET {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "IKEv2 packet exceeds cap",
            ));
        }
        let first_next = self.payloads.first().map(|p| p.payload_type).unwrap_or(0);
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(&self.initiator_spi.to_be_bytes());
        out.extend_from_slice(&self.responder_spi.to_be_bytes());
        out.push(first_next);
        out.push(self.version);
        out.push(self.exchange_type);
        out.push(self.flags);
        out.extend_from_slice(&self.message_id.to_be_bytes());
        out.extend_from_slice(&(total as u32).to_be_bytes());

        for (idx, p) in self.payloads.iter().enumerate() {
            let next_type = self
                .payloads
                .get(idx + 1)
                .map(|n| n.payload_type)
                .unwrap_or(0);
            let plen = (4 + p.body.len()) as u16;
            out.push(next_type);
            out.push(if p.critical { 0x80 } else { 0x00 });
            out.extend_from_slice(&plen.to_be_bytes());
            out.extend_from_slice(&p.body);
        }
        Ok(out)
    }

    pub fn decode(buf: &[u8]) -> Result<Self, Error> {
        if buf.len() < Self::HEADER_LEN || buf.len() > MAX_IKE_PACKET {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "invalid IKEv2 message size",
            ));
        }
        let initiator_spi = u64::from_be_bytes(buf[0..8].try_into().unwrap());
        let responder_spi = u64::from_be_bytes(buf[8..16].try_into().unwrap());
        let mut cur_type = buf[16];
        let version = buf[17];
        let exchange_type = buf[18];
        let flags = buf[19];
        let message_id = u32::from_be_bytes(buf[20..24].try_into().unwrap());
        let declared_len = u32::from_be_bytes(buf[24..28].try_into().unwrap()) as usize;
        if !(Self::HEADER_LEN..=MAX_IKE_PACKET).contains(&declared_len) || buf.len() < declared_len
        {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "invalid or truncated IKEv2 declared length",
            ));
        }

        let mut payloads = Vec::new();
        let mut off = Self::HEADER_LEN;
        while cur_type != 0 && off < declared_len {
            if declared_len - off < 4 {
                return Err(Error::new(
                    ErrorKind::UnexpectedEof,
                    "truncated IKEv2 payload header",
                ));
            }
            let next_type = buf[off];
            let critical = (buf[off + 1] & 0x80) != 0;
            let plen = u16::from_be_bytes([buf[off + 2], buf[off + 3]]) as usize;
            if plen < 4 {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    "IKEv2 payload length < 4",
                ));
            }
            let end = off.checked_add(plen).ok_or_else(|| {
                Error::new(ErrorKind::InvalidData, "IKEv2 payload offset overflow")
            })?;
            if end > declared_len {
                return Err(Error::new(
                    ErrorKind::UnexpectedEof,
                    "IKEv2 payload exceeds declared message length",
                ));
            }
            payloads.push(IkeV2Payload {
                payload_type: cur_type,
                critical,
                body: buf[off + 4..end].to_vec(),
            });
            off = end;
            cur_type = next_type;
        }
        Ok(Self {
            initiator_spi,
            responder_spi,
            version,
            exchange_type,
            flags,
            message_id,
            payloads,
        })
    }
}
