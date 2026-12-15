//! Dynamic Port-0 LAN Discovery (`sovereign.transfer.v1`):
//! - Binds transfer listeners strictly to OS-assigned port `0` (eliminates LocalSend `53317` collisions).
//! - Announces online peers and dynamic ports via bounded UDP multicast datagrams (`<= 512` bytes).
//! - Enforces RSI #06 zero-trust `UntrustedLanAnnounceDto` deserialization and L-014 per-IP/global caps.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tokio::net::{TcpListener, UdpSocket};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::transfer::contract::{SOVEREIGN_TRANSFER_SCHEMA_V1, TransferCarrier};
use crate::transfer::error::TransferError;
use crate::transfer::path_guard::is_forbidden_bidi_or_format;

/// Private admin-scoped IPv4 multicast group (RFC 2365) for LAN peer announcements.
pub const DEFAULT_MULTICAST_GROUP_V4: Ipv4Addr = Ipv4Addr::new(239, 255, 76, 88);
/// Default LAN discovery UDP port (distinct from LocalSend's `53317`; transfer data always uses port `0`).
pub const DEFAULT_DISCOVERY_UDP_PORT: u16 = 53319;
pub const MAX_ANNOUNCE_DATAGRAM_BYTES: usize = 512;
pub const MAX_DISCOVERED_PEERS: usize = 128;
pub const MAX_PEERS_PER_IP: usize = 4;
pub const DEFAULT_PEER_TTL_MS: u64 = 30_000;
const ANNOUNCE_MAGIC: &[u8] = b"FLXD1\n";

/// Verified-schema LAN discovery entry (`Serialize`-only per RSI #06; `pubkey_verified` starts `false`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiscoveredLanPeer {
    pub node_id: String,
    pub device_name: String,
    pub pubkey_fingerprint: String,
    pub source_ip: IpAddr,
    pub transfer_port: u16,
    pub carriers: Vec<TransferCarrier>,
    pub pubkey_verified: bool,
    pub last_seen_unix_ms: u64,
}

/// Outbound LAN announcement payload emitted by the local node.
#[derive(Debug, Clone, Serialize)]
pub struct LanAnnounceFrame {
    pub schema_version: String,
    pub node_id: String,
    pub device_name: String,
    pub pubkey_fingerprint: String,
    pub transfer_port: u16,
    pub carriers: Vec<TransferCarrier>,
    pub announced_at_unix_ms: u64,
}

/// Untrusted UDP datagram ingress DTO (RSI #06).
#[derive(Debug, Deserialize)]
struct UntrustedLanAnnounceDto {
    schema_version: String,
    node_id: String,
    device_name: String,
    pubkey_fingerprint: String,
    transfer_port: u16,
    #[serde(default)]
    carriers: Vec<String>,
    #[serde(default)]
    pubkey_verified: Option<bool>,
}

/// Bounded per-IP and global LAN peer registry (L-014).
#[derive(Debug, Default)]
pub struct LanPeerRegistry {
    peers: HashMap<String, DiscoveredLanPeer>,
    per_ip_counts: HashMap<IpAddr, usize>,
    ttl_ms: u64,
}

impl LanPeerRegistry {
    pub fn new(ttl_ms: u64) -> Self {
        Self {
            peers: HashMap::new(),
            per_ip_counts: HashMap::new(),
            ttl_ms: ttl_ms.max(1_000),
        }
    }

    /// Parse and validate an untrusted UDP discovery datagram and insert it under per-IP/global caps.
    pub fn ingest_datagram(
        &mut self,
        datagram: &[u8],
        source_ip: IpAddr,
        now_unix_ms: u64,
    ) -> Result<DiscoveredLanPeer, TransferError> {
        self.evict_expired(now_unix_ms);
        if datagram.len() > MAX_ANNOUNCE_DATAGRAM_BYTES || !datagram.starts_with(ANNOUNCE_MAGIC) {
            return Err(TransferError::Protocol(
                "invalid or oversized LAN discovery datagram".to_string(),
            ));
        }
        let dto: UntrustedLanAnnounceDto =
            serde_json::from_slice(&datagram[ANNOUNCE_MAGIC.len()..])
                .map_err(|e| TransferError::Protocol(format!("malformed announce json: {e}")))?;

        if dto.schema_version != SOVEREIGN_TRANSFER_SCHEMA_V1 {
            return Err(TransferError::InvalidSchema(dto.schema_version));
        }
        if dto.pubkey_verified == Some(true) {
            return Err(TransferError::UntrustedCaller(
                "LAN announce cannot self-assert pubkey_verified=true".to_string(),
            ));
        }
        if dto.transfer_port == 0 {
            return Err(TransferError::Protocol(
                "announced transfer_port must be non-zero".to_string(),
            ));
        }
        validate_announce_label(&dto.node_id, 96)?;
        validate_announce_label(&dto.device_name, 64)?;
        validate_announce_label(&dto.pubkey_fingerprint, 128)?;

        let mut carriers = Vec::with_capacity(dto.carriers.len().min(5));
        for raw in dto.carriers.iter().take(5) {
            carriers.push(TransferCarrier::parse(raw)?);
        }
        if carriers.is_empty() {
            carriers.push(TransferCarrier::LanWifi);
        }

        let is_new = !self.peers.contains_key(&dto.node_id);
        if is_new {
            if self.peers.len() >= MAX_DISCOVERED_PEERS {
                return Err(TransferError::BudgetExceeded(
                    "LAN discovered peers global cap reached".to_string(),
                ));
            }
            let ip_count = self.per_ip_counts.get(&source_ip).copied().unwrap_or(0);
            if ip_count >= MAX_PEERS_PER_IP {
                return Err(TransferError::BudgetExceeded(
                    "LAN discovered peers per-IP cap reached".to_string(),
                ));
            }
        } else if let Some(prev) = self.peers.get(&dto.node_id)
            && prev.source_ip != source_ip
        {
            let prev_ip = prev.source_ip;
            let new_ip_count = self.per_ip_counts.get(&source_ip).copied().unwrap_or(0);
            if new_ip_count >= MAX_PEERS_PER_IP {
                return Err(TransferError::BudgetExceeded(
                    "LAN discovered peers per-IP cap reached".to_string(),
                ));
            }
            if let Some(c) = self.per_ip_counts.get_mut(&prev_ip) {
                *c = c.saturating_sub(1);
                if *c == 0 {
                    self.per_ip_counts.remove(&prev_ip);
                }
            }
            *self.per_ip_counts.entry(source_ip).or_insert(0) += 1;
        }

        if is_new {
            *self.per_ip_counts.entry(source_ip).or_insert(0) += 1;
        }

        let peer = DiscoveredLanPeer {
            node_id: dto.node_id.clone(),
            device_name: dto.device_name,
            pubkey_fingerprint: dto.pubkey_fingerprint,
            source_ip,
            transfer_port: dto.transfer_port,
            carriers,
            pubkey_verified: false,
            last_seen_unix_ms: now_unix_ms,
        };
        self.peers.insert(dto.node_id, peer.clone());
        Ok(peer)
    }

    pub fn evict_expired(&mut self, now_unix_ms: u64) {
        let ttl = self.ttl_ms;
        let expired: Vec<(String, IpAddr)> = self
            .peers
            .iter()
            .filter(|(_, p)| now_unix_ms.saturating_sub(p.last_seen_unix_ms) > ttl)
            .map(|(k, p)| (k.clone(), p.source_ip))
            .collect();
        for (id, ip) in expired {
            self.peers.remove(&id);
            if let Some(c) = self.per_ip_counts.get_mut(&ip) {
                *c = c.saturating_sub(1);
                if *c == 0 {
                    self.per_ip_counts.remove(&ip);
                }
            }
        }
    }

    pub fn list(&self) -> Vec<DiscoveredLanPeer> {
        let mut out: Vec<_> = self.peers.values().cloned().collect();
        out.sort_by(|a, b| a.node_id.cmp(&b.node_id));
        out
    }

    pub fn len(&self) -> usize {
        self.peers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.peers.is_empty()
    }
}

/// Bind a transfer TCP listener strictly on dynamic OS port `0` (zero `53317` port conflict).
pub async fn bind_dynamic_transfer_port(bind_ip: IpAddr) -> std::io::Result<(TcpListener, u16)> {
    let listener = TcpListener::bind(SocketAddr::new(bind_ip, 0)).await?;
    let port = listener.local_addr()?.port();
    Ok((listener, port))
}

/// Encode a `LanAnnounceFrame` into a bounded `FLXD1\n{...}` UDP payload.
pub fn encode_announce_datagram(frame: &LanAnnounceFrame) -> Result<Vec<u8>, TransferError> {
    let json = serde_json::to_vec(frame).map_err(|e| TransferError::Protocol(e.to_string()))?;
    let mut out = Vec::with_capacity(ANNOUNCE_MAGIC.len() + json.len());
    out.extend_from_slice(ANNOUNCE_MAGIC);
    out.extend_from_slice(&json);
    if out.len() > MAX_ANNOUNCE_DATAGRAM_BYTES {
        return Err(TransferError::BudgetExceeded(
            "LAN announce datagram exceeds 512 bytes".to_string(),
        ));
    }
    Ok(out)
}

/// Live UDP discovery service supporting multicast (LAN) and unicast/loopback (deterministic tests).
#[derive(Debug)]
pub struct LanDiscoveryService {
    pub local_udp_addr: SocketAddr,
    pub transfer_port: u16,
    registry: Arc<Mutex<LanPeerRegistry>>,
    socket: Arc<UdpSocket>,
    shutdown_tx: Option<oneshot::Sender<()>>,
    join: JoinHandle<()>,
}

impl LanDiscoveryService {
    /// Start UDP discovery bound to `bind_addr` (optionally joining IPv4 multicast `multicast_group`).
    pub async fn start(
        bind_addr: SocketAddr,
        multicast_group: Option<Ipv4Addr>,
        transfer_port: u16,
    ) -> Result<Self, TransferError> {
        if transfer_port == 0 {
            return Err(TransferError::Protocol(
                "transfer_port must be an OS-assigned non-zero port".to_string(),
            ));
        }
        let socket = UdpSocket::bind(bind_addr).await?;
        if let Some(group) = multicast_group {
            let _ = socket.join_multicast_v4(group, Ipv4Addr::UNSPECIFIED);
            let _ = socket.set_multicast_loop_v4(true);
        }
        let local_udp_addr = socket.local_addr()?;
        let socket = Arc::new(socket);
        let registry = Arc::new(Mutex::new(LanPeerRegistry::new(DEFAULT_PEER_TTL_MS)));
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel();

        let rx_sock = Arc::clone(&socket);
        let rx_reg = Arc::clone(&registry);
        let join = tokio::spawn(async move {
            let mut buf = [0u8; MAX_ANNOUNCE_DATAGRAM_BYTES + 64];
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => break,
                    recv = rx_sock.recv_from(&mut buf) => {
                        let Ok((n, peer_addr)) = recv else { break };
                        let now = now_unix_ms();
                        if let Ok(mut guard) = rx_reg.lock() {
                            let _ = guard.ingest_datagram(&buf[..n], peer_addr.ip(), now);
                        }
                    }
                }
            }
        });

        Ok(Self {
            local_udp_addr,
            transfer_port,
            registry,
            socket,
            shutdown_tx: Some(shutdown_tx),
            join,
        })
    }

    /// Broadcast or send a single announcement datagram to `target` (multicast or peer UDP addr).
    pub async fn announce_to(
        &self,
        target: SocketAddr,
        node_id: &str,
        device_name: &str,
        pubkey_fingerprint: &str,
    ) -> Result<usize, TransferError> {
        let frame = LanAnnounceFrame {
            schema_version: SOVEREIGN_TRANSFER_SCHEMA_V1.to_string(),
            node_id: node_id.to_string(),
            device_name: device_name.to_string(),
            pubkey_fingerprint: pubkey_fingerprint.to_string(),
            transfer_port: self.transfer_port,
            carriers: vec![TransferCarrier::LanWifi, TransferCarrier::MeshP2p],
            announced_at_unix_ms: now_unix_ms(),
        };
        let payload = encode_announce_datagram(&frame)?;
        let sent = tokio::time::timeout(
            Duration::from_secs(2),
            self.socket.send_to(&payload, target),
        )
        .await
        .map_err(|_| TransferError::Protocol("LAN announce send timeout".to_string()))??;
        Ok(sent)
    }

    pub fn discovered_peers(&self) -> Vec<DiscoveredLanPeer> {
        let now = now_unix_ms();
        if let Ok(mut guard) = self.registry.lock() {
            guard.evict_expired(now);
            guard.list()
        } else {
            Vec::new()
        }
    }

    pub async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        let _ = self.join.await;
    }
}

fn validate_announce_label(s: &str, max_len: usize) -> Result<(), TransferError> {
    if s.is_empty() || s.len() > max_len {
        return Err(TransferError::UnsafePath(
            "announce label length out of bounds".to_string(),
        ));
    }
    if s.chars()
        .any(|c| c.is_control() || is_forbidden_bidi_or_format(c))
    {
        return Err(TransferError::UnsafePath(
            "announce label contains forbidden control or BiDi characters".to_string(),
        ));
    }
    Ok(())
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
