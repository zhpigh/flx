use std::collections::BTreeMap;
use std::io::{Error, ErrorKind};
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE, URL_SAFE_NO_PAD};
use flx_core::outbound::{BoxFuture, BoxedStream, TcpTransport};
use flx_core::{OutboundError, TargetAddr, Transport};
use ring::digest::{SHA1_FOR_LEGACY_USE_ONLY, digest};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::addr::fill_random;
use crate::transport::ws_early::WsEarlyDataStream;
pub use crate::transport::ws_stream::{MAX_WS_FRAME_PAYLOAD, WsStream};

const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
/// Maximum Early Data payload carried inside a WebSocket Upgrade header (4 KiB).
pub const MAX_WS_EARLY_DATA_BYTES: usize = 4096;
/// Default header used to carry base64url Early Data (V2Ray / Xray / Clash compatible).
pub const DEFAULT_WS_EARLY_DATA_HEADER: &str = "Sec-WebSocket-Protocol";

fn compute_ws_accept(key: &str) -> String {
    let mut input = String::with_capacity(key.len() + WS_GUID.len());
    input.push_str(key.trim());
    input.push_str(WS_GUID);
    let hash = digest(&SHA1_FOR_LEGACY_USE_ONLY, input.as_bytes());
    STANDARD.encode(hash.as_ref())
}

pub(crate) fn validate_http_token(label: &str, value: &str) -> Result<(), OutboundError> {
    if value.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0) {
        return Err(OutboundError::HandshakeFailed(format!(
            "forbidden CR/LF/NUL character in HTTP {label}"
        )));
    }
    Ok(())
}

/// Extract optional `?ed=<bytes>` Early Data query suffix from a WebSocket path.
pub fn parse_ws_path_and_ed(raw_path: &str) -> (String, usize) {
    let Some((base, query)) = raw_path.split_once('?') else {
        return (raw_path.to_string(), 0);
    };
    let mut ed = 0usize;
    let mut kept = Vec::new();
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k.eq_ignore_ascii_case("ed")
            && let Ok(n) = v.trim().parse::<usize>()
        {
            ed = n.min(MAX_WS_EARLY_DATA_BYTES);
            continue;
        }
        if !pair.is_empty() {
            kept.push(pair);
        }
    }
    let clean_base = if base.is_empty() { "/" } else { base };
    let clean_path = if kept.is_empty() {
        clean_base.to_string()
    } else {
        format!("{clean_base}?{}", kept.join("&"))
    };
    (clean_path, ed)
}

/// Orthogonal WebSocket transport layer composable over TCP, TLS, REALITY, or another `Outbound`.
#[derive(Debug, Clone)]
pub struct WebSocketTransport {
    inner: Arc<dyn Transport>,
    host: String,
    path: String,
    headers: Vec<(String, String)>,
    max_early_data: usize,
    early_data_header: String,
}

impl WebSocketTransport {
    pub fn over_tcp(host: impl Into<String>, path: impl Into<String>) -> Self {
        Self::new(Arc::new(TcpTransport), host, path)
    }

    pub fn new(
        inner: Arc<dyn Transport>,
        host: impl Into<String>,
        path: impl Into<String>,
    ) -> Self {
        let (clean_path, ed) = parse_ws_path_and_ed(&path.into());
        Self {
            inner,
            host: host.into(),
            path: clean_path,
            headers: Vec::new(),
            max_early_data: ed,
            early_data_header: DEFAULT_WS_EARLY_DATA_HEADER.to_string(),
        }
    }

    pub fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn with_headers(mut self, headers: Vec<(String, String)>) -> Self {
        self.headers.extend(headers);
        self
    }

    pub fn with_early_data(mut self, max_early_data: usize, header_name: Option<String>) -> Self {
        self.max_early_data = max_early_data.min(MAX_WS_EARLY_DATA_BYTES);
        if let Some(h) = header_name.filter(|s| !s.trim().is_empty()) {
            self.early_data_header = h;
        }
        self
    }

    fn build_upgrade_prefix(&self, key: &str) -> Result<String, OutboundError> {
        validate_http_token("path", &self.path)?;
        validate_http_token("host", &self.host)?;
        validate_http_token("early_data_header", &self.early_data_header)?;
        let mut req = format!(
            "GET {} HTTP/1.1\r\nHost: {}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {}\r\nSec-WebSocket-Version: 13\r\n",
            self.path, self.host, key
        );
        for (k, v) in &self.headers {
            validate_http_token("header name", k)?;
            validate_http_token("header value", v)?;
            if !k.eq_ignore_ascii_case("host")
                && !k.eq_ignore_ascii_case("upgrade")
                && !k.eq_ignore_ascii_case("connection")
                && !k.eq_ignore_ascii_case("sec-websocket-key")
                && !k.eq_ignore_ascii_case("sec-websocket-version")
            {
                req.push_str(k);
                req.push_str(": ");
                req.push_str(v);
                req.push_str("\r\n");
            }
        }
        Ok(req)
    }
}

pub(crate) fn verify_ws_101_response(head: &[u8], expected_accept: &str) -> Result<(), Error> {
    let text = String::from_utf8_lossy(head);
    let status = text.lines().next().unwrap_or("");
    if !status.contains(" 101") {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            format!("WebSocket upgrade rejected: {status}"),
        ));
    }
    let accept_ok = text.lines().any(|l| {
        l.split_once(':').is_some_and(|(k, v)| {
            k.trim().eq_ignore_ascii_case("sec-websocket-accept") && v.trim() == expected_accept
        })
    });
    if !accept_ok {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "invalid Sec-WebSocket-Accept header",
        ));
    }
    Ok(())
}

impl Transport for WebSocketTransport {
    fn dial<'a>(
        &'a self,
        addr: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            let mut key_raw = [0u8; 16];
            fill_random(&mut key_raw)?;
            let key = STANDARD.encode(key_raw);
            let expected_accept = compute_ws_accept(&key);
            let req_prefix = self.build_upgrade_prefix(&key)?;
            let mut stream = self.inner.dial(addr).await?;

            if self.max_early_data > 0 {
                return Ok(Box::new(WsEarlyDataStream::new(
                    stream,
                    req_prefix,
                    self.early_data_header.clone(),
                    expected_accept,
                    self.max_early_data,
                )) as BoxedStream);
            }

            let req = format!("{req_prefix}\r\n");
            stream.write_all(req.as_bytes()).await?;
            stream.flush().await?;
            let head = read_http_header(&mut stream).await?;
            verify_ws_101_response(&head, &expected_accept)
                .map_err(|e| OutboundError::HandshakeFailed(e.to_string()))?;
            Ok(Box::new(WsStream::new(stream, true)) as BoxedStream)
        })
    }
}

/// Server-side RFC 6455 WebSocket upgrade acceptor returning `(WsStream<S>, request_path)`.
pub async fn accept_ws_server<S>(stream: S) -> Result<(WsStream<S>, String), Error>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (ws, path, _headers) =
        accept_ws_server_with_headers(stream, Some(DEFAULT_WS_EARLY_DATA_HEADER)).await?;
    Ok((ws, path))
}

/// Server-side RFC 6455 WebSocket upgrade acceptor returning `(WsStream<S>, path, headers)`.
pub async fn accept_ws_server_with_headers<S>(
    mut stream: S,
    early_data_header: Option<&str>,
) -> Result<(WsStream<S>, String, BTreeMap<String, String>), Error>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let head = read_http_header(&mut stream).await?;
    let text = String::from_utf8_lossy(&head);
    let mut lines = text.lines();
    let req_line = lines
        .next()
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, "missing WS request line"))?;
    let path = req_line
        .split_whitespace()
        .nth(1)
        .unwrap_or("/")
        .to_string();
    let mut headers = BTreeMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let key = headers
        .get("sec-websocket-key")
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, "missing Sec-WebSocket-Key"))?;
    let early_data = early_data_header
        .and_then(|h| headers.get(&h.to_ascii_lowercase()))
        .and_then(|v| decode_early_data(v))
        .unwrap_or_default();

    let accept = compute_ws_accept(key);
    let resp = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    stream.write_all(resp.as_bytes()).await?;
    stream.flush().await?;
    Ok((
        WsStream::with_initial_data(stream, false, early_data),
        path,
        headers,
    ))
}

fn decode_early_data(raw: &str) -> Option<Vec<u8>> {
    let cleaned = raw.trim();
    if cleaned.is_empty() {
        return None;
    }
    for engine in [&URL_SAFE_NO_PAD, &URL_SAFE, &STANDARD] {
        if let Ok(bytes) = engine.decode(cleaned)
            && bytes.len() <= MAX_WS_EARLY_DATA_BYTES
        {
            return Some(bytes);
        }
    }
    None
}

async fn read_http_header<S: AsyncRead + Unpin>(stream: &mut S) -> Result<Vec<u8>, Error> {
    let mut buf = Vec::with_capacity(512);
    let mut byte = [0u8; 1];
    while buf.len() < 8192 {
        stream.read_exact(&mut byte).await?;
        buf.push(byte[0]);
        if buf.ends_with(b"\r\n\r\n") {
            return Ok(buf);
        }
    }
    Err(Error::new(
        ErrorKind::InvalidData,
        "HTTP upgrade header exceeded 8 KiB",
    ))
}
