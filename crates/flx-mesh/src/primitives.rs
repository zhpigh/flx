//! Four Remote Interconnect Primitives + Cross-Plane Access Controls:
//! - Subnet Router (advertise & route LAN CIDRs e.g. `192.168.1.0/24` through gateway peer)
//! - Exit Node (encrypted exit routing with verified end-state truth)
//! - Serve / Funnel (zero-VPS local service exposure to authorized mesh peers)
//! - Fine-grained `PortExposureAcl` + Ed25519 verified `(peer_node_id, peer_pubkey_fingerprint)`
//!   passthrough to local application layer (`mgo` requirement)
//! - Mobile Companion Mode (`127.0.0.1` / UDS requiring only `INTERNET` permission)

use flx_core::VecMap;
use std::collections::BTreeSet;
use std::io::{Error, ErrorKind};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use flx_core::QosClass;
use flx_core::routing::trie::IpCidr;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::identity::{PeerIdentity, verify_peer_signature};
use crate::relay::MeshLinkTruth;

/// High-risk local control ports denied by default by `PortExposureAcl` (e.g. `:17320` admin console).
pub const HIGH_RISK_DEFAULT_DENIED_PORTS: &[u16] = &[22, 2375, 6443, 17320];

/// Advertised LAN subnet routed through a Mesh gateway peer (`Subnet Router`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubnetRoute {
    pub cidr: String,
    pub gateway_peer_id: String,
    pub metric: u16,
    pub verified: bool,
}

#[derive(Debug, Clone, Default)]
pub struct SubnetRouterTable {
    routes: Vec<(IpCidr, SubnetRoute)>,
}

impl SubnetRouterTable {
    pub fn advertise(&mut self, route: SubnetRoute) -> Result<(), Error> {
        let parsed = IpCidr::parse(&route.cidr).ok_or_else(|| {
            Error::new(
                ErrorKind::InvalidInput,
                format!("invalid subnet CIDR '{}'", route.cidr),
            )
        })?;
        self.routes.retain(|(_, r)| r.cidr != route.cidr);
        self.routes.push((parsed, route));
        flx_core::compact_sort_by_key(&mut self.routes, |(_, r)| r.metric);
        Ok(())
    }

    pub fn resolve(&self, dst: IpAddr) -> Option<&SubnetRoute> {
        self.routes
            .iter()
            .find(|(cidr, _)| cidr.contains(dst))
            .map(|(_, r)| r)
    }

    pub fn list(&self) -> Vec<SubnetRoute> {
        self.routes.iter().map(|(_, r)| r.clone()).collect()
    }
}

/// Encrypted Exit Node configuration (end-state truth never marks active until probe verified).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExitNodeConfig {
    pub peer_id: String,
    pub allow_lan_access: bool,
    pub state: MeshLinkTruth,
}

/// Zero-VPS Serve / Funnel rule mapping a local service to authorized peers or controlled entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServeFunnelRule {
    pub rule_id: String,
    pub local_port: u16,
    pub public_funnel: bool,
    pub allowed_peers: Vec<String>,
    pub description: String,
}

/// Single allowed port rule inside `PortExposureAcl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortExposureRule {
    pub port: u16,
    pub allowed_peers: BTreeSet<String>,
    pub require_peer_signature: bool,
    pub label: String,
}

/// Default-deny fine-grained port exposure ACL (`mgo` requirement):
/// - Denies unlisted ports and high-risk control ports (like `:17320`) by default
/// - Permits only explicitly whitelisted authenticated ports (like `:17322`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PortExposureAcl {
    allowed: VecMap<u16, PortExposureRule>,
}

impl PortExposureAcl {
    /// Explicitly allow a port. High-risk ports (such as `:17320`) are rejected unless
    /// `allow_high_risk == true` (which must only be granted to trusted Human actors).
    pub fn allow_port(
        &mut self,
        port: u16,
        allowed_peers: Vec<String>,
        label: impl Into<String>,
        allow_high_risk: bool,
    ) -> Result<PortExposureRule, Error> {
        if port == 0 {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "port 0 cannot be exposed",
            ));
        }
        if HIGH_RISK_DEFAULT_DENIED_PORTS.contains(&port) && !allow_high_risk {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                format!(
                    "port :{port} is a high-risk local control port denied by default by PortExposureAcl"
                ),
            ));
        }
        let rule = PortExposureRule {
            port,
            allowed_peers: allowed_peers.into_iter().collect(),
            require_peer_signature: true,
            label: label.into(),
        };
        self.allowed.insert(port, rule.clone());
        Ok(rule)
    }

    pub fn revoke_port(&mut self, port: u16) -> bool {
        self.allowed.remove(&port).is_some()
    }

    /// Remove a revoked/forgotten peer from all port exposure allowlists.
    pub fn revoke_peer(&mut self, peer_node_id: &str) {
        for rule in self.allowed.values_mut() {
            rule.allowed_peers.remove(peer_node_id);
        }
    }

    /// Evaluate whether `peer_node_id` is authorized to reach `port`.
    pub fn authorize(&self, port: u16, peer_node_id: &str) -> Result<&PortExposureRule, Error> {
        let Some(rule) = self.allowed.get(&port) else {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                format!("port :{port} is denied by PortExposureAcl"),
            ));
        };
        if !rule.allowed_peers.is_empty() && !rule.allowed_peers.contains(peer_node_id) {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                format!("peer '{peer_node_id}' is not whitelisted for port :{port}"),
            ));
        }
        Ok(rule)
    }

    pub fn rules(&self) -> Vec<PortExposureRule> {
        self.allowed.values().cloned().collect()
    }
}

/// Cryptographically verified peer identity context passed to the local application layer
/// on every accepted mesh inbound connection (`mgo` requirement).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InboundPeerContext {
    pub peer_node_id: String,
    pub peer_pubkey_fingerprint: String,
    pub target_port: u16,
    pub qos_class: QosClass,
}

#[derive(Debug, Serialize, Deserialize)]
struct AuthHandshakeFrame {
    node_id: String,
    target_port: u16,
    qos_class: QosClass,
    signature_hex: String,
}

/// Perform the client side of an authenticated mesh inbound connection over a real `TcpStream`.
pub async fn connect_authenticated_mesh_port(
    addr: SocketAddr,
    identity: &PeerIdentity,
    target_port: u16,
    qos_class: QosClass,
) -> Result<TcpStream, Error> {
    let mut stream = TcpStream::connect(addr).await?;
    let mut challenge = [0u8; 16];
    stream.read_exact(&mut challenge).await?;

    let msg = build_auth_signing_message(&challenge, target_port);
    let sig = identity.sign(&msg);
    let frame = AuthHandshakeFrame {
        node_id: identity.node_id().to_string(),
        target_port,
        qos_class,
        signature_hex: crate::identity::encode_hex(&sig),
    };
    let payload = flx_core::to_compact_json_vec(&frame)
        .map_err(|e| Error::new(ErrorKind::InvalidData, e.to_string()))?;
    stream
        .write_all(&(payload.len() as u16).to_be_bytes())
        .await?;
    stream.write_all(&payload).await?;

    let mut status = [0u8; 1];
    stream.read_exact(&mut status).await?;
    if status[0] != 0x00 {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "mesh PortExposureAcl or Ed25519 signature rejected connection",
        ));
    }
    Ok(stream)
}

/// Accept a single inbound mesh connection on `listener`, verify Ed25519 signature + `PortExposureAcl`,
/// and return `(InboundPeerContext, TcpStream)` for transparent passthrough to local app handlers.
pub async fn accept_authenticated_mesh_port(
    listener: &TcpListener,
    acl: Arc<PortExposureAcl>,
) -> Result<(InboundPeerContext, TcpStream), Error> {
    let (mut stream, _) = listener.accept().await?;
    let mut challenge = [0u8; 16];
    getrandom::fill(&mut challenge).map_err(|_| Error::other("csprng failure"))?;
    stream.write_all(&challenge).await?;

    let mut len_buf = [0u8; 2];
    stream.read_exact(&mut len_buf).await?;
    let len = u16::from_be_bytes(len_buf) as usize;
    if len == 0 || len > 4096 {
        let _ = stream.write_all(&[0x01]).await;
        return Err(Error::new(
            ErrorKind::InvalidData,
            "invalid auth handshake size",
        ));
    }
    let mut buf = vec![0u8; len];
    stream.read_exact(&mut buf).await?;

    let frame: AuthHandshakeFrame = flx_core::parse_json_utf8(&buf)
        .map_err(|_| Error::new(ErrorKind::InvalidData, "malformed auth handshake frame"))?;
    let Some(sig) = crate::identity::decode_hex(&frame.signature_hex) else {
        let _ = stream.write_all(&[0x01]).await;
        return Err(Error::new(ErrorKind::InvalidData, "invalid signature hex"));
    };

    let msg = build_auth_signing_message(&challenge, frame.target_port);
    let (peer_node_id, peer_pubkey_fingerprint) =
        match verify_peer_signature(&frame.node_id, &msg, &sig) {
            Ok(v) => v,
            Err(e) => {
                let _ = stream.write_all(&[0x01]).await;
                return Err(e);
            }
        };

    if let Err(e) = acl.authorize(frame.target_port, &peer_node_id) {
        let _ = stream.write_all(&[0x01]).await;
        return Err(e);
    }

    stream.write_all(&[0x00]).await?;
    Ok((
        InboundPeerContext {
            peer_node_id,
            peer_pubkey_fingerprint,
            target_port: frame.target_port,
            qos_class: frame.qos_class,
        },
        stream,
    ))
}

fn build_auth_signing_message(challenge: &[u8; 16], target_port: u16) -> Vec<u8> {
    let mut msg = Vec::with_capacity(28);
    msg.extend_from_slice(b"flx-mesh-acl:");
    msg.extend_from_slice(challenge);
    msg.extend_from_slice(&target_port.to_be_bytes());
    msg
}

/// Mobile companion proxy configuration (loopback/UDS only; requires only `INTERNET` permission,
/// zero `VpnService` or extra dangerous OS permissions).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileCompanionConfig {
    pub enabled: bool,
    pub bind_loopback: SocketAddr,
    pub requires_vpn_permission: bool,
    pub required_mobile_permissions: Vec<String>,
}

impl Default for MobileCompanionConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            bind_loopback: SocketAddr::from(([127, 0, 0, 1], 0)),
            requires_vpn_permission: false,
            required_mobile_permissions: vec!["android.permission.INTERNET".to_string()],
        }
    }
}

impl MobileCompanionConfig {
    /// Validate that the mobile companion listener strictly binds loopback (L-007).
    pub fn validate(&self) -> Result<(), Error> {
        if !self.bind_loopback.ip().is_loopback() {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                "mobile companion proxy must bind strictly to loopback",
            ));
        }
        Ok(())
    }
}
