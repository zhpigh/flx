use std::net::SocketAddr;

use flx_core::outbound::{BoxFuture, BoxedStream};
use flx_core::{Outbound, OutboundError, OutboundProtocol, TargetAddr};

use crate::quic_util::resolve_target_socket_addr;
use crate::wireguard::{AmneziaWgConfig, WireGuardPeer};

/// WireGuard / AmneziaWG outbound carrying a domain-or-socket endpoint resolved asynchronously
/// via `tokio::net::lookup_host` before establishing a real `WireGuardPeer` L3 tunnel.
#[derive(Debug, Clone)]
pub struct WireGuardOutbound {
    name: String,
    server: TargetAddr,
    local_private: [u8; 32],
    peer_public: [u8; 32],
    preshared_key: Option<[u8; 32]>,
    amnezia: Option<AmneziaWgConfig>,
}

impl WireGuardOutbound {
    pub fn new(
        name: impl Into<String>,
        server: TargetAddr,
        local_private: [u8; 32],
        peer_public: [u8; 32],
        preshared_key: Option<[u8; 32]>,
        amnezia: Option<AmneziaWgConfig>,
    ) -> Self {
        Self {
            name: name.into(),
            server,
            local_private,
            peer_public,
            preshared_key,
            amnezia,
        }
    }

    pub fn server(&self) -> &TargetAddr {
        &self.server
    }

    /// Resolve `self.server` asynchronously to a concrete `SocketAddr` via `tokio::net::lookup_host`.
    pub async fn resolve_peer_addr(&self) -> Result<SocketAddr, OutboundError> {
        resolve_target_socket_addr(&self.server).await
    }

    /// Resolve the peer endpoint and bind a live `WireGuardPeer` UDP tunnel.
    pub async fn bind_peer(&self, bind_addr: SocketAddr) -> Result<WireGuardPeer, OutboundError> {
        let peer_addr = self.resolve_peer_addr().await?;
        WireGuardPeer::bind(
            bind_addr,
            peer_addr,
            self.local_private,
            self.peer_public,
            self.preshared_key,
            self.amnezia.clone(),
        )
        .await
        .map_err(OutboundError::Io)
    }
}

impl Outbound for WireGuardOutbound {
    fn name(&self) -> &str {
        &self.name
    }

    fn protocol(&self) -> OutboundProtocol {
        OutboundProtocol::WireGuard
    }

    fn connect<'a>(
        &'a self,
        _target: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            let peer_addr = self.resolve_peer_addr().await?;
            let bind: SocketAddr = if peer_addr.is_ipv6() {
                ([0, 0, 0, 0, 0, 0, 0, 0], 0).into()
            } else {
                ([0, 0, 0, 0], 0).into()
            };
            let mut peer = WireGuardPeer::bind(
                bind,
                peer_addr,
                self.local_private,
                self.peer_public,
                self.preshared_key,
                self.amnezia.clone(),
            )
            .await
            .map_err(OutboundError::Io)?;
            peer.initiate_handshake().await.map_err(OutboundError::Io)?;
            Err(OutboundError::HandshakeFailed(format!(
                "WireGuard L3 tunnel resolved peer {peer_addr}; use L3 TUN fast-path or bind_peer() for raw IP packets"
            )))
        })
    }
}
