//! Dynamic Port-0 LAN Discovery (`sovereign.transfer.v1`):
//! - Binds transfer listeners strictly to OS-assigned port `0` (eliminates LocalSend `53317` collisions).
//! - Announces online peers and dynamic ports via bounded UDP multicast datagrams (`<= 512` bytes).
//! - Enforces P1-5 pre-eviction fast magic/length rejection, bounded per-IP & global PPS rate limits,
//!   and anti-cross-IP `node_id` hijack protection alongside RSI #06 zero-trust DTO validation.

use flx_core::{JsonObj, VecMap};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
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
pub const MAX_DISCOVERY_PPS_PER_IP: u32 = 16;
pub const MAX_DISCOVERY_PPS_GLOBAL: u32 = 256;
pub const MAX_RATE_TRACKED_IPS: usize = 256;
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

/// Bounded per-IP and global LAN peer registry with PPS rate limiting and anti-hijack guard (P1-5).
#[derive(Debug, Default)]
pub struct LanPeerRegistry {
    peers: VecMap<String, DiscoveredLanPeer>,
    per_ip_counts: VecMap<IpAddr, usize>,
    ttl_ms: u64,
    rate_window_sec: u64,
    global_pkts_in_sec: u32,
    per_ip_pkts_in_sec: VecMap<IpAddr, u32>,
    last_evict_ms: u64,
}

impl LanPeerRegistry {
    pub fn new(ttl_ms: u64) -> Self {
        Self {
            ttl_ms: ttl_ms.max(1_000),
            ..Self::default()
        }
    }

    fn check_rate_limit(
        &mut self,
        source_ip: IpAddr,
        now_unix_ms: u64,
    ) -> Result<(), TransferError> {
        let sec = now_unix_ms / 1_000;
        if sec != self.rate_window_sec {
            self.rate_window_sec = sec;
            self.global_pkts_in_sec = 0;
            self.per_ip_pkts_in_sec.clear();
        }
        if self.global_pkts_in_sec >= MAX_DISCOVERY_PPS_GLOBAL {
            return Err(TransferError::BudgetExceeded(
                "discovery global PPS limit".into(),
            ));
        }
        if let Some(cnt) = self.per_ip_pkts_in_sec.get_mut(&source_ip) {
            if *cnt >= MAX_DISCOVERY_PPS_PER_IP {
                return Err(TransferError::BudgetExceeded(
                    "discovery per-IP PPS limit".into(),
                ));
            }
            *cnt += 1;
        } else {
            if self.per_ip_pkts_in_sec.len() >= MAX_RATE_TRACKED_IPS {
                return Err(TransferError::BudgetExceeded(
                    "discovery rate IP cap".into(),
                ));
            }
            self.per_ip_pkts_in_sec.insert(source_ip, 1);
        }
        self.global_pkts_in_sec += 1;
        Ok(())
    }

    /// Parse and validate an untrusted UDP discovery datagram with pre-eviction fast guards,
    /// per-IP/global PPS rate limiting, and anti-cross-IP `node_id` hijacking protection.
    pub fn ingest_datagram(
        &mut self,
        datagram: &[u8],
        source_ip: IpAddr,
        now_unix_ms: u64,
    ) -> Result<DiscoveredLanPeer, TransferError> {
        // P1-5: Rate limit & reject invalid magic/length BEFORE eviction scan or JSON parse.
        self.check_rate_limit(source_ip, now_unix_ms)?;
        if datagram.len() > MAX_ANNOUNCE_DATAGRAM_BYTES || !datagram.starts_with(ANNOUNCE_MAGIC) {
            return Err(TransferError::Protocol(
                "invalid or oversized LAN discovery datagram".to_string(),
            ));
        }

        let raw_val: serde_json::Value =
            flx_core::parse_json_utf8(&datagram[ANNOUNCE_MAGIC.len()..])
                .map_err(|e| TransferError::Protocol(format!("malformed announce json: {e}")))?;
        let me = |e: flx_core::GuardrailError| TransferError::Protocol(e.to_string());
        let o = JsonObj::from_value(&raw_val, false).map_err(me)?;
        let schema_version = o.req_str("schema_version").map_err(me)?;
        let node_id = o.req_str("node_id").map_err(me)?;
        let device_name = o.req_str("device_name").map_err(me)?;
        let pubkey_fingerprint = o.req_str("pubkey_fingerprint").map_err(me)?;
        let transfer_port = o.req_u16("transfer_port").map_err(me)?;
        let raw_carriers = o.opt_str_vec("carriers").map_err(me)?.unwrap_or_default();
        let pubkey_verified = o.opt_bool("pubkey_verified").map_err(me)?;

        if schema_version != SOVEREIGN_TRANSFER_SCHEMA_V1 {
            return Err(TransferError::InvalidSchema(schema_version));
        }
        if pubkey_verified == Some(true) {
            return Err(TransferError::UntrustedCaller(
                "forged pubkey_verified".into(),
            ));
        }
        if transfer_port == 0 {
            return Err(TransferError::Protocol(
                "transfer_port must be non-zero".into(),
            ));
        }
        validate_announce_label(&node_id, 96)?;
        validate_announce_label(&device_name, 64)?;
        validate_announce_label(&pubkey_fingerprint, 128)?;

        let mut carriers = Vec::with_capacity(raw_carriers.len().min(5));
        for raw in raw_carriers.iter().take(5) {
            carriers.push(TransferCarrier::parse(raw)?);
        }
        if carriers.is_empty() {
            carriers.push(TransferCarrier::LanWifi);
        }

        if now_unix_ms.saturating_sub(self.last_evict_ms) >= 1_000 {
            self.evict_expired(now_unix_ms);
            self.last_evict_ms = now_unix_ms;
        }

        if let Some(prev) = self.peers.get(&node_id) {
            let expired = now_unix_ms.saturating_sub(prev.last_seen_unix_ms) > self.ttl_ms;
            if !expired
                && (prev.source_ip != source_ip || prev.pubkey_fingerprint != pubkey_fingerprint)
            {
                return Err(TransferError::UntrustedCaller(
                    "cross-IP node_id hijack refused".into(),
                ));
            }
            if expired {
                let old_ip = prev.source_ip;
                self.peers.remove(&node_id);
                decrement_ip_count(&mut self.per_ip_counts, old_ip);
            }
        }

        if !self.peers.contains_key(&node_id) {
            if self.peers.len() >= MAX_DISCOVERED_PEERS {
                return Err(TransferError::BudgetExceeded("LAN peers global cap".into()));
            }
            if self.per_ip_counts.get(&source_ip).copied().unwrap_or(0) >= MAX_PEERS_PER_IP {
                return Err(TransferError::BudgetExceeded("LAN peers per-IP cap".into()));
            }
            let next = self.per_ip_counts.get(&source_ip).copied().unwrap_or(0) + 1;
            self.per_ip_counts.insert(source_ip, next);
        }

        let peer = DiscoveredLanPeer {
            node_id: node_id.clone(),
            device_name,
            pubkey_fingerprint,
            source_ip,
            transfer_port,
            carriers,
            pubkey_verified: false,
            last_seen_unix_ms: now_unix_ms,
        };
        self.peers.insert(node_id, peer.clone());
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
            decrement_ip_count(&mut self.per_ip_counts, ip);
        }
    }

    pub fn list(&self) -> Vec<DiscoveredLanPeer> {
        self.peers.values().cloned().collect()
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
    let json =
        flx_core::to_compact_json_vec(frame).map_err(|e| TransferError::Protocol(e.to_string()))?;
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
        let join = flx_core::spawn_boxed(async move {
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

fn decrement_ip_count(map: &mut VecMap<IpAddr, usize>, ip: IpAddr) {
    if let Some(c) = map.get_mut(&ip) {
        *c = c.saturating_sub(1);
        if *c == 0 {
            map.remove(&ip);
        }
    }
}

fn validate_announce_label(s: &str, max_len: usize) -> Result<(), TransferError> {
    if s.is_empty()
        || s.len() > max_len
        || s.chars()
            .any(|c| c.is_control() || is_forbidden_bidi_or_format(c))
    {
        return Err(TransferError::UnsafePath("invalid announce label".into()));
    }
    Ok(())
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
