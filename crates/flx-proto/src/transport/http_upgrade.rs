use std::collections::BTreeMap;
use std::io::{Error, ErrorKind};
use std::sync::Arc;

use flx_core::outbound::{BoxFuture, BoxedStream, TcpTransport};
use flx_core::{OutboundError, TargetAddr, Transport};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::transport::ws::validate_http_token;
pub use crate::transport::xhttp::{
    MAX_XHTTP_FRAME_PAYLOAD, XhttpFrame, XhttpStream, XhttpTransport, accept_xhttp_server,
};

/// Orthogonal HTTPUpgrade transport (RFC 9110 `Upgrade: websocket` -> raw zero-framing takeover).
#[derive(Debug, Clone)]
pub struct HttpUpgradeTransport {
    inner: Arc<dyn Transport>,
    host: String,
    path: String,
    headers: Vec<(String, String)>,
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
            headers: Vec::new(),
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
}

impl Transport for HttpUpgradeTransport {
    fn dial<'a>(
        &'a self,
        addr: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            validate_http_token("httpupgrade path", &self.path)?;
            validate_http_token("httpupgrade host", &self.host)?;
            let mut req = format!(
                "GET {} HTTP/1.1\r\nHost: {}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n",
                self.path, self.host
            );
            for (k, v) in &self.headers {
                validate_http_token("header name", k)?;
                validate_http_token("header value", v)?;
                if !k.eq_ignore_ascii_case("host")
                    && !k.eq_ignore_ascii_case("connection")
                    && !k.eq_ignore_ascii_case("upgrade")
                {
                    req.push_str(k);
                    req.push_str(": ");
                    req.push_str(v);
                    req.push_str("\r\n");
                }
            }
            req.push_str("\r\n");

            let mut stream = self.inner.dial(addr).await?;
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
pub async fn accept_http_upgrade<S>(stream: S) -> Result<(S, String), Error>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (stream, path, _) = accept_http_upgrade_with_headers(stream).await?;
    Ok((stream, path))
}

/// Server-side HTTPUpgrade acceptor returning `(raw_stream, request_path, lowercased_headers)`.
pub async fn accept_http_upgrade_with_headers<S>(
    mut stream: S,
) -> Result<(S, String, BTreeMap<String, String>), Error>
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
    let mut lines = head.lines();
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
    let resp =
        "HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\r\n";
    stream.write_all(resp.as_bytes()).await?;
    stream.flush().await?;
    Ok((stream, path, headers))
}
