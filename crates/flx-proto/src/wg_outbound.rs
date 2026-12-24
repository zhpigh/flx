use std::collections::BTreeMap;
use std::fmt;
use std::net::SocketAddr;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_core::outbound::{BoxFuture, BoxedStream};
use flx_core::{Outbound, OutboundError, OutboundNode, OutboundProtocol, TargetAddr};
use zeroize::Zeroize;

use crate::quic_util::resolve_target_socket_addr;
use crate::wireguard::{AmneziaWgConfig, WireGuardPeer};

/// WireGuard / AmneziaWG outbound carrying a domain-or-socket endpoint resolved asynchronously
/// via `tokio::net::lookup_host` before establishing a real `WireGuardPeer` L3 tunnel.
#[derive(Clone)]
pub struct WireGuardOutbound {
    name: String,
    server: TargetAddr,
    local_private: [u8; 32],
    peer_public: [u8; 32],
    preshared_key: Option<[u8; 32]>,
    amnezia: Option<AmneziaWgConfig>,
}

impl fmt::Debug for WireGuardOutbound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WireGuardOutbound")
            .field("name", &self.name)
            .field("server", &self.server)
            .field("local_private", &"[REDACTED]")
            .field("peer_public_prefix", &&self.peer_public[..4])
            .field(
                "preshared_key",
                &if self.preshared_key.is_some() {
                    "[REDACTED]"
                } else {
                    "None"
                },
            )
            .field("amnezia", &self.amnezia)
            .finish()
    }
}

impl Drop for WireGuardOutbound {
    fn drop(&mut self) {
        self.local_private.zeroize();
        if let Some(ref mut psk) = self.preshared_key {
            psk.zeroize();
        }
    }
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

    /// Construct a validated `WireGuardOutbound` from an `OutboundNode` (fail-closed: never
    /// accepts missing/all-zero keys or silently downgrades to `direct`).
    pub fn from_node(node: &OutboundNode) -> Result<Self, OutboundError> {
        if node.server.trim().is_empty() || node.port == 0 {
            return Err(OutboundError::HandshakeFailed(
                "WireGuard node missing valid server/port".to_string(),
            ));
        }
        let target = TargetAddr::Domain(node.server.clone(), node.port);
        let raw_priv = node
            .transport_options
            .get("private_key")
            .or_else(|| node.transport_options.get("private-key"))
            .map(String::as_str)
            .or(node.credential_ref.as_deref())
            .ok_or_else(|| {
                OutboundError::HandshakeFailed("WireGuard missing private_key".to_string())
            })?;
        let local_private = decode_nonzero_key32(raw_priv, "private_key")?;

        let raw_pub = node
            .transport_options
            .get("peer_public_key")
            .or_else(|| node.transport_options.get("peer-public-key"))
            .or_else(|| node.transport_options.get("public_key"))
            .or_else(|| node.transport_options.get("public-key"))
            .or_else(|| node.transport_options.get("publickey"))
            .map(String::as_str)
            .ok_or_else(|| {
                OutboundError::HandshakeFailed("WireGuard missing peer_public_key".to_string())
            })?;
        let peer_public = decode_nonzero_key32(raw_pub, "peer_public_key")?;

        let preshared_key = match node
            .transport_options
            .get("preshared_key")
            .or_else(|| node.transport_options.get("preshared-key"))
            .or_else(|| node.transport_options.get("pre_shared_key"))
            .or_else(|| node.transport_options.get("pre-shared-key"))
            .or_else(|| node.transport_options.get("presharedkey"))
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
        {
            Some(raw_psk) => Some(decode_nonzero_key32(raw_psk, "preshared_key")?),
            None => None,
        };

        let amnezia = parse_amnezia_wg_opts(&node.transport_options)?;
        Ok(Self::new(
            node.name.clone(),
            target,
            local_private,
            peer_public,
            preshared_key,
            amnezia,
        ))
    }

    pub fn server(&self) -> &TargetAddr {
        &self.server
    }

    pub fn amnezia(&self) -> Option<&AmneziaWgConfig> {
        self.amnezia.as_ref()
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

fn decode_nonzero_key32(raw: &str, field: &str) -> Result<[u8; 32], OutboundError> {
    let mut bytes = STANDARD.decode(raw.trim()).map_err(|_| {
        OutboundError::HandshakeFailed(format!("WireGuard {field} is not valid base64"))
    })?;
    if bytes.len() != 32 {
        let got_len = bytes.len();
        bytes.zeroize();
        return Err(OutboundError::HandshakeFailed(format!(
            "WireGuard {field} must decode to 32 bytes, got {got_len}"
        )));
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&bytes);
    bytes.zeroize();
    if out.iter().all(|&b| b == 0) {
        out.zeroize();
        return Err(OutboundError::HandshakeFailed(format!(
            "WireGuard {field} cannot be all-zero"
        )));
    }
    Ok(out)
}

fn parse_amnezia_wg_opts(
    opts: &BTreeMap<String, String>,
) -> Result<Option<AmneziaWgConfig>, OutboundError> {
    let keys = ["jc", "jmin", "jmax", "s1", "s2", "h1", "h2", "h3", "h4"];
    if !keys.iter().any(|k| opts.contains_key(*k)) {
        return Ok(None);
    }
    let def = AmneziaWgConfig::sample_obfuscation();
    let cfg = AmneziaWgConfig {
        jc: parse_u16_opt(opts, "jc", def.jc)?,
        jmin: parse_u16_opt(opts, "jmin", def.jmin)?,
        jmax: parse_u16_opt(opts, "jmax", def.jmax)?,
        s1: parse_u16_opt(opts, "s1", def.s1)?,
        s2: parse_u16_opt(opts, "s2", def.s2)?,
        h1: parse_u32_opt(opts, "h1", def.h1)?,
        h2: parse_u32_opt(opts, "h2", def.h2)?,
        h3: parse_u32_opt(opts, "h3", def.h3)?,
        h4: parse_u32_opt(opts, "h4", def.h4)?,
    };
    cfg.validate()
        .map_err(|e| OutboundError::HandshakeFailed(e.to_string()))?;
    Ok(Some(cfg))
}

fn parse_u16_opt(
    opts: &BTreeMap<String, String>,
    key: &str,
    default: u16,
) -> Result<u16, OutboundError> {
    match opts.get(key) {
        Some(raw) => raw.trim().parse::<u16>().map_err(|_| {
            OutboundError::HandshakeFailed(format!("invalid AmneziaWG {key} value '{raw}'"))
        }),
        None => Ok(default),
    }
}

fn parse_u32_opt(
    opts: &BTreeMap<String, String>,
    key: &str,
    default: u32,
) -> Result<u32, OutboundError> {
    match opts.get(key) {
        Some(raw) => raw.trim().parse::<u32>().map_err(|_| {
            OutboundError::HandshakeFailed(format!("invalid AmneziaWG {key} value '{raw}'"))
        }),
        None => Ok(default),
    }
}
