//! Minimal pure-safe RFC 6455 WebSocket client framing (for `wss://.../mqtt` & `ntfy.sh` port-443
//! firewall fallback, 0 `unsafe`, zero new external crates).

use std::io::{Error, ErrorKind};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ring::digest::{SHA1_FOR_LEGACY_USE_ONLY, digest};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const WS_OP_TEXT: u8 = 0x1;
pub const WS_OP_BINARY: u8 = 0x2;
pub const WS_OP_CLOSE: u8 = 0x8;
pub const WS_OP_PING: u8 = 0x9;
pub const WS_OP_PONG: u8 = 0xA;

const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/// Compute the RFC 6455 `Sec-WebSocket-Accept` value for a client `Sec-WebSocket-Key`.
pub fn compute_ws_accept(key: &str) -> String {
    let combined = format!("{key}{WS_GUID}");
    let hash = digest(&SHA1_FOR_LEGACY_USE_ONLY, combined.as_bytes());
    STANDARD.encode(hash.as_ref())
}

/// Perform an RFC 6455 HTTP/1.1 WebSocket client upgrade handshake over an established stream.
pub async fn ws_client_handshake(
    stream: &mut flx_core::outbound::BoxedStream,
    host_header: &str,
    path: &str,
    subprotocol: Option<&str>,
) -> Result<(), Error> {
    let mut nonce = [0u8; 16];
    getrandom::fill(&mut nonce).map_err(|_| Error::other("csprng failure"))?;
    let ws_key = STANDARD.encode(nonce);
    let expected_accept = compute_ws_accept(&ws_key);

    let mut req = format!(
        "GET {path} HTTP/1.1\r\n\
         Host: {host_header}\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: {ws_key}\r\n\
         Sec-WebSocket-Version: 13\r\n"
    );
    if let Some(proto) = subprotocol {
        req.push_str(&format!("Sec-WebSocket-Protocol: {proto}\r\n"));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).await?;
    stream.flush().await?;

    let mut header_buf = Vec::with_capacity(512);
    let mut byte = [0u8; 1];
    while !header_buf.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).await?;
        header_buf.push(byte[0]);
        if header_buf.len() > 8192 {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "WebSocket handshake header too large",
            ));
        }
    }
    let header_str = std::str::from_utf8(&header_buf)
        .map_err(|_| Error::new(ErrorKind::InvalidData, "non-UTF8 WebSocket response"))?;
    let first_line = header_str.lines().next().unwrap_or("");
    if !first_line.contains(" 101 ") {
        return Err(Error::new(
            ErrorKind::ConnectionRefused,
            format!("WebSocket upgrade rejected: {first_line}"),
        ));
    }
    let accept_ok = header_str.lines().any(|line| {
        line.split_once(':').is_some_and(|(k, v)| {
            k.eq_ignore_ascii_case("sec-websocket-accept") && v.trim() == expected_accept
        })
    });
    if !accept_ok {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "WebSocket Sec-WebSocket-Accept mismatch",
        ));
    }
    Ok(())
}

/// Write a single masked RFC 6455 client frame (`FIN=1`, client-to-server masking).
#[inline(never)]
pub async fn ws_write_frame(
    wr: &mut (dyn AsyncWrite + Unpin + Send),
    opcode: u8,
    payload: &[u8],
) -> Result<(), Error> {
    let mut mask = [0u8; 4];
    getrandom::fill(&mut mask).map_err(|_| Error::other("csprng failure"))?;

    let mut frame = Vec::with_capacity(14 + payload.len());
    frame.push(0x80 | (opcode & 0x0f));
    let len = payload.len();
    if len <= 125 {
        frame.push(0x80 | (len as u8));
    } else if len <= u16::MAX as usize {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        frame.push(0x80 | 127);
        frame.extend_from_slice(&(len as u64).to_be_bytes());
    }
    frame.extend_from_slice(&mask);
    for (idx, &b) in payload.iter().enumerate() {
        frame.push(b ^ mask[idx & 3]);
    }
    wr.write_all(&frame).await?;
    wr.flush().await
}

/// Read one RFC 6455 frame from `rd`, unmasking if needed, returning `(opcode, payload)`.
#[inline(never)]
pub async fn ws_read_frame(
    rd: &mut (dyn AsyncRead + Unpin + Send),
    max_len: usize,
) -> Result<(u8, Vec<u8>), Error> {
    let mut hdr = [0u8; 2];
    rd.read_exact(&mut hdr).await?;
    let opcode = hdr[0] & 0x0f;
    let masked = (hdr[1] & 0x80) != 0;
    let len_code = hdr[1] & 0x7f;
    let payload_len: usize = match len_code {
        0..=125 => usize::from(len_code),
        126 => {
            let mut ext = [0u8; 2];
            rd.read_exact(&mut ext).await?;
            usize::from(u16::from_be_bytes(ext))
        }
        _ => {
            let mut ext = [0u8; 8];
            rd.read_exact(&mut ext).await?;
            usize::try_from(u64::from_be_bytes(ext))
                .map_err(|_| Error::new(ErrorKind::InvalidData, "WebSocket frame overflow"))?
        }
    };
    if payload_len > max_len {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!("WebSocket frame {payload_len} exceeds limit {max_len}"),
        ));
    }
    let mask = if masked {
        let mut m = [0u8; 4];
        rd.read_exact(&mut m).await?;
        Some(m)
    } else {
        None
    };
    let mut payload = vec![0u8; payload_len];
    if payload_len > 0 {
        rd.read_exact(&mut payload).await?;
    }
    if let Some(m) = mask {
        for (idx, b) in payload.iter_mut().enumerate() {
            *b ^= m[idx & 3];
        }
    }
    Ok((opcode, payload))
}

/// Decode a single `ntfy.sh` JSON message line (`{"event":"message","message":"<b64>"}`).
pub fn decode_ntfy_ws_message(text: &str) -> Option<Vec<u8>> {
    if !text.contains("\"event\":\"message\"") {
        return None;
    }
    let needle = "\"message\":\"";
    let start = text.find(needle)? + needle.len();
    let end = text[start..].find('"')?;
    STANDARD.decode(text[start..start + end].trim()).ok()
}

/// Format an HTTP/1.1 `POST /<slug>` request body with base64-encoded AEAD ciphertext for `ntfy.sh`.
pub fn encode_ntfy_http_post(host: &str, slug: &str, ciphertext: &[u8]) -> Vec<u8> {
    let body = STANDARD.encode(ciphertext);
    format!(
        "POST /{slug} HTTP/1.1\r\n\
         Host: {host}\r\n\
         Content-Type: text/plain\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n\
         {body}",
        body.len()
    )
    .into_bytes()
}
