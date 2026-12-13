pub mod proxies;

use std::fmt;
use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;

use crate::config::{OutboundNode, OutboundProtocol};
pub use crate::outbound::proxies::{HttpConnectOutbound, Socks5Outbound};

/// Bidirectional async byte stream returned by transports and outbounds.
pub trait AsyncStream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> AsyncStream for T {}

pub type BoxedStream = Box<dyn AsyncStream>;
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Target destination address (domain+port or literal socket address).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TargetAddr {
    Domain(String, u16),
    Socket(SocketAddr),
}

impl TargetAddr {
    pub fn host(&self) -> String {
        match self {
            Self::Domain(h, _) => h.clone(),
            Self::Socket(s) => s.ip().to_string(),
        }
    }

    pub fn port(&self) -> u16 {
        match self {
            Self::Domain(_, p) => *p,
            Self::Socket(s) => s.port(),
        }
    }

    pub fn to_host_port(&self) -> String {
        match self {
            Self::Domain(h, p) => format!("{h}:{p}"),
            Self::Socket(s) => s.to_string(),
        }
    }
}

impl fmt::Display for TargetAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_host_port())
    }
}

#[derive(Debug, Error)]
pub enum OutboundError {
    #[error("connection rejected by outbound '{0}'")]
    Rejected(String),
    #[error("protocol '{0:?}' is declared as a Stage 2 descriptor and not yet dialable")]
    ProtocolDescriptorOnly(OutboundProtocol),
    #[error("proxy handshake failed: {0}")]
    HandshakeFailed(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Orthogonal transport layer trait (TCP, TLS, QUIC, etc.).
pub trait Transport: Send + Sync + fmt::Debug {
    fn dial<'a>(
        &'a self,
        addr: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>>;
}

/// Default plain TCP transport.
#[derive(Debug, Default, Clone, Copy)]
pub struct TcpTransport;

impl Transport for TcpTransport {
    fn dial<'a>(
        &'a self,
        addr: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            let stream = match addr {
                TargetAddr::Socket(sa) => TcpStream::connect(*sa).await?,
                TargetAddr::Domain(host, port) => {
                    TcpStream::connect((host.as_str(), *port)).await?
                }
            };
            let _ = stream.set_nodelay(true);
            Ok(Box::new(stream) as BoxedStream)
        })
    }
}

/// Orthogonal outbound adapter trait.
pub trait Outbound: Send + Sync + fmt::Debug {
    fn name(&self) -> &str;
    fn protocol(&self) -> OutboundProtocol;
    fn connect<'a>(
        &'a self,
        target: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>>;
}

/// Direct outbound adapter forwarding straight over `TcpTransport`.
#[derive(Debug)]
pub struct DirectOutbound {
    name: String,
    transport: TcpTransport,
}

impl DirectOutbound {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            transport: TcpTransport,
        }
    }
}

impl Outbound for DirectOutbound {
    fn name(&self) -> &str {
        &self.name
    }

    fn protocol(&self) -> OutboundProtocol {
        OutboundProtocol::Direct
    }

    fn connect<'a>(
        &'a self,
        target: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        self.transport.dial(target)
    }
}

/// Reject outbound adapter unconditionally refusing traffic.
#[derive(Debug)]
pub struct RejectOutbound {
    name: String,
}

impl RejectOutbound {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into() }
    }
}

impl Outbound for RejectOutbound {
    fn name(&self) -> &str {
        &self.name
    }

    fn protocol(&self) -> OutboundProtocol {
        OutboundProtocol::Reject
    }

    fn connect<'a>(
        &'a self,
        _target: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        let name = self.name.clone();
        Box::pin(async move { Err(OutboundError::Rejected(name)) })
    }
}

/// Descriptor-only adapter for Stage 2 P0 protocols (`VLESS+Reality`, `Hysteria2`, `SS2022`, `WireGuard`).
#[derive(Debug)]
pub struct DescriptorOutbound {
    name: String,
    protocol: OutboundProtocol,
}

impl Outbound for DescriptorOutbound {
    fn name(&self) -> &str {
        &self.name
    }

    fn protocol(&self) -> OutboundProtocol {
        self.protocol
    }

    fn connect<'a>(
        &'a self,
        _target: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        let protocol = self.protocol;
        Box::pin(async move { Err(OutboundError::ProtocolDescriptorOnly(protocol)) })
    }
}

/// Build an executable `Outbound` instance from a declarative `OutboundNode`.
pub fn build_outbound(node: &OutboundNode) -> Arc<dyn Outbound> {
    match node.protocol {
        OutboundProtocol::Direct => Arc::new(DirectOutbound::new(node.name.clone())),
        OutboundProtocol::Reject => Arc::new(RejectOutbound::new(node.name.clone())),
        OutboundProtocol::Socks5 => Arc::new(Socks5Outbound::new(
            node.name.clone(),
            node.server.clone(),
            node.port,
        )),
        OutboundProtocol::HttpConnect => Arc::new(HttpConnectOutbound::new(
            node.name.clone(),
            node.server.clone(),
            node.port,
        )),
        other => Arc::new(DescriptorOutbound {
            name: node.name.clone(),
            protocol: other,
        }),
    }
}
