use std::collections::BTreeMap;
use std::fmt;
use std::io::{Error, ErrorKind};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use flx_core::outbound::{BoxFuture, BoxedStream, TcpTransport};
use flx_core::{OutboundError, TargetAddr, Transport};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};

use crate::addr::fill_random;
use crate::transport::ws::validate_http_token;

/// Maximum payload per XHTTP split-stream frame (2 MiB) to prevent OOM.
pub const MAX_XHTTP_FRAME_PAYLOAD: usize = 2 * 1024 * 1024;
const XHTTP_HEADER_LEN: usize = 25;
const MAX_XHTTP_READ_RAW: usize = MAX_XHTTP_FRAME_PAYLOAD + XHTTP_HEADER_LEN;

/// XHTTP split-stream transport frame (`[session_id(16B) | seq(u32 be) | flags(u8) | len(u32 be) | payload]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XhttpFrame {
    pub session_id: [u8; 16],
    pub seq: u32,
    pub flags: u8,
    pub payload: Vec<u8>,
}

impl XhttpFrame {
    pub const FLAG_DATA: u8 = 0x00;
    pub const FLAG_FIN: u8 = 0x01;

    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(XHTTP_HEADER_LEN + self.payload.len());
        out.extend_from_slice(&self.session_id);
        out.extend_from_slice(&self.seq.to_be_bytes());
        out.push(self.flags);
        out.extend_from_slice(&(self.payload.len() as u32).to_be_bytes());
        out.extend_from_slice(&self.payload);
        out
    }

    pub fn decode(buf: &[u8]) -> Result<(Self, usize), Error> {
        if buf.len() < XHTTP_HEADER_LEN {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated XHTTP header",
            ));
        }
        let mut session_id = [0u8; 16];
        session_id.copy_from_slice(&buf[..16]);
        let seq = u32::from_be_bytes([buf[16], buf[17], buf[18], buf[19]]);
        let flags = buf[20];
        let len = u32::from_be_bytes([buf[21], buf[22], buf[23], buf[24]]) as usize;
        if len > MAX_XHTTP_FRAME_PAYLOAD {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "XHTTP frame payload > limit",
            ));
        }
        let total = XHTTP_HEADER_LEN
            .checked_add(len)
            .ok_or_else(|| Error::new(ErrorKind::InvalidData, "XHTTP frame length overflow"))?;
        if buf.len() < total {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated XHTTP payload",
            ));
        }
        Ok((
            Self {
                session_id,
                seq,
                flags,
                payload: buf[XHTTP_HEADER_LEN..total].to_vec(),
            },
            total,
        ))
    }
}

/// Bidirectional framed XHTTP (SplitHTTP) stream implementing `AsyncRead + AsyncWrite`.
pub struct XhttpStream<S> {
    inner: S,
    session_id: [u8; 16],
    tx_seq: u32,
    read_raw: Vec<u8>,
    plain_buf: Vec<u8>,
    plain_pos: usize,
    write_buf: Vec<u8>,
    write_pos: usize,
    eof_received: bool,
}

impl<S: fmt::Debug> fmt::Debug for XhttpStream<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("XhttpStream")
            .field("tx_seq", &self.tx_seq)
            .finish_non_exhaustive()
    }
}

impl<S> XhttpStream<S> {
    pub fn new(inner: S, session_id: [u8; 16]) -> Self {
        Self {
            inner,
            session_id,
            tx_seq: 0,
            read_raw: Vec::new(),
            plain_buf: Vec::new(),
            plain_pos: 0,
            write_buf: Vec::new(),
            write_pos: 0,
            eof_received: false,
        }
    }

    fn try_decode(&mut self) -> Result<Option<bool>, Error> {
        match XhttpFrame::decode(&self.read_raw) {
            Ok((frame, consumed)) => {
                self.read_raw.drain(..consumed);
                if !frame.payload.is_empty() {
                    self.plain_buf.extend_from_slice(&frame.payload);
                }
                Ok(Some((frame.flags & XhttpFrame::FLAG_FIN) != 0))
            }
            Err(e) if e.kind() == ErrorKind::UnexpectedEof => Ok(None),
            Err(e) => Err(e),
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for XhttpStream<S> {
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
            if this.eof_received {
                return Poll::Ready(Ok(()));
            }
            if let Some(is_fin) = this.try_decode()? {
                if is_fin {
                    this.eof_received = true;
                }
                if this.plain_pos < this.plain_buf.len() || is_fin {
                    continue;
                }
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
                    if this.read_raw.len().saturating_add(filled.len()) > MAX_XHTTP_READ_RAW {
                        return Poll::Ready(Err(Error::new(
                            ErrorKind::InvalidData,
                            "XHTTP read buffer exceeded limit",
                        )));
                    }
                    this.read_raw.extend_from_slice(filled);
                }
            }
        }
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for XhttpStream<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<Result<usize, Error>> {
        let this = &mut *self;
        if buf.is_empty() {
            return Poll::Ready(Ok(0));
        }
        if drain_xhttp_write(&mut this.inner, &this.write_buf, &mut this.write_pos, cx)?
            .is_pending()
        {
            return Poll::Pending;
        }
        let chunk = buf.len().min(16_384);
        let frame = XhttpFrame {
            session_id: this.session_id,
            seq: this.tx_seq,
            flags: XhttpFrame::FLAG_DATA,
            payload: buf[..chunk].to_vec(),
        };
        this.tx_seq = this.tx_seq.wrapping_add(1);
        this.write_buf = frame.encode();
        this.write_pos = 0;
        let _ = drain_xhttp_write(&mut this.inner, &this.write_buf, &mut this.write_pos, cx)?;
        Poll::Ready(Ok(chunk))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Error>> {
        let this = &mut *self;
        if drain_xhttp_write(&mut this.inner, &this.write_buf, &mut this.write_pos, cx)?
            .is_pending()
        {
            return Poll::Pending;
        }
        Pin::new(&mut this.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Error>> {
        if self.as_mut().poll_flush(cx)?.is_pending() {
            return Poll::Pending;
        }
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

fn drain_xhttp_write<S: AsyncWrite + Unpin>(
    inner: &mut S,
    buf: &[u8],
    pos: &mut usize,
    cx: &mut Context<'_>,
) -> Poll<Result<(), Error>> {
    while *pos < buf.len() {
        match Pin::new(&mut *inner).poll_write(cx, &buf[*pos..]) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
            Poll::Ready(Ok(0)) => {
                return Poll::Ready(Err(Error::new(ErrorKind::WriteZero, "xhttp write 0")));
            }
            Poll::Ready(Ok(n)) => *pos += n,
        }
    }
    Poll::Ready(Ok(()))
}

/// XHTTP (SplitHTTP) bidirectional framed stream transport over TCP, TLS, or REALITY.
#[derive(Debug, Clone)]
pub struct XhttpTransport {
    inner: Arc<dyn Transport>,
    host: String,
    path: String,
    mode: String,
    headers: Vec<(String, String)>,
}

impl XhttpTransport {
    pub fn over_tcp(
        host: impl Into<String>,
        path: impl Into<String>,
        mode: impl Into<String>,
    ) -> Self {
        Self::new(Arc::new(TcpTransport), host, path, mode)
    }

    pub fn new(
        inner: Arc<dyn Transport>,
        host: impl Into<String>,
        path: impl Into<String>,
        mode: impl Into<String>,
    ) -> Self {
        Self {
            inner,
            host: host.into(),
            path: path.into(),
            mode: mode.into(),
            headers: Vec::new(),
        }
    }

    pub fn with_headers(mut self, headers: Vec<(String, String)>) -> Self {
        self.headers.extend(headers);
        self
    }

    pub fn mode(&self) -> &str {
        &self.mode
    }
}

impl Transport for XhttpTransport {
    fn dial<'a>(
        &'a self,
        addr: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            validate_http_token("xhttp path", &self.path)?;
            validate_http_token("xhttp host", &self.host)?;
            validate_http_token("xhttp mode", &self.mode)?;
            let mut req = format!(
                "POST {} HTTP/1.1\r\nHost: {}\r\nX-Flx-Xhttp-Mode: {}\r\nContent-Type: application/octet-stream\r\n",
                self.path, self.host, self.mode
            );
            for (k, v) in &self.headers {
                validate_http_token("header name", k)?;
                validate_http_token("header value", v)?;
                req.push_str(k);
                req.push_str(": ");
                req.push_str(v);
                req.push_str("\r\n");
            }
            req.push_str("\r\n");

            let mut stream = self.inner.dial(addr).await?;
            stream.write_all(req.as_bytes()).await?;
            stream.flush().await?;

            let head = read_http_head(&mut stream).await?;
            let text = String::from_utf8_lossy(&head);
            let status = text.lines().next().unwrap_or("");
            if !status.contains(" 200") {
                return Err(OutboundError::HandshakeFailed(format!(
                    "XHTTP stream rejected: {status}"
                )));
            }
            let mut sid = [0u8; 16];
            fill_random(&mut sid)?;
            Ok(Box::new(XhttpStream::new(stream, sid)) as BoxedStream)
        })
    }
}

/// Server-side XHTTP acceptor returning `(XhttpStream<S>, path, mode, headers)`.
pub async fn accept_xhttp_server<S>(
    mut stream: S,
) -> Result<(XhttpStream<S>, String, String, BTreeMap<String, String>), Error>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let head = read_http_head(&mut stream).await?;
    let text = String::from_utf8_lossy(&head);
    let mut lines = text.lines();
    let path = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .unwrap_or("/")
        .to_string();
    let mut headers = BTreeMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let mode = headers
        .get("x-flx-xhttp-mode")
        .cloned()
        .unwrap_or_else(|| "stream-one".to_string());
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nX-Flx-Xhttp-Mode: {mode}\r\n\r\n"
    );
    stream.write_all(resp.as_bytes()).await?;
    stream.flush().await?;
    let mut sid = [0u8; 16];
    fill_random(&mut sid)?;
    Ok((XhttpStream::new(stream, sid), path, mode, headers))
}

async fn read_http_head<S: AsyncRead + Unpin>(stream: &mut S) -> Result<Vec<u8>, Error> {
    let mut buf = Vec::with_capacity(256);
    let mut b = [0u8; 1];
    while buf.len() < 4096 {
        stream.read_exact(&mut b).await?;
        buf.push(b[0]);
        if buf.ends_with(b"\r\n\r\n") {
            return Ok(buf);
        }
    }
    Err(Error::new(ErrorKind::InvalidData, "XHTTP header > 4096B"))
}
