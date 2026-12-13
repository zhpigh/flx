use serde::{Deserialize, Serialize};

/// Detected QUIC Initial long-header packet metadata (hook for full QUIC CRYPTO decryption).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuicInitialProbe {
    pub version: u32,
    pub dcid_len: u8,
    pub scid_len: u8,
}

/// Protocol sniffing output from initial payload bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "protocol", rename_all = "snake_case")]
pub enum SniffResult {
    Tls { sni: String },
    Http { host: String },
    QuicInitial(QuicInitialProbe),
    Unknown,
}

/// Inspect initial packet bytes to sniff TLS SNI, HTTP `Host`, or QUIC Initial headers.
pub fn sniff_protocol(payload: &[u8]) -> SniffResult {
    if let Some(sni) = sniff_tls_sni(payload) {
        return SniffResult::Tls { sni };
    }
    if let Some(host) = sniff_http_host(payload) {
        return SniffResult::Http { host };
    }
    if let Some(quic) = sniff_quic_initial(payload) {
        return SniffResult::QuicInitial(quic);
    }
    SniffResult::Unknown
}

/// Pure-Rust TLS ClientHello SNI parser (RFC 6066 extension 0x0000).
pub fn sniff_tls_sni(payload: &[u8]) -> Option<String> {
    // TLS record header: type=0x16 (Handshake), version=0x03 0x00..0x04, length (2 bytes)
    if payload.len() < 9 || payload[0] != 0x16 || payload[1] != 0x03 {
        return None;
    }
    let record_len = u16::from_be_bytes([payload[3], payload[4]]) as usize;
    let record = payload.get(5..5 + record_len).unwrap_or(&payload[5..]);

    // Handshake header: type=0x01 (ClientHello), length (3 bytes)
    if record.len() < 4 || record[0] != 0x01 {
        return None;
    }
    let hs_len = ((record[1] as usize) << 16) | ((record[2] as usize) << 8) | (record[3] as usize);
    let body = record.get(4..4 + hs_len).unwrap_or(&record[4..]);

    // ClientHello: legacy_version (2) + random (32) = 34 bytes
    let mut pos = 34usize;
    if body.len() <= pos {
        return None;
    }
    // session_id
    let sid_len = body[pos] as usize;
    pos += 1 + sid_len;
    if body.len() < pos + 2 {
        return None;
    }
    // cipher_suites
    let cs_len = u16::from_be_bytes([body[pos], body[pos + 1]]) as usize;
    pos += 2 + cs_len;
    if body.len() <= pos {
        return None;
    }
    // compression_methods
    let comp_len = body[pos] as usize;
    pos += 1 + comp_len;
    if body.len() < pos + 2 {
        return None;
    }
    // extensions length
    let ext_total = u16::from_be_bytes([body[pos], body[pos + 1]]) as usize;
    pos += 2;
    let ext_end = (pos + ext_total).min(body.len());

    while pos + 4 <= ext_end {
        let ext_type = u16::from_be_bytes([body[pos], body[pos + 1]]);
        let ext_len = u16::from_be_bytes([body[pos + 2], body[pos + 3]]) as usize;
        pos += 4;
        if pos + ext_len > ext_end {
            break;
        }
        if ext_type == 0x0000 {
            return parse_sni_extension(&body[pos..pos + ext_len]);
        }
        pos += ext_len;
    }
    None
}

fn parse_sni_extension(ext: &[u8]) -> Option<String> {
    if ext.len() < 5 {
        return None;
    }
    let list_len = u16::from_be_bytes([ext[0], ext[1]]) as usize;
    let list = ext.get(2..2 + list_len).unwrap_or(&ext[2..]);
    let mut pos = 0;
    while pos + 3 <= list.len() {
        let name_type = list[pos];
        let name_len = u16::from_be_bytes([list[pos + 1], list[pos + 2]]) as usize;
        pos += 3;
        if pos + name_len > list.len() {
            break;
        }
        if name_type == 0x00 {
            let host = std::str::from_utf8(&list[pos..pos + name_len]).ok()?;
            return Some(host.to_ascii_lowercase());
        }
        pos += name_len;
    }
    None
}

/// Pure-Rust HTTP/1.x `Host:` header sniffer.
pub fn sniff_http_host(payload: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(payload).ok()?;
    let mut lines = text.lines();
    let request_line = lines.next()?;
    let method = request_line.split_whitespace().next()?;
    if !matches!(
        method,
        "GET" | "POST" | "PUT" | "DELETE" | "HEAD" | "OPTIONS" | "PATCH" | "CONNECT"
    ) {
        return None;
    }

    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':')
            && k.trim().eq_ignore_ascii_case("host")
        {
            let host_port = v.trim();
            let host = host_port
                .split(':')
                .next()
                .unwrap_or(host_port)
                .trim()
                .to_ascii_lowercase();
            if !host.is_empty() {
                return Some(host);
            }
        }
    }
    None
}

/// QUIC Long Header Initial packet detector (RFC 9000 v1 `0x00000001` / RFC 9369 v2 `0x6b3343cf`).
pub fn sniff_quic_initial(payload: &[u8]) -> Option<QuicInitialProbe> {
    // Minimum Initial packet: 1 flags + 4 version + 1 dcid_len + 1 scid_len
    if payload.len() < 7 {
        return None;
    }
    let first = payload[0];
    // Long header bit (0x80) + Fixed bit (0x40)
    if (first & 0xC0) != 0xC0 {
        return None;
    }
    let version = u32::from_be_bytes([payload[1], payload[2], payload[3], payload[4]]);
    let long_type = (first & 0x30) >> 4;
    let is_initial = match version {
        0x0000_0001 => long_type == 0x00, // QUIC v1 Initial
        0x6b33_43cf => long_type == 0x01, // QUIC v2 Initial
        _ => return None,
    };
    if !is_initial {
        return None;
    }
    let dcid_len = payload[5];
    let scid_idx = 6 + dcid_len as usize;
    if scid_idx >= payload.len() {
        return None;
    }
    let scid_len = payload[scid_idx];
    if scid_idx + 1 + scid_len as usize > payload.len() {
        return None;
    }
    Some(QuicInitialProbe {
        version,
        dcid_len,
        scid_len,
    })
}
