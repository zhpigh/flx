//! Pure-Rust zero-dep gRPC gun bidirectional stream transport (`POST /{serviceName}/Tun`).
//!
//! Wire framing matches standard V2Ray/Xray/Clash gRPC `Hunk { bytes data = 1; }` inside
//! standard 5-byte gRPC Length-Prefixed-Message headers (`[compressed=0][len: u32 BE][0x0a][varint][data]`).

use std::collections::BTreeMap;
use std::fmt;
use std::io::{Error, ErrorKind};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use flx_core::outbound::{BoxFuture, BoxedStream, TcpTransport};
use flx_core::{OutboundError, TargetAddr, Transport};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};

use crate::transport::ws::validate_http_token;

/// Maximum gRPC Length-Prefixed-Message size (2 MiB) to prevent OOM.
pub const MAX_GRPC_MESSAGE_BYTES: usize = 2 * 1024 * 1024;
const GRPC_LPM_HEADER_LEN: usize = 5;
const MAX_GRPC_READ_RAW: usize = MAX_GRPC_MESSAGE_BYTES + GRPC_LPM_HEADER_LEN;

/// Encode a payload as a gRPC Length-Prefixed-Message wrapping protobuf `Hunk { bytes data = 1; }`.
pub fn encode_grpc_hunk(payload: &[u8]) -> Vec<u8> {
    let mut varint = Vec::with_capacity(10);
    encode_protobuf_varint(payload.len() as u64, &mut varint);
    let msg_len = 1 + varint.len() + payload.len();
    let mut out = Vec::with_capacity(GRPC_LPM_HEADER_LEN + msg_len);
    out.push(0x00); // compressed = false
    out.extend_from_slice(&(msg_len as u32).to_be_bytes());
    out.push(0x0a); // field 1, wire type 2 (length-delimited)
    out.extend_from_slice(&varint);
    out.extend_from_slice(payload);
    out
}

/// Decode one gRPC `Hunk` LPM message from `buf`, returning `Ok(Some((payload, consumed)))`
/// or `Ok(None)` if more bytes are needed.
pub fn decode_grpc_hunk(buf: &[u8]) -> Result<Option<(Vec<u8>, usize)>, Error> {
    if buf.len() < GRPC_LPM_HEADER_LEN {
        return Ok(None);
    }
    if buf[0] != 0x00 {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "compressed gRPC frames are unsupported",
        ));
    }
    let msg_len = u32::from_be_bytes([buf[1], buf[2], buf[3], buf[4]]) as usize;
    if msg_len > MAX_GRPC_MESSAGE_BYTES {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!("gRPC frame length {msg_len} exceeds cap {MAX_GRPC_MESSAGE_BYTES}"),
        ));
    }
    let total = GRPC_LPM_HEADER_LEN
        .checked_add(msg_len)
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, "gRPC frame length overflow"))?;
    if buf.len() < total {
        return Ok(None);
    }
    let body = &buf[GRPC_LPM_HEADER_LEN..total];
    if body.is_empty() {
        return Ok(Some((Vec::new(), total)));
    }
    if body[0] != 0x0a {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!("unexpected gRPC Hunk protobuf tag 0x{:02x}", body[0]),
        ));
    }
    let (data_len_u64, vlen) = decode_protobuf_varint(&body[1..])?;
    let data_len = usize::try_from(data_len_u64)
        .map_err(|_| Error::new(ErrorKind::InvalidData, "gRPC Hunk data len overflow"))?;
    let start = 1 + vlen;
    let end = start
        .checked_add(data_len)
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, "gRPC Hunk slice overflow"))?;
    if end > body.len() {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "truncated gRPC Hunk protobuf bytes",
        ));
    }
    Ok(Some((body[start..end].to_vec(), total)))
}

fn encode_protobuf_varint(mut v: u64, out: &mut Vec<u8>) {
    loop {
        let mut byte = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            byte |= 0x80;
        }
        out.push(byte);
        if v == 0 {
            break;
        }
    }
}

fn decode_protobuf_varint(buf: &[u8]) -> Result<(u64, usize), Error> {
    let mut val = 0u64;
    let mut shift = 0u32;
    for (idx, &b) in buf.iter().enumerate() {
        if idx >= 10 {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "protobuf varint overflow",
            ));
        }
        val |= u64::from(b & 0x7f) << shift;
        if (b & 0x80) == 0 {
            return Ok((val, idx + 1));
        }
        shift += 7;
    }
    Err(Error::new(
        ErrorKind::UnexpectedEof,
        "truncated protobuf varint",
    ))
}

/// Bidirectional gRPC `Hunk` stream implementing `AsyncRead + AsyncWrite`.
pub struct GrpcStream<S> {
    inner: S,
    read_raw: Vec<u8>,
    plain_buf: Vec<u8>,
    plain_pos: usize,
    write_buf: Vec<u8>,
    write_pos: usize,
}

impl<S: fmt::Debug> fmt::Debug for GrpcStream<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GrpcStream").finish_non_exhaustive()
    }
}

impl<S> GrpcStream<S> {
    pub fn new(inner: S) -> Self {
        Self {
            inner,
            read_raw: Vec::new(),
            plain_buf: Vec::new(),
            plain_pos: 0,
            write_buf: Vec::new(),
            write_pos: 0,
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for GrpcStream<S> {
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
            if let Some((payload, consumed)) = decode_grpc_hunk(&this.read_raw)? {
                this.read_raw.drain(..consumed);
                if !payload.is_empty() {
                    this.plain_buf.extend_from_slice(&payload);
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
                    if this.read_raw.len().saturating_add(filled.len()) > MAX_GRPC_READ_RAW {
                        return Poll::Ready(Err(Error::new(
                            ErrorKind::InvalidData,
                            "gRPC read buffer exceeded cap",
                        )));
                    }
                    this.read_raw.extend_from_slice(filled);
                }
            }
        }
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for GrpcStream<S> {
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
                    return Poll::Ready(Err(Error::new(ErrorKind::WriteZero, "grpc write 0")));
                }
                Poll::Ready(Ok(n)) => this.write_pos += n,
            }
        }
        let chunk = buf.len().min(16_384);
        this.write_buf = encode_grpc_hunk(&buf[..chunk]);
        this.write_pos = 0;

        while this.write_pos < this.write_buf.len() {
            match Pin::new(&mut this.inner).poll_write(cx, &this.write_buf[this.write_pos..]) {
                Poll::Pending => return Poll::Ready(Ok(chunk)),
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                Poll::Ready(Ok(0)) => {
                    return Poll::Ready(Err(Error::new(ErrorKind::WriteZero, "grpc write 0")));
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
                    return Poll::Ready(Err(Error::new(ErrorKind::WriteZero, "grpc flush 0")));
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

fn sanitize_service_name(raw: &str) -> Result<String, OutboundError> {
    let trimmed = raw.trim().trim_matches('/');
    if trimmed.is_empty() {
        return Ok("GunService".to_string());
    }
    validate_http_token("grpc serviceName", trimmed)?;
    if trimmed.contains("..") || trimmed.contains(' ') {
        return Err(OutboundError::HandshakeFailed(
            "invalid gRPC serviceName".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

/// Orthogonal gRPC bidirectional stream transport composable over TCP, TLS, or REALITY.
#[derive(Debug, Clone)]
pub struct GrpcTransport {
    inner: Arc<dyn Transport>,
    host: String,
    service_name: String,
    headers: Vec<(String, String)>,
}

impl GrpcTransport {
    pub fn over_tcp(host: impl Into<String>, service_name: impl Into<String>) -> Self {
        Self::new(Arc::new(TcpTransport), host, service_name)
    }

    pub fn new(
        inner: Arc<dyn Transport>,
        host: impl Into<String>,
        service_name: impl Into<String>,
    ) -> Self {
        Self {
            inner,
            host: host.into(),
            service_name: service_name.into(),
            headers: Vec::new(),
        }
    }

    pub fn with_headers(mut self, headers: Vec<(String, String)>) -> Self {
        self.headers.extend(headers);
        self
    }

    pub fn service_name(&self) -> &str {
        &self.service_name
    }
}

impl Transport for GrpcTransport {
    fn dial<'a>(
        &'a self,
        addr: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            validate_http_token("grpc host", &self.host)?;
            let svc = sanitize_service_name(&self.service_name)?;
            let mut req = format!(
                "POST /{svc}/Tun HTTP/1.1\r\nHost: {}\r\nContent-Type: application/grpc\r\nTE: trailers\r\n",
                self.host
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

            let head = read_grpc_head(&mut stream).await?;
            let text = String::from_utf8_lossy(&head);
            let status = text.lines().next().unwrap_or("");
            if !status.contains(" 200") {
                return Err(OutboundError::HandshakeFailed(format!(
                    "gRPC tunnel rejected: {status}"
                )));
            }
            Ok(Box::new(GrpcStream::new(stream)) as BoxedStream)
        })
    }
}

/// Server-side gRPC acceptor returning `(GrpcStream<S>, service_name, headers)`.
pub async fn accept_grpc_server<S>(
    mut stream: S,
) -> Result<(GrpcStream<S>, String, BTreeMap<String, String>), Error>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let head = read_grpc_head(&mut stream).await?;
    let text = String::from_utf8_lossy(&head);
    let mut lines = text.lines();
    let req_line = lines
        .next()
        .ok_or_else(|| Error::new(ErrorKind::InvalidData, "missing gRPC request line"))?;
    let raw_path = req_line.split_whitespace().nth(1).unwrap_or("/");
    let service_name = raw_path
        .trim_start_matches('/')
        .strip_suffix("/Tun")
        .unwrap_or_else(|| raw_path.trim_matches('/'))
        .to_string();
    let mut headers = BTreeMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let resp = "HTTP/1.1 200 OK\r\nContent-Type: application/grpc\r\n\r\n";
    stream.write_all(resp.as_bytes()).await?;
    stream.flush().await?;
    Ok((GrpcStream::new(stream), service_name, headers))
}

async fn read_grpc_head<S: AsyncRead + Unpin>(stream: &mut S) -> Result<Vec<u8>, Error> {
    let mut buf = Vec::with_capacity(256);
    let mut b = [0u8; 1];
    while buf.len() < 4096 {
        stream.read_exact(&mut b).await?;
        buf.push(b[0]);
        if buf.ends_with(b"\r\n\r\n") {
            return Ok(buf);
        }
    }
    Err(Error::new(
        ErrorKind::InvalidData,
        "gRPC header exceeded 4096 bytes",
    ))
}
