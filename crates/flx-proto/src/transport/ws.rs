use std::fmt;
use std::io::{Error, ErrorKind};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_core::outbound::{BoxFuture, BoxedStream, TcpTransport};
use flx_core::{OutboundError, TargetAddr, Transport};
use ring::digest::{SHA1_FOR_LEGACY_USE_ONLY, digest};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};

use crate::addr::fill_random;

const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
/// Hard cap on a single RFC 6455 WebSocket frame payload (4 MiB) to prevent OOM / overflow.
pub const MAX_WS_FRAME_PAYLOAD: usize = 4 * 1024 * 1024;
const MAX_WS_READ_RAW: usize = MAX_WS_FRAME_PAYLOAD + 16;

fn compute_ws_accept(key: &str) -> String {
    let mut input = String::with_capacity(key.len() + WS_GUID.len());
    input.push_str(key.trim());
    input.push_str(WS_GUID);
    let hash = digest(&SHA1_FOR_LEGACY_USE_ONLY, input.as_bytes());
    STANDARD.encode(hash.as_ref())
}

/// Real RFC 6455 WebSocket binary stream adapter implementing `AsyncRead` + `AsyncWrite`.
pub struct WsStream<S> {
    inner: S,
    is_client: bool,
    read_raw: Vec<u8>,
    plain_buf: Vec<u8>,
    plain_pos: usize,
    write_buf: Vec<u8>,
    write_pos: usize,
}

impl<S: fmt::Debug> fmt::Debug for WsStream<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WsStream")
            .field("is_client", &self.is_client)
            .finish_non_exhaustive()
    }
}

impl<S> WsStream<S> {
    pub fn new(inner: S, is_client: bool) -> Self {
        Self {
            inner,
            is_client,
            read_raw: Vec::new(),
            plain_buf: Vec::new(),
            plain_pos: 0,
            write_buf: Vec::new(),
            write_pos: 0,
        }
    }

    fn encode_binary_frame(&self, payload: &[u8], out: &mut Vec<u8>) -> Result<(), Error> {
        out.clear();
        out.push(0x82); // FIN=1, opcode=Binary(0x2)
        let mask_bit = if self.is_client { 0x80u8 } else { 0x00u8 };
        if payload.len() < 126 {
            out.push(mask_bit | (payload.len() as u8));
        } else if payload.len() <= u16::MAX as usize {
            out.push(mask_bit | 126);
            out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        } else {
            out.push(mask_bit | 127);
            out.extend_from_slice(&(payload.len() as u64).to_be_bytes());
        }
        if self.is_client {
            let mut mask = [0u8; 4];
            fill_random(&mut mask)?;
            out.extend_from_slice(&mask);
            for (i, &b) in payload.iter().enumerate() {
                out.push(b ^ mask[i & 3]);
            }
        } else {
            out.extend_from_slice(payload);
        }
        Ok(())
    }

    /// Try to decode one complete WebSocket frame from `self.read_raw`.
    /// Returns `Ok(Some(eof))` if a frame was consumed (where `eof == true` means Close frame).
    fn try_decode_frame(&mut self) -> Result<Option<bool>, Error> {
        let buf = &self.read_raw;
        if buf.len() < 2 {
            return Ok(None);
        }
        let opcode = buf[0] & 0x0f;
        let masked = (buf[1] & 0x80) != 0;
        let mut pos = 2usize;
        let payload_len = match buf[1] & 0x7f {
            126 => {
                if buf.len() < 4 {
                    return Ok(None);
                }
                pos = 4;
                u16::from_be_bytes([buf[2], buf[3]]) as usize
            }
            127 => {
                if buf.len() < 10 {
                    return Ok(None);
                }
                pos = 10;
                let raw_len = u64::from_be_bytes([
                    buf[2], buf[3], buf[4], buf[5], buf[6], buf[7], buf[8], buf[9],
                ]);
                if (raw_len & (1u64 << 63)) != 0 {
                    return Err(Error::new(
                        ErrorKind::InvalidData,
                        "RFC 6455 64-bit payload length MSB must be 0",
                    ));
                }
                usize::try_from(raw_len).map_err(|_| {
                    Error::new(ErrorKind::InvalidData, "WebSocket payload length overflow")
                })?
            }
            n => n as usize,
        };
        if payload_len > MAX_WS_FRAME_PAYLOAD {
            return Err(Error::new(
                ErrorKind::InvalidData,
                format!(
                    "WebSocket frame payload {payload_len} exceeds limit {MAX_WS_FRAME_PAYLOAD}"
                ),
            ));
        }
        let mask_len = if masked { 4 } else { 0 };
        let payload_start = pos.checked_add(mask_len).ok_or_else(|| {
            Error::new(ErrorKind::InvalidData, "WebSocket header offset overflow")
        })?;
        let total = payload_start
            .checked_add(payload_len)
            .ok_or_else(|| Error::new(ErrorKind::InvalidData, "WebSocket frame size overflow"))?;
        if buf.len() < total {
            return Ok(None);
        }

        let mask = if masked {
            [buf[pos], buf[pos + 1], buf[pos + 2], buf[pos + 3]]
        } else {
            [0u8; 4]
        };
        if opcode == 0x8 {
            self.read_raw.drain(..total);
            return Ok(Some(true));
        }
        if matches!(opcode, 0x0..=0x2) {
            for (i, &b) in buf[payload_start..total].iter().enumerate() {
                self.plain_buf
                    .push(if masked { b ^ mask[i & 3] } else { b });
            }
        }
        self.read_raw.drain(..total);
        Ok(Some(false))
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for WsStream<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        dst: &mut ReadBuf<'_>,
    ) -> Poll<Result<(), Error>> {
        let this = &mut *self;
        loop {
            if this.plain_pos < this.plain_buf.len() {
                let avail = &this.plain_buf[this.plain_pos..];
                let n = avail.len().min(dst.remaining());
                dst.put_slice(&avail[..n]);
                this.plain_pos += n;
                if this.plain_pos == this.plain_buf.len() {
                    this.plain_buf.clear();
                    this.plain_pos = 0;
                }
                return Poll::Ready(Ok(()));
            }
            if let Some(is_close) = this.try_decode_frame()? {
                if is_close {
                    return Poll::Ready(Ok(()));
                }
                continue;
            }
            let mut tmp = [0u8; 4096];
            let mut rb = ReadBuf::new(&mut tmp);
            match Pin::new(&mut this.inner).poll_read(cx, &mut rb) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Ready(Ok(())) => {
                    let filled = rb.filled();
                    if filled.is_empty() {
                        return Poll::Ready(Ok(()));
                    }
                    if this.read_raw.len().saturating_add(filled.len()) > MAX_WS_READ_RAW {
                        return Poll::Ready(Err(Error::new(
                            ErrorKind::InvalidData,
                            "WebSocket frame buffer exceeded limit",
                        )));
                    }
                    this.read_raw.extend_from_slice(filled);
                }
            }
        }
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for WsStream<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<Result<usize, Error>> {
        let this = &mut *self;
        if buf.is_empty() {
            return Poll::Ready(Ok(0));
        }
        while this.write_pos < this.write_buf.len() {
            match Pin::new(&mut this.inner).poll_write(cx, &this.write_buf[this.write_pos..]) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Ready(Ok(0)) => {
                    return Poll::Ready(Err(Error::new(ErrorKind::WriteZero, "ws write zero")));
                }
                Poll::Ready(Ok(n)) => this.write_pos += n,
            }
        }
        let chunk = buf.len().min(16_384);
        let mut frame = Vec::with_capacity(chunk + 14);
        this.encode_binary_frame(&buf[..chunk], &mut frame)?;
        this.write_buf = frame;
        this.write_pos = 0;

        while this.write_pos < this.write_buf.len() {
            match Pin::new(&mut this.inner).poll_write(cx, &this.write_buf[this.write_pos..]) {
                Poll::Pending => return Poll::Ready(Ok(chunk)),
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Ready(Ok(0)) => {
                    return Poll::Ready(Err(Error::new(ErrorKind::WriteZero, "ws write zero")));
                }
                Poll::Ready(Ok(n)) => this.write_pos += n,
            }
        }
        Poll::Ready(Ok(chunk))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Error>> {
        let this = &mut *self;
        while this.write_pos < this.write_buf.len() {
            match Pin::new(&mut this.inner).poll_write(cx, &this.write_buf[this.write_pos..]) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Ready(Ok(0)) => {
                    return Poll::Ready(Err(Error::new(ErrorKind::WriteZero, "ws flush zero")));
                }
                Poll::Ready(Ok(n)) => this.write_pos += n,
            }
        }
        Pin::new(&mut this.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Error>> {
        match self.as_mut().poll_flush(cx) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
            Poll::Ready(Ok(())) => {}
        }
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

/// Orthogonal WebSocket transport layer composable over TCP, TLS, or another `Outbound`.
#[derive(Debug)]
pub struct WebSocketTransport {
    inner: Arc<dyn Transport>,
    host: String,
    path: String,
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
        Self {
            inner,
            host: host.into(),
            path: path.into(),
        }
    }
}

impl Transport for WebSocketTransport {
    fn dial<'a>(
        &'a self,
        addr: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            let mut stream = self.inner.dial(addr).await?;
            let mut key_raw = [0u8; 16];
            fill_random(&mut key_raw)?;
            let key = STANDARD.encode(key_raw);
            let expected_accept = compute_ws_accept(&key);
            let req = format!(
                "GET {} HTTP/1.1\r\nHost: {}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {}\r\nSec-WebSocket-Version: 13\r\n\r\n",
                self.path, self.host, key
            );
            stream.write_all(req.as_bytes()).await?;
            stream.flush().await?;

            let head = read_http_header(&mut stream).await?;
            let text = String::from_utf8_lossy(&head);
            let status = text.lines().next().unwrap_or("");
            if !status.contains(" 101") {
                return Err(OutboundError::HandshakeFailed(format!(
                    "WebSocket upgrade rejected: {status}"
                )));
            }
            let accept_ok = text.lines().any(|l| {
                l.split_once(':').is_some_and(|(k, v)| {
                    k.trim().eq_ignore_ascii_case("sec-websocket-accept")
                        && v.trim() == expected_accept
                })
            });
            if !accept_ok {
                return Err(OutboundError::HandshakeFailed(
                    "invalid Sec-WebSocket-Accept header".to_string(),
                ));
            }
            Ok(Box::new(WsStream::new(stream, true)) as BoxedStream)
        })
    }
}

/// Server-side RFC 6455 WebSocket upgrade acceptor returning `(WsStream<S>, request_path)`.
pub async fn accept_ws_server<S>(mut stream: S) -> Result<(WsStream<S>, String), Error>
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
    let mut key = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':')
            && k.trim().eq_ignore_ascii_case("sec-websocket-key")
        {
            key = Some(v.trim().to_string());
        }
    }
    let key = key.ok_or_else(|| Error::new(ErrorKind::InvalidData, "missing Sec-WebSocket-Key"))?;
    let accept = compute_ws_accept(&key);
    let resp = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    stream.write_all(resp.as_bytes()).await?;
    stream.flush().await?;
    Ok((WsStream::new(stream, false), path))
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
