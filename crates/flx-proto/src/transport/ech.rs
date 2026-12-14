use std::io::{Error, ErrorKind};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Serialize};

/// Standard RFC 9460 / draft-ietf-tls-esni ECHConfig version (`0xfe0d`).
pub const ECH_VERSION_DRAFT13_RFC: u16 = 0xfe0d;
/// Hard upper bound on ECHConfigList wire payload (16 KiB) to prevent OOM (L-007).
pub const MAX_ECH_CONFIG_LIST_BYTES: usize = 16_384;
/// Hard upper bound on number of ECHConfig entries inside one ECHConfigList.
pub const MAX_ECH_CONFIGS: usize = 32;

/// HPKE symmetric cipher suite pair `(kdf_id, aead_id)` inside an RFC 9460 `ECHConfig`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EchCipherSuite {
    pub kdf_id: u16,
    pub aead_id: u16,
}

/// Strongly-typed RFC 9460 / ECHConfig entry parsed from DNS HTTPS SvcParam `ech` (`ECHConfigList`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EchConfig {
    pub version: u16,
    pub config_id: u8,
    pub kem_id: u16,
    pub public_key: Vec<u8>,
    pub cipher_suites: Vec<EchCipherSuite>,
    pub maximum_name_length: u8,
    pub public_name: String,
    pub extensions: Vec<u8>,
}

/// Parse a binary `ECHConfigList` (RFC 9460 / TLS ECH) with strict length bounds (L-007).
pub fn parse_ech_config_list(raw: &[u8]) -> Result<Vec<EchConfig>, Error> {
    if raw.len() < 2 {
        return Err(Error::new(
            ErrorKind::UnexpectedEof,
            "truncated ECHConfigList length prefix",
        ));
    }
    let list_len = u16::from_be_bytes([raw[0], raw[1]]) as usize;
    if list_len == 0 || list_len > MAX_ECH_CONFIG_LIST_BYTES {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!("invalid ECHConfigList length {list_len}"),
        ));
    }
    let end = 2usize
        .checked_add(list_len)
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, "ECHConfigList length overflow"))?;
    if raw.len() != end {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "ECHConfigList length does not match buffer size",
        ));
    }

    let mut pos = 2usize;
    let mut configs = Vec::new();
    while pos < end {
        if configs.len() >= MAX_ECH_CONFIGS {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "ECHConfigList exceeds max entry count",
            ));
        }
        if end - pos < 4 {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated ECHConfig header",
            ));
        }
        let version = u16::from_be_bytes([raw[pos], raw[pos + 1]]);
        let body_len = u16::from_be_bytes([raw[pos + 2], raw[pos + 3]]) as usize;
        pos += 4;
        let body_end = pos
            .checked_add(body_len)
            .ok_or_else(|| Error::new(ErrorKind::InvalidData, "ECHConfig body length overflow"))?;
        if body_end > end {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated ECHConfig body",
            ));
        }
        let body = &raw[pos..body_end];
        pos = body_end;
        configs.push(parse_ech_config_body(version, body)?);
    }
    if configs.is_empty() {
        return Err(Error::new(ErrorKind::InvalidData, "empty ECHConfigList"));
    }
    Ok(configs)
}

fn parse_ech_config_body(version: u16, body: &[u8]) -> Result<EchConfig, Error> {
    if body.len() < 5 {
        return Err(Error::new(
            ErrorKind::UnexpectedEof,
            "truncated ECHConfigContents",
        ));
    }
    let config_id = body[0];
    let kem_id = u16::from_be_bytes([body[1], body[2]]);
    let pk_len = u16::from_be_bytes([body[3], body[4]]) as usize;
    if pk_len == 0 {
        return Err(Error::new(ErrorKind::InvalidData, "empty ECH public_key"));
    }
    let pk_end = 5usize
        .checked_add(pk_len)
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, "ECH public_key length overflow"))?;
    if pk_end + 2 > body.len() {
        return Err(Error::new(
            ErrorKind::UnexpectedEof,
            "truncated ECH public_key or cipher_suites length",
        ));
    }
    let public_key = body[5..pk_end].to_vec();

    let cs_len = u16::from_be_bytes([body[pk_end], body[pk_end + 1]]) as usize;
    if cs_len == 0 || cs_len % 4 != 0 {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "invalid ECH cipher_suites length",
        ));
    }
    let cs_start = pk_end + 2;
    let cs_end = cs_start
        .checked_add(cs_len)
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, "ECH cipher_suites overflow"))?;
    if cs_end + 2 > body.len() {
        return Err(Error::new(
            ErrorKind::UnexpectedEof,
            "truncated ECH cipher_suites",
        ));
    }
    let mut cipher_suites = Vec::with_capacity(cs_len / 4);
    for chunk in body[cs_start..cs_end].chunks_exact(4) {
        cipher_suites.push(EchCipherSuite {
            kdf_id: u16::from_be_bytes([chunk[0], chunk[1]]),
            aead_id: u16::from_be_bytes([chunk[2], chunk[3]]),
        });
    }

    let maximum_name_length = body[cs_end];
    let name_len = body[cs_end + 1] as usize;
    if name_len == 0 {
        return Err(Error::new(ErrorKind::InvalidData, "empty ECH public_name"));
    }
    let name_start = cs_end + 2;
    let name_end = name_start
        .checked_add(name_len)
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, "ECH public_name overflow"))?;
    if name_end + 2 > body.len() {
        return Err(Error::new(
            ErrorKind::UnexpectedEof,
            "truncated ECH public_name or extensions length",
        ));
    }
    let public_name = String::from_utf8(body[name_start..name_end].to_vec())
        .map_err(|_| Error::new(ErrorKind::InvalidData, "invalid UTF-8 ECH public_name"))?;

    let ext_len = u16::from_be_bytes([body[name_end], body[name_end + 1]]) as usize;
    let ext_start = name_end + 2;
    let ext_end = ext_start
        .checked_add(ext_len)
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, "ECH extensions overflow"))?;
    if ext_end != body.len() {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "ECH extensions length mismatch",
        ));
    }
    Ok(EchConfig {
        version,
        config_id,
        kem_id,
        public_key,
        cipher_suites,
        maximum_name_length,
        public_name,
        extensions: body[ext_start..ext_end].to_vec(),
    })
}

/// Decode Base64-encoded `ECHConfigList` (as distributed in DNS HTTPS records / proxy URIs).
pub fn parse_ech_config_list_base64(b64: &str) -> Result<Vec<EchConfig>, Error> {
    let raw = STANDARD
        .decode(b64.trim())
        .map_err(|_| Error::new(ErrorKind::InvalidData, "invalid base64 ECHConfigList"))?;
    parse_ech_config_list(&raw)
}

/// Encode strongly-typed `EchConfig` entries into a standard wire `ECHConfigList`.
pub fn encode_ech_config_list(configs: &[EchConfig]) -> Result<Vec<u8>, Error> {
    if configs.is_empty() || configs.len() > MAX_ECH_CONFIGS {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "invalid ECH config count",
        ));
    }
    let mut entries = Vec::new();
    for cfg in configs {
        let mut body = Vec::new();
        let pk_len = u16::try_from(cfg.public_key.len())
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "ECH public_key too long"))?;
        let cs_len = u16::try_from(cfg.cipher_suites.len() * 4)
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "ECH cipher_suites too long"))?;
        let name_len = u8::try_from(cfg.public_name.len())
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "ECH public_name > 255"))?;
        let ext_len = u16::try_from(cfg.extensions.len())
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "ECH extensions too long"))?;
        body.push(cfg.config_id);
        body.extend_from_slice(&cfg.kem_id.to_be_bytes());
        body.extend_from_slice(&pk_len.to_be_bytes());
        body.extend_from_slice(&cfg.public_key);
        body.extend_from_slice(&cs_len.to_be_bytes());
        for cs in &cfg.cipher_suites {
            body.extend_from_slice(&cs.kdf_id.to_be_bytes());
            body.extend_from_slice(&cs.aead_id.to_be_bytes());
        }
        body.push(cfg.maximum_name_length);
        body.push(name_len);
        body.extend_from_slice(cfg.public_name.as_bytes());
        body.extend_from_slice(&ext_len.to_be_bytes());
        body.extend_from_slice(&cfg.extensions);

        let body_len = u16::try_from(body.len())
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "ECHConfig body > 65535"))?;
        entries.extend_from_slice(&cfg.version.to_be_bytes());
        entries.extend_from_slice(&body_len.to_be_bytes());
        entries.extend_from_slice(&body);
    }
    let total_len = u16::try_from(entries.len())
        .map_err(|_| Error::new(ErrorKind::InvalidInput, "ECHConfigList > 65535"))?;
    let mut out = Vec::with_capacity(2 + entries.len());
    out.extend_from_slice(&total_len.to_be_bytes());
    out.extend_from_slice(&entries);
    Ok(out)
}
