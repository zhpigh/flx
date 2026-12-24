//! Compact HTTP/1.1 wire parsing and serialization helpers for `capture_proxy` and `capture_replay`.

use std::time::{Duration, Instant};

use flx_core::{
    HeaderPair, MAX_MOCK_BODY_BYTES, MockResponseSpec, extract_canonical_host, measured_stage_ms,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

pub(crate) const MAX_HTTP_HEADER_BYTES: usize = 64 * 1024;
pub(crate) const MAX_RESPONSE_BODY_BYTES: usize = 1024 * 1024;
pub(crate) const PROXY_IO_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) async fn read_http_head(
    stream: &mut TcpStream,
) -> std::io::Result<Option<(Vec<u8>, Vec<u8>)>> {
    let mut buf = Vec::with_capacity(1024);
    let mut tmp = [0u8; 2048];
    loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let leftover = buf.split_off(pos + 4);
            buf.truncate(pos);
            return Ok(Some((buf, leftover)));
        }
        if buf.len() >= MAX_HTTP_HEADER_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "HTTP headers exceed cap",
            ));
        }
        let n = tokio::time::timeout(PROXY_IO_TIMEOUT, stream.read(&mut tmp))
            .await
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "header timeout"))??;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&tmp[..n]);
    }
}

pub(crate) async fn read_upstream_http_response(
    upstream: &mut TcpStream,
    ttfb_start: Instant,
) -> std::io::Result<(u16, Vec<HeaderPair>, Vec<u8>, u64)> {
    let mut buf = Vec::with_capacity(2048);
    let mut tmp = [0u8; 4096];
    let mut ttfb_ms: Option<u64> = None;
    loop {
        let n = tokio::time::timeout(PROXY_IO_TIMEOUT, upstream.read(&mut tmp))
            .await
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "upstream read"))??;
        if n == 0 {
            break;
        }
        if ttfb_ms.is_none() {
            ttfb_ms = Some(measured_stage_ms(ttfb_start.elapsed()));
        }
        if buf.len().saturating_add(n) > MAX_RESPONSE_BODY_BYTES + MAX_HTTP_HEADER_BYTES {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    let pos = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "bad HTTP response"))?;
    let head = std::str::from_utf8(&buf[..pos])
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "non-UTF8 response"))?;
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .unwrap_or("")
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(502);
    let mut headers = Vec::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.push(HeaderPair::new(k.trim(), v.trim()));
        }
    }
    let body = buf[pos + 4..].to_vec();
    let final_ttfb = ttfb_ms.unwrap_or_else(|| measured_stage_ms(ttfb_start.elapsed()));
    Ok((status, headers, body, final_ttfb))
}

pub(crate) async fn write_mock_response(
    client: &mut TcpStream,
    mock: &MockResponseSpec,
) -> std::io::Result<u64> {
    let body_bytes = &mock.body.as_bytes()[..mock.body.len().min(MAX_MOCK_BODY_BYTES)];
    let wire = build_http_response_bytes(mock.status, &mock.headers, body_bytes);
    client.write_all(&wire).await?;
    client.flush().await?;
    Ok(wire.len() as u64)
}

pub(crate) fn build_origin_http_request(
    method: &str,
    url: &str,
    host: &str,
    port: u16,
    headers: &[HeaderPair],
    body: &[u8],
) -> Vec<u8> {
    let path_and_query = url
        .split_once("://")
        .map(|(_, rest)| rest.find('/').map(|i| &rest[i..]).unwrap_or("/"))
        .unwrap_or(url);
    let mut out = format!("{method} {path_and_query} HTTP/1.1\r\n");
    if !headers.iter().any(|h| h.name.eq_ignore_ascii_case("host")) {
        if port == 80 {
            out.push_str(&format!("Host: {host}\r\n"));
        } else {
            out.push_str(&format!("Host: {host}:{port}\r\n"));
        }
    }
    for h in headers {
        if h.name.eq_ignore_ascii_case("connection")
            || h.name.eq_ignore_ascii_case("proxy-connection")
            || h.name.eq_ignore_ascii_case("content-length")
        {
            continue;
        }
        out.push_str(&format!("{}: {}\r\n", h.name, h.value));
    }
    out.push_str("Connection: close\r\n");
    if !body.is_empty() {
        out.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    out.push_str("\r\n");
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

pub(crate) fn build_http_response_bytes(
    status: u16,
    headers: &[HeaderPair],
    body: &[u8],
) -> Vec<u8> {
    let mut out = format!("HTTP/1.1 {status} OK\r\n");
    for h in headers {
        if h.name.eq_ignore_ascii_case("content-length")
            || h.name.eq_ignore_ascii_case("transfer-encoding")
            || h.name.eq_ignore_ascii_case("connection")
        {
            continue;
        }
        out.push_str(&format!("{}: {}\r\n", h.name, h.value));
    }
    out.push_str(&format!(
        "Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    ));
    let mut bytes = out.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

pub(crate) fn parse_proxy_http_target(
    target: &str,
    headers: &[HeaderPair],
) -> std::io::Result<(String, String, u16)> {
    let full_url = if target.starts_with("http://") || target.starts_with("https://") {
        target.to_string()
    } else {
        let host_hdr = headers
            .iter()
            .find(|h| h.name.eq_ignore_ascii_case("host"))
            .map(|h| h.value.as_str())
            .unwrap_or("");
        format!("http://{host_hdr}{target}")
    };
    let host = extract_canonical_host(&full_url)
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid host"))?;
    let port = extract_http_port(&full_url, 80);
    Ok((full_url, host, port))
}

pub(crate) fn split_connect_authority(target: &str) -> std::io::Result<(String, u16)> {
    let host = extract_canonical_host(target)
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid CONNECT"))?;
    Ok((host, extract_http_port(target, 443)))
}

fn extract_http_port(raw: &str, default_port: u16) -> u16 {
    let after = raw.split_once("://").map(|(_, r)| r).unwrap_or(raw);
    let auth = after.split(['/', '?', '#']).next().unwrap_or("");
    let hp = auth.rsplit_once('@').map(|(_, h)| h).unwrap_or(auth);
    if let Some(rest) = hp.strip_prefix('[') {
        rest.split_once(']')
            .and_then(|(_, after_b)| after_b.strip_prefix(':'))
            .and_then(|p| p.parse::<u16>().ok())
            .filter(|&p| p > 0)
            .unwrap_or(default_port)
    } else if hp.parse::<std::net::IpAddr>().is_ok() {
        default_port
    } else {
        hp.rsplit_once(':')
            .and_then(|(_, p)| p.parse::<u16>().ok())
            .filter(|&p| p > 0)
            .unwrap_or(default_port)
    }
}
