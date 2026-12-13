use std::io::{Error, ErrorKind};
use std::sync::Arc;

use flx_core::outbound::{BoxFuture, BoxedStream, TcpTransport};
use flx_core::{OutboundError, TargetAddr, Transport};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Orthogonal HTTPUpgrade transport (RFC 9110 `Upgrade: websocket` -> raw stream takeover).
#[derive(Debug)]
pub struct HttpUpgradeTransport {
    inner: Arc<dyn Transport>,
    host: String,
    path: String,
}

impl HttpUpgradeTransport {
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

impl Transport for HttpUpgradeTransport {
    fn dial<'a>(
        &'a self,
        addr: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            let mut stream = self.inner.dial(addr).await?;
            let req = format!(
                "GET {} HTTP/1.1\r\nHost: {}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n",
                self.path, self.host
            );
            stream.write_all(req.as_bytes()).await?;
            stream.flush().await?;

            let mut buf = Vec::with_capacity(256);
            let mut b = [0u8; 1];
            while buf.len() < 4096 {
                stream.read_exact(&mut b).await?;
                buf.push(b[0]);
                if buf.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            if !buf.ends_with(b"\r\n\r\n") {
                return Err(OutboundError::Io(Error::new(
                    ErrorKind::InvalidData,
                    "HTTPUpgrade response header exceeded 4096 bytes",
                )));
            }
            let head = String::from_utf8_lossy(&buf);
            let status = head.lines().next().unwrap_or("");
            if !status.contains(" 101") {
                return Err(OutboundError::HandshakeFailed(format!(
                    "HTTPUpgrade rejected: {status}"
                )));
            }
            Ok(stream)
        })
    }
}

/// Server-side HTTPUpgrade acceptor returning `(raw_stream, request_path)`.
pub async fn accept_http_upgrade<S>(mut stream: S) -> Result<(S, String), Error>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut buf = Vec::with_capacity(256);
    let mut b = [0u8; 1];
    while buf.len() < 4096 {
        stream.read_exact(&mut b).await?;
        buf.push(b[0]);
        if buf.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    if !buf.ends_with(b"\r\n\r\n") {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "HTTPUpgrade request header exceeded 4096 bytes",
        ));
    }
    let head = String::from_utf8_lossy(&buf);
    let path = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .unwrap_or("/")
        .to_string();
    let resp =
        "HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n";
    stream.write_all(resp.as_bytes()).await?;
    stream.flush().await?;
    Ok((stream, path))
}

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
        let mut out = Vec::with_capacity(25 + self.payload.len());
        out.extend_from_slice(&self.session_id);
        out.extend_from_slice(&self.seq.to_be_bytes());
        out.push(self.flags);
        out.extend_from_slice(&(self.payload.len() as u32).to_be_bytes());
        out.extend_from_slice(&self.payload);
        out
    }

    pub fn decode(buf: &[u8]) -> Result<(Self, usize), Error> {
        if buf.len() < 25 {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated XHTTP frame header",
            ));
        }
        let mut session_id = [0u8; 16];
        session_id.copy_from_slice(&buf[..16]);
        let seq = u32::from_be_bytes([buf[16], buf[17], buf[18], buf[19]]);
        let flags = buf[20];
        let len = u32::from_be_bytes([buf[21], buf[22], buf[23], buf[24]]) as usize;
        if buf.len() < 25 + len {
            return Err(Error::new(
                ErrorKind::UnexpectedEof,
                "truncated XHTTP frame payload",
            ));
        }
        Ok((
            Self {
                session_id,
                seq,
                flags,
                payload: buf[25..25 + len].to_vec(),
            },
            25 + len,
        ))
    }
}

/// XHTTP split-stream transport (decoupled upload/download paths over HTTP/1.1+ or TLS).
#[derive(Debug)]
pub struct XhttpTransport {
    inner: Arc<dyn Transport>,
    host: String,
    path: String,
    mode: String,
}

impl XhttpTransport {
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
        }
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
            let mut stream = self.inner.dial(addr).await?;
            let req = format!(
                "POST {} HTTP/1.1\r\nHost: {}\r\nX-Flx-Xhttp-Mode: {}\r\nContent-Type: application/octet-stream\r\nTransfer-Encoding: chunked\r\n\r\n",
                self.path, self.host, self.mode
            );
            stream.write_all(req.as_bytes()).await?;
            stream.flush().await?;
            Ok(stream)
        })
    }
}
