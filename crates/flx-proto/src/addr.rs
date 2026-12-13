use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use flx_core::TargetAddr;
use tokio::io::{AsyncRead, AsyncReadExt};

/// Encode a `TargetAddr` in SOCKS5 address wire format (`ATYP | ADDR | PORT_BE`).
/// Used by Shadowsocks, SS2022, and Trojan.
pub fn encode_socks5_addr(target: &TargetAddr, out: &mut Vec<u8>) -> Result<(), Error> {
    match target {
        TargetAddr::Socket(SocketAddr::V4(v4)) => {
            out.push(0x01);
            out.extend_from_slice(&v4.ip().octets());
            out.extend_from_slice(&v4.port().to_be_bytes());
        }
        TargetAddr::Socket(SocketAddr::V6(v6)) => {
            out.push(0x04);
            out.extend_from_slice(&v6.ip().octets());
            out.extend_from_slice(&v6.port().to_be_bytes());
        }
        TargetAddr::Domain(host, port) => {
            if let Ok(ip) = host.parse::<IpAddr>() {
                match ip {
                    IpAddr::V4(v4) => {
                        out.push(0x01);
                        out.extend_from_slice(&v4.octets());
                    }
                    IpAddr::V6(v6) => {
                        out.push(0x04);
                        out.extend_from_slice(&v6.octets());
                    }
                }
            } else {
                let bytes = host.as_bytes();
                let len = u8::try_from(bytes.len())
                    .map_err(|_| Error::new(ErrorKind::InvalidInput, "domain exceeds 255 bytes"))?;
                out.push(0x03);
                out.push(len);
                out.extend_from_slice(bytes);
            }
            out.extend_from_slice(&port.to_be_bytes());
        }
    }
    Ok(())
}

/// Decode a SOCKS5-encoded `TargetAddr` from a byte slice, returning `(addr, bytes_consumed)`.
pub fn decode_socks5_addr_slice(buf: &[u8]) -> Result<(TargetAddr, usize), Error> {
    if buf.is_empty() {
        return Err(Error::new(ErrorKind::UnexpectedEof, "empty address buffer"));
    }
    match buf[0] {
        0x01 => {
            if buf.len() < 7 {
                return Err(Error::new(ErrorKind::UnexpectedEof, "truncated IPv4 addr"));
            }
            let ip = Ipv4Addr::new(buf[1], buf[2], buf[3], buf[4]);
            let port = u16::from_be_bytes([buf[5], buf[6]]);
            Ok((TargetAddr::Socket(SocketAddr::new(IpAddr::V4(ip), port)), 7))
        }
        0x03 => {
            if buf.len() < 2 {
                return Err(Error::new(
                    ErrorKind::UnexpectedEof,
                    "truncated domain length",
                ));
            }
            let len = buf[1] as usize;
            let total = 2 + len + 2;
            if buf.len() < total {
                return Err(Error::new(ErrorKind::UnexpectedEof, "truncated domain"));
            }
            let host = String::from_utf8(buf[2..2 + len].to_vec())
                .map_err(|_| Error::new(ErrorKind::InvalidData, "invalid utf-8 domain"))?;
            let port = u16::from_be_bytes([buf[2 + len], buf[3 + len]]);
            Ok((TargetAddr::Domain(host, port), total))
        }
        0x04 => {
            if buf.len() < 19 {
                return Err(Error::new(ErrorKind::UnexpectedEof, "truncated IPv6 addr"));
            }
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&buf[1..17]);
            let ip = Ipv6Addr::from(octets);
            let port = u16::from_be_bytes([buf[17], buf[18]]);
            Ok((
                TargetAddr::Socket(SocketAddr::new(IpAddr::V6(ip), port)),
                19,
            ))
        }
        other => Err(Error::new(
            ErrorKind::InvalidData,
            format!("unsupported SOCKS5 ATYP 0x{other:02x}"),
        )),
    }
}

/// Read a SOCKS5-encoded `TargetAddr` directly from an async stream.
pub async fn read_socks5_addr<R: AsyncRead + Unpin>(reader: &mut R) -> Result<TargetAddr, Error> {
    let mut atyp = [0u8; 1];
    reader.read_exact(&mut atyp).await?;
    match atyp[0] {
        0x01 => {
            let mut buf = [0u8; 6];
            reader.read_exact(&mut buf).await?;
            let ip = Ipv4Addr::new(buf[0], buf[1], buf[2], buf[3]);
            let port = u16::from_be_bytes([buf[4], buf[5]]);
            Ok(TargetAddr::Socket(SocketAddr::new(IpAddr::V4(ip), port)))
        }
        0x03 => {
            let mut len = [0u8; 1];
            reader.read_exact(&mut len).await?;
            let mut domain = vec![0u8; len[0] as usize];
            let mut port = [0u8; 2];
            reader.read_exact(&mut domain).await?;
            reader.read_exact(&mut port).await?;
            let host = String::from_utf8(domain)
                .map_err(|_| Error::new(ErrorKind::InvalidData, "invalid utf-8 domain"))?;
            Ok(TargetAddr::Domain(host, u16::from_be_bytes(port)))
        }
        0x04 => {
            let mut buf = [0u8; 18];
            reader.read_exact(&mut buf).await?;
            let mut octets = [0u8; 16];
            octets.copy_from_slice(&buf[..16]);
            let ip = Ipv6Addr::from(octets);
            let port = u16::from_be_bytes([buf[16], buf[17]]);
            Ok(TargetAddr::Socket(SocketAddr::new(IpAddr::V6(ip), port)))
        }
        other => Err(Error::new(
            ErrorKind::InvalidData,
            format!("unsupported SOCKS5 ATYP 0x{other:02x}"),
        )),
    }
}

/// Encode an RFC 9000 QUIC variable-length integer (up to 2^62 - 1).
pub fn encode_quic_varint(val: u64, out: &mut Vec<u8>) -> Result<(), Error> {
    if val < (1 << 6) {
        out.push(val as u8);
    } else if val < (1 << 14) {
        let b = (val as u16) | 0x4000;
        out.extend_from_slice(&b.to_be_bytes());
    } else if val < (1 << 30) {
        let b = (val as u32) | 0x8000_0000;
        out.extend_from_slice(&b.to_be_bytes());
    } else if val < (1 << 62) {
        let b = val | 0xC000_0000_0000_0000;
        out.extend_from_slice(&b.to_be_bytes());
    } else {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "QUIC varint exceeds 2^62 - 1",
        ));
    }
    Ok(())
}

/// Decode an RFC 9000 QUIC varint from a slice, returning `(value, bytes_consumed)`.
pub fn decode_quic_varint_slice(buf: &[u8]) -> Result<(u64, usize), Error> {
    if buf.is_empty() {
        return Err(Error::new(ErrorKind::UnexpectedEof, "empty varint"));
    }
    let prefix = buf[0] >> 6;
    let len = 1usize << prefix;
    if buf.len() < len {
        return Err(Error::new(ErrorKind::UnexpectedEof, "truncated varint"));
    }
    let mut val = u64::from(buf[0] & 0x3f);
    for &b in &buf[1..len] {
        val = (val << 8) | u64::from(b);
    }
    Ok((val, len))
}

/// Read an RFC 9000 QUIC varint directly from an async stream.
pub async fn read_quic_varint<R: AsyncRead + Unpin>(reader: &mut R) -> Result<u64, Error> {
    let mut first = [0u8; 1];
    reader.read_exact(&mut first).await?;
    let len = 1usize << (first[0] >> 6);
    let mut val = u64::from(first[0] & 0x3f);
    if len > 1 {
        let mut rest = [0u8; 7];
        reader.read_exact(&mut rest[..len - 1]).await?;
        for &b in &rest[..len - 1] {
            val = (val << 8) | u64::from(b);
        }
    }
    Ok(val)
}

/// Fill a buffer with cryptographically secure random bytes.
pub fn fill_random(buf: &mut [u8]) -> Result<(), Error> {
    getrandom::fill(buf).map_err(|e| Error::other(e.to_string()))
}
