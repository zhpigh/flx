//! AnyTLS wire protocol framing, authentication handshake, and padding scheme.
//!
//! Byte-for-byte compatible with the `anytls/anytls-go` v1/v2 wire specification:
//! - Handshake immediately after TLS: `sha256(password) (32B) | padding0_len (2B BE) | padding0`
//! - Multiplexed frame header (7 bytes): `cmd (1B) | stream_id (4B BE) | data_len (2B BE) | data`

use std::collections::BTreeMap;
use std::io::{Error, ErrorKind};

use md5::Md5;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::addr::fill_random;

/// Fixed 7-byte wire header size for every AnyTLS multiplexed frame.
pub const ANYTLS_FRAME_HEADER_LEN: usize = 7;

/// AnyTLS handshake password hash size (raw SHA-256 digest).
pub const ANYTLS_PASSWORD_HASH_LEN: usize = 32;

/// Maximum single AnyTLS frame payload size (`u16::MAX`).
pub const ANYTLS_MAX_FRAME_DATA: usize = u16::MAX as usize;

/// Complete AnyTLS v1/v2 binary frame command set (byte-compatible with `anytls-go`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum AnyTlsCommand {
    Waste = 0,
    Syn = 1,
    Psh = 2,
    Fin = 3,
    Settings = 4,
    Alert = 5,
    UpdatePaddingScheme = 6,
    SynAck = 7,
    HeartRequest = 8,
    HeartResponse = 9,
    ServerSettings = 10,
}

impl AnyTlsCommand {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Waste),
            1 => Some(Self::Syn),
            2 => Some(Self::Psh),
            3 => Some(Self::Fin),
            4 => Some(Self::Settings),
            5 => Some(Self::Alert),
            6 => Some(Self::UpdatePaddingScheme),
            7 => Some(Self::SynAck),
            8 => Some(Self::HeartRequest),
            9 => Some(Self::HeartResponse),
            10 => Some(Self::ServerSettings),
            _ => None,
        }
    }
}

/// Configurable per-packet padding bounds for AnyTLS anti-fingerprinting (`cmdWaste` packets).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnyTlsPaddingScheme {
    pub stop_after_packets: usize,
    pub min_padding: u16,
    pub max_padding: u16,
    pub raw_scheme: String,
}

impl Default for AnyTlsPaddingScheme {
    fn default() -> Self {
        Self {
            stop_after_packets: 8,
            min_padding: 16,
            max_padding: 256,
            raw_scheme: "stop=8\n0=30-30\n1=100-400\n2=400-500,c,500-1000,c,500-1000\n3=9-9,500-1000\n4=500-1000\n5=500-1000\n6=500-1000\n7=500-1000".to_string(),
        }
    }
}

impl AnyTlsPaddingScheme {
    /// Compute dynamic padding length for packet index `pkt_idx` within `[min_padding, max_padding]`.
    pub fn padding_for_packet(&self, pkt_idx: usize) -> Result<u16, Error> {
        if pkt_idx >= self.stop_after_packets || self.max_padding == 0 {
            return Ok(0);
        }
        let lo = self.min_padding.min(self.max_padding);
        let hi = self.max_padding.max(self.min_padding);
        if lo == hi {
            return Ok(lo);
        }
        let mut r = [0u8; 2];
        fill_random(&mut r)?;
        let span = u32::from(hi - lo) + 1;
        Ok(lo + (u32::from(u16::from_le_bytes(r)) % span) as u16)
    }

    /// Lowercase hex MD5 digest of the active padding scheme descriptor (`padding-md5` setting).
    pub fn md5_hex(&self) -> String {
        let digest = Md5::digest(self.raw_scheme.as_bytes());
        let mut out = String::with_capacity(32);
        for b in digest {
            use std::fmt::Write;
            let _ = write!(&mut out, "{b:02x}");
        }
        out
    }

    /// Update scheme bounds from a server-pushed `cmdUpdatePaddingScheme` payload.
    pub fn apply_raw_scheme(&mut self, raw: &str) {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return;
        }
        for line in trimmed.lines() {
            if let Some((k, v)) = line.split_once('=')
                && k.trim().eq_ignore_ascii_case("stop")
                && let Ok(stop) = v.trim().parse::<usize>()
            {
                self.stop_after_packets = stop.min(64);
            }
        }
        self.raw_scheme = trimmed.to_string();
    }
}

/// AnyTLS multiplexed binary frame:
/// `[cmd(1B) | stream_id(u32 BE) | data_len(u16 BE) | data(data_len B)]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnyTlsFrame {
    pub cmd: AnyTlsCommand,
    pub stream_id: u32,
    pub data: Vec<u8>,
}

impl AnyTlsFrame {
    pub fn new(cmd: AnyTlsCommand, stream_id: u32, data: Vec<u8>) -> Self {
        Self {
            cmd,
            stream_id,
            data,
        }
    }

    pub fn waste(len: u16) -> Result<Self, Error> {
        let mut data = vec![0u8; len as usize];
        if !data.is_empty() {
            fill_random(&mut data)?;
        }
        Ok(Self::new(AnyTlsCommand::Waste, 0, data))
    }

    pub fn syn(stream_id: u32) -> Self {
        Self::new(AnyTlsCommand::Syn, stream_id, Vec::new())
    }

    pub fn psh(stream_id: u32, data: Vec<u8>) -> Self {
        Self::new(AnyTlsCommand::Psh, stream_id, data)
    }

    pub fn fin(stream_id: u32) -> Self {
        Self::new(AnyTlsCommand::Fin, stream_id, Vec::new())
    }

    pub fn settings(entries: &[(&str, &str)]) -> Self {
        Self::new(AnyTlsCommand::Settings, 0, encode_settings_map(entries))
    }

    pub fn server_settings(entries: &[(&str, &str)]) -> Self {
        Self::new(
            AnyTlsCommand::ServerSettings,
            0,
            encode_settings_map(entries),
        )
    }

    pub fn alert(message: impl Into<String>) -> Self {
        Self::new(AnyTlsCommand::Alert, 0, message.into().into_bytes())
    }

    pub fn syn_ack(stream_id: u32, err_msg: Option<&str>) -> Self {
        let data = err_msg.map(|s| s.as_bytes().to_vec()).unwrap_or_default();
        Self::new(AnyTlsCommand::SynAck, stream_id, data)
    }

    pub fn heart_request() -> Self {
        Self::new(AnyTlsCommand::HeartRequest, 0, Vec::new())
    }

    pub fn heart_response() -> Self {
        Self::new(AnyTlsCommand::HeartResponse, 0, Vec::new())
    }

    /// Encode this frame into wire bytes (`7 + data.len()` bytes).
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        let data_len = u16::try_from(self.data.len())
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "AnyTLS frame data > 65535"))?;
        let mut out = Vec::with_capacity(ANYTLS_FRAME_HEADER_LEN + self.data.len());
        out.push(self.cmd as u8);
        out.extend_from_slice(&self.stream_id.to_be_bytes());
        out.extend_from_slice(&data_len.to_be_bytes());
        out.extend_from_slice(&self.data);
        Ok(out)
    }

    /// Decode a single AnyTLS frame from a byte slice with strict L-007 bounds checks.
    pub fn decode(buf: &[u8]) -> Result<(Self, usize), Error> {
        if buf.len() < ANYTLS_FRAME_HEADER_LEN {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated AnyTLS 7-byte frame header",
            ));
        }
        let cmd = AnyTlsCommand::from_u8(buf[0]).ok_or_else(|| {
            Error::new(
                ErrorKind::InvalidData,
                format!("unknown AnyTLS command 0x{:02x}", buf[0]),
            )
        })?;
        let stream_id = u32::from_be_bytes([buf[1], buf[2], buf[3], buf[4]]);
        let data_len = u16::from_be_bytes([buf[5], buf[6]]) as usize;
        let total = ANYTLS_FRAME_HEADER_LEN
            .checked_add(data_len)
            .ok_or_else(|| Error::new(ErrorKind::InvalidData, "AnyTLS frame length overflow"))?;
        if buf.len() < total {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated AnyTLS frame payload",
            ));
        }
        Ok((
            Self {
                cmd,
                stream_id,
                data: buf[ANYTLS_FRAME_HEADER_LEN..total].to_vec(),
            },
            total,
        ))
    }

    /// Read one AnyTLS frame directly from an async stream.
    pub async fn read_from<R: AsyncRead + Unpin>(reader: &mut R) -> Result<Self, Error> {
        let mut hdr = [0u8; ANYTLS_FRAME_HEADER_LEN];
        reader.read_exact(&mut hdr).await?;
        let cmd = AnyTlsCommand::from_u8(hdr[0]).ok_or_else(|| {
            Error::new(
                ErrorKind::InvalidData,
                format!("unknown AnyTLS command 0x{:02x}", hdr[0]),
            )
        })?;
        let stream_id = u32::from_be_bytes([hdr[1], hdr[2], hdr[3], hdr[4]]);
        let data_len = u16::from_be_bytes([hdr[5], hdr[6]]) as usize;
        let mut data = vec![0u8; data_len];
        if data_len > 0 {
            reader.read_exact(&mut data).await?;
        }
        Ok(Self {
            cmd,
            stream_id,
            data,
        })
    }

    /// Write this AnyTLS frame directly to an async stream (caller controls flush).
    pub async fn write_to<W: AsyncWrite + Unpin>(&self, writer: &mut W) -> Result<(), Error> {
        let wire = self.encode()?;
        writer.write_all(&wire).await
    }
}

/// Compute raw 32-byte `SHA-256(password)` required by the AnyTLS initial handshake.
pub fn anytls_password_hash(password: &str) -> [u8; ANYTLS_PASSWORD_HASH_LEN] {
    let digest = Sha256::digest(password.as_bytes());
    let mut out = [0u8; ANYTLS_PASSWORD_HASH_LEN];
    out.copy_from_slice(&digest);
    out
}

/// Encode the AnyTLS initial client handshake:
/// `sha256(password) (32B) | padding0_len (2B BE) | random padding0`.
pub fn encode_anytls_handshake(password: &str, padding0_len: u16) -> Result<Vec<u8>, Error> {
    let hash = anytls_password_hash(password);
    let mut out = Vec::with_capacity(ANYTLS_PASSWORD_HASH_LEN + 2 + padding0_len as usize);
    out.extend_from_slice(&hash);
    out.extend_from_slice(&padding0_len.to_be_bytes());
    if padding0_len > 0 {
        let start = out.len();
        out.resize(start + padding0_len as usize, 0);
        fill_random(&mut out[start..])?;
    }
    Ok(out)
}

/// Read and discard the initial AnyTLS handshake, returning `(password_sha256, padding0_len)`.
pub async fn read_anytls_handshake<R: AsyncRead + Unpin>(
    reader: &mut R,
) -> Result<([u8; ANYTLS_PASSWORD_HASH_LEN], u16), Error> {
    let mut hash = [0u8; ANYTLS_PASSWORD_HASH_LEN];
    reader.read_exact(&mut hash).await?;
    let mut pad_len_be = [0u8; 2];
    reader.read_exact(&mut pad_len_be).await?;
    let pad_len = u16::from_be_bytes(pad_len_be);
    if pad_len > 0 {
        let mut discard = vec![0u8; pad_len as usize];
        reader.read_exact(&mut discard).await?;
    }
    Ok((hash, pad_len))
}

/// Encode `anytls-go` newline-delimited `key=value` string map used by `cmdSettings` / `cmdServerSettings`.
pub fn encode_settings_map(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut out = String::new();
    for (k, v) in entries {
        out.push_str(k);
        out.push('=');
        out.push_str(v);
        out.push('\n');
    }
    out.into_bytes()
}

/// Parse `anytls-go` newline-delimited `key=value` string map.
pub fn parse_settings_map(data: &[u8]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let text = String::from_utf8_lossy(data);
    for line in text.lines() {
        if let Some((k, v)) = line.split_once('=') {
            let key = k.trim();
            if !key.is_empty() {
                map.insert(key.to_string(), v.trim().to_string());
            }
        }
    }
    map
}

/// Constant-time equality for 32-byte credential hashes.
pub fn constant_time_eq_32(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for i in 0..32 {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}
