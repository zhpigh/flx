use std::fmt;
use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use flx_core::OutboundProtocol;
use flx_core::outbound::{BoxFuture, BoxedStream, TcpTransport};
use flx_core::{Outbound, OutboundError, TargetAddr, Transport};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};

use crate::transport::{TlsConfig, TlsTransport};
pub use crate::vless_vision::{VisionCommand, VisionFrame, VlessServer, VlessServerStats};

pub const VLESS_VERSION: u8 = 0x00;

/// VLESS command byte (`0x01` TCP, `0x02` UDP, `0x03` Mux).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum VlessCommand {
    Tcp = 0x01,
    Udp = 0x02,
    Mux = 0x03,
}

/// Parse a canonical 36-char (or 32-hex-char) UUID string into 16 raw bytes.
/// Strictly requires ASCII hex digits before byte slicing to prevent UTF-8 char-boundary panics (L-009).
pub fn parse_uuid(raw: &str) -> Result<[u8; 16], OutboundError> {
    let hex: String = raw.chars().filter(|c| *c != '-').collect();
    if !hex.is_ascii() || hex.len() != 32 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(OutboundError::HandshakeFailed(format!(
            "invalid VLESS UUID format (expected 32 ASCII hex digits, got {} bytes)",
            raw.len()
        )));
    }
    let mut out = [0u8; 16];
    for i in 0..16 {
        out[i] = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16)
            .map_err(|_| OutboundError::HandshakeFailed("invalid hex in VLESS UUID".to_string()))?;
    }
    Ok(out)
}

/// Encode VLESS v0 binary request header.
pub fn encode_vless_request(
    uuid: &[u8; 16],
    addons: &[u8],
    cmd: VlessCommand,
    target: &TargetAddr,
) -> Result<Vec<u8>, Error> {
    let addons_len = u8::try_from(addons.len())
        .map_err(|_| Error::new(ErrorKind::InvalidInput, "VLESS addons > 255 bytes"))?;
    let mut out = Vec::with_capacity(64 + addons.len());
    out.push(VLESS_VERSION);
    out.extend_from_slice(uuid);
    out.push(addons_len);
    out.extend_from_slice(addons);
    out.push(cmd as u8);
    out.extend_from_slice(&target.port().to_be_bytes());
    match target {
        TargetAddr::Socket(SocketAddr::V4(v4)) => {
            out.push(0x01);
            out.extend_from_slice(&v4.ip().octets());
        }
        TargetAddr::Socket(SocketAddr::V6(v6)) => {
            out.push(0x03);
            out.extend_from_slice(&v6.ip().octets());
        }
        TargetAddr::Domain(host, _) => {
            if let Ok(ip) = host.parse::<IpAddr>() {
                match ip {
                    IpAddr::V4(v4) => {
                        out.push(0x01);
                        out.extend_from_slice(&v4.octets());
                    }
                    IpAddr::V6(v6) => {
                        out.push(0x03);
                        out.extend_from_slice(&v6.octets());
                    }
                }
            } else {
                let bytes = host.as_bytes();
                let len = u8::try_from(bytes.len())
                    .map_err(|_| Error::new(ErrorKind::InvalidInput, "VLESS domain > 255 bytes"))?;
                out.push(0x02);
                out.push(len);
                out.extend_from_slice(bytes);
            }
        }
    }
    Ok(out)
}

/// Read VLESS v0 binary request header from an async stream.
pub async fn read_vless_request<R: AsyncRead + Unpin>(
    reader: &mut R,
) -> Result<([u8; 16], Vec<u8>, VlessCommand, TargetAddr), Error> {
    let mut head = [0u8; 18];
    reader.read_exact(&mut head).await?;
    if head[0] != VLESS_VERSION {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "unsupported VLESS version",
        ));
    }
    let mut uuid = [0u8; 16];
    uuid.copy_from_slice(&head[1..17]);
    let addons_len = head[17] as usize;
    let mut addons = vec![0u8; addons_len];
    if addons_len > 0 {
        reader.read_exact(&mut addons).await?;
    }
    let mut cmd_port_atyp = [0u8; 4];
    reader.read_exact(&mut cmd_port_atyp).await?;
    let cmd = match cmd_port_atyp[0] {
        0x01 => VlessCommand::Tcp,
        0x02 => VlessCommand::Udp,
        0x03 => VlessCommand::Mux,
        other => {
            return Err(Error::new(
                ErrorKind::InvalidData,
                format!("invalid VLESS command 0x{other:02x}"),
            ));
        }
    };
    let port = u16::from_be_bytes([cmd_port_atyp[1], cmd_port_atyp[2]]);
    let target = match cmd_port_atyp[3] {
        0x01 => {
            let mut ip = [0u8; 4];
            reader.read_exact(&mut ip).await?;
            TargetAddr::Socket(SocketAddr::new(IpAddr::V4(Ipv4Addr::from(ip)), port))
        }
        0x02 => {
            let mut len = [0u8; 1];
            reader.read_exact(&mut len).await?;
            let mut host = vec![0u8; len[0] as usize];
            reader.read_exact(&mut host).await?;
            let domain = String::from_utf8(host)
                .map_err(|_| Error::new(ErrorKind::InvalidData, "invalid utf-8 domain"))?;
            TargetAddr::Domain(domain, port)
        }
        0x03 => {
            let mut ip = [0u8; 16];
            reader.read_exact(&mut ip).await?;
            TargetAddr::Socket(SocketAddr::new(IpAddr::V6(Ipv6Addr::from(ip)), port))
        }
        other => {
            return Err(Error::new(
                ErrorKind::InvalidData,
                format!("unsupported VLESS ATYP 0x{other:02x}"),
            ));
        }
    };
    Ok((uuid, addons, cmd, target))
}

/// Client stream wrapper that strips the VLESS response header (`[ver | addons_len | addons]`) on first read.
struct VlessClientStream {
    inner: BoxedStream,
    header_stripped: bool,
    hdr_buf: [u8; 2],
    hdr_pos: usize,
    addons_rem: usize,
}

impl fmt::Debug for VlessClientStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VlessClientStream")
            .field("header_stripped", &self.header_stripped)
            .finish()
    }
}

impl AsyncRead for VlessClientStream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<Result<(), Error>> {
        let this = &mut *self;
        while !this.header_stripped {
            if this.hdr_pos < 2 {
                let mut rb = ReadBuf::new(&mut this.hdr_buf[this.hdr_pos..]);
                match Pin::new(&mut this.inner).poll_read(cx, &mut rb) {
                    Poll::Pending => return Poll::Pending,
                    Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                    Poll::Ready(Ok(())) => {
                        let n = rb.filled().len();
                        if n == 0 {
                            return Poll::Ready(Err(Error::new(
                                ErrorKind::UnexpectedEof,
                                "EOF before VLESS response header",
                            )));
                        }
                        this.hdr_pos += n;
                        if this.hdr_pos == 2 {
                            if this.hdr_buf[0] != VLESS_VERSION {
                                return Poll::Ready(Err(Error::new(
                                    ErrorKind::InvalidData,
                                    "invalid VLESS response version",
                                )));
                            }
                            this.addons_rem = this.hdr_buf[1] as usize;
                            if this.addons_rem == 0 {
                                this.header_stripped = true;
                            }
                        }
                    }
                }
            } else if this.addons_rem > 0 {
                let mut discard = [0u8; 256];
                let to_read = this.addons_rem.min(discard.len());
                let mut rb = ReadBuf::new(&mut discard[..to_read]);
                match Pin::new(&mut this.inner).poll_read(cx, &mut rb) {
                    Poll::Pending => return Poll::Pending,
                    Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                    Poll::Ready(Ok(())) => {
                        let n = rb.filled().len();
                        if n == 0 {
                            return Poll::Ready(Err(Error::new(
                                ErrorKind::UnexpectedEof,
                                "EOF in VLESS response addons",
                            )));
                        }
                        this.addons_rem -= n;
                        if this.addons_rem == 0 {
                            this.header_stripped = true;
                        }
                    }
                }
            }
        }
        Pin::new(&mut this.inner).poll_read(cx, buf)
    }
}

impl AsyncWrite for VlessClientStream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<Result<usize, Error>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Error>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Result<(), Error>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

/// Real VLESS v0 outbound composable over any `Transport` (TCP, TLS+Reality, WebSocket, HTTPUpgrade, XHTTP).
#[derive(Debug)]
pub struct VlessOutbound {
    name: String,
    server: TargetAddr,
    uuid: [u8; 16],
    flow: Option<String>,
    transport: Arc<dyn Transport>,
}

impl VlessOutbound {
    pub fn over_tcp(name: impl Into<String>, server: TargetAddr, uuid: [u8; 16]) -> Self {
        Self::with_transport(name, server, uuid, None, Arc::new(TcpTransport))
    }

    pub fn over_tls(
        name: impl Into<String>,
        server: TargetAddr,
        uuid: [u8; 16],
        tls: TlsConfig,
    ) -> Self {
        Self::with_transport(
            name,
            server,
            uuid,
            None,
            Arc::new(TlsTransport::over_tcp(tls)),
        )
    }

    pub fn with_transport(
        name: impl Into<String>,
        server: TargetAddr,
        uuid: [u8; 16],
        flow: Option<String>,
        transport: Arc<dyn Transport>,
    ) -> Self {
        Self {
            name: name.into(),
            server,
            uuid,
            flow,
            transport,
        }
    }
}

impl Outbound for VlessOutbound {
    fn name(&self) -> &str {
        &self.name
    }

    fn protocol(&self) -> OutboundProtocol {
        OutboundProtocol::Vless
    }

    fn connect<'a>(
        &'a self,
        target: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            let mut stream = self.transport.dial(&self.server).await?;
            let addons = self.flow.as_deref().map(|f| f.as_bytes()).unwrap_or(&[]);
            let req = encode_vless_request(&self.uuid, addons, VlessCommand::Tcp, target)?;
            stream.write_all(&req).await?;
            stream.flush().await?;
            Ok(Box::new(VlessClientStream {
                inner: stream,
                header_stripped: false,
                hdr_buf: [0u8; 2],
                hdr_pos: 0,
                addons_rem: 0,
            }) as BoxedStream)
        })
    }
}
