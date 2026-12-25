//! Real UDP LAN Nearby Device Discovery (`239.255.70.76:41642` + broadcast fallback).
//!
//! Exposes ONLY device name, OS type, public key / short fingerprint, and listen port via
//! ChaCha20-Poly1305 authenticated compact beacons, with automatic self-filtering and
//! deterministic 6-digit SAS (`NNN NNN`) pairing verification.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio::task::JoinHandle;

pub use crate::nearby_wire::{
    LocalNearbyIdentity, MAX_NEARBY_BEACON_BYTES, NEARBY_BEACON_MAGIC, NearbyError,
    current_nearby_os_type, derive_sas_code, derive_sas_code_hex, seal_nearby_beacon,
};
use crate::nearby_wire::{now_unix_ms, open_nearby_beacon};

/// Private admin-scoped IPv4 multicast group (`239.255.70.76` = `'F','L'`) for LAN nearby discovery.
pub const NEARBY_MULTICAST_GROUP_V4: Ipv4Addr = Ipv4Addr::new(239, 255, 70, 76);
/// Default LAN nearby discovery UDP port.
pub const NEARBY_DISCOVERY_UDP_PORT: u16 = 41642;
/// Maximum tracked LAN nearby peers in memory.
pub const MAX_NEARBY_DEVICES: usize = 64;
/// Default peer TTL (45 seconds).
pub const DEFAULT_NEARBY_TTL_MS: u64 = 45_000;

/// Verified nearby LAN peer returned by `mesh.nearby_discover`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredNearbyDevice {
    pub node_id: String,
    pub device_name: String,
    pub os_type: String,
    pub pubkey_hex: String,
    pub pubkey_fingerprint: String,
    pub source_ip: IpAddr,
    pub listen_port: u16,
    pub trusted: bool,
    pub discovery_source: String,
    pub sas_code: String,
    pub last_seen_unix_ms: u64,
}

struct StoredNearbyEntry {
    ident: LocalNearbyIdentity,
    source_ip: IpAddr,
    discovery_source: &'static str,
    last_seen_unix_ms: u64,
}

/// Real UDP LAN nearby discovery service (multicast `239.255.70.76:41642` + broadcast fallback).
pub struct NearbyDiscoveryService {
    pub local_udp_addr: SocketAddr,
    identity: Arc<Mutex<LocalNearbyIdentity>>,
    registry: Arc<Mutex<Vec<StoredNearbyEntry>>>,
    socket: Arc<UdpSocket>,
    join: JoinHandle<()>,
}

impl std::fmt::Debug for NearbyDiscoveryService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NearbyDiscoveryService")
    }
}

impl NearbyDiscoveryService {
    /// Start UDP LAN nearby discovery on `bind_addr`, joining `multicast_group` when provided.
    pub async fn start(
        bind_addr: SocketAddr,
        multicast_group: Option<Ipv4Addr>,
        mut local_identity: LocalNearbyIdentity,
    ) -> Result<Self, NearbyError> {
        let socket = UdpSocket::bind(bind_addr)
            .await
            .map_err(|e| NearbyError::Io(e.to_string()))?;
        let _ = socket.set_broadcast(true);
        if let Some(group) = multicast_group {
            let _ = socket.join_multicast_v4(group, Ipv4Addr::UNSPECIFIED);
            let _ = socket.set_multicast_loop_v4(true);
        }
        let local_udp_addr = socket
            .local_addr()
            .map_err(|e| NearbyError::Io(e.to_string()))?;
        if local_identity.listen_port == 0 {
            local_identity.listen_port = local_udp_addr.port();
        }
        let socket = Arc::new(socket);
        let identity = Arc::new(Mutex::new(local_identity));
        let registry: Arc<Mutex<Vec<StoredNearbyEntry>>> = Arc::new(Mutex::new(Vec::new()));

        let rx_sock = Arc::clone(&socket);
        let rx_ident = Arc::clone(&identity);
        let rx_reg = Arc::clone(&registry);
        let join = flx_core::spawn_boxed(async move {
            let mut buf = [0u8; MAX_NEARBY_BEACON_BYTES + 32];
            while let Ok((n, peer_addr)) = rx_sock.recv_from(&mut buf).await {
                let Ok(beacon) = open_nearby_beacon(&buf[..n]) else {
                    continue;
                };
                let Some(me) = rx_ident.lock().ok().map(|g| g.clone()) else {
                    continue;
                };
                if beacon.ident.node_id == me.node_id
                    || beacon.ident.pubkey_fingerprint == me.pubkey_fingerprint
                    || beacon.ident.pubkey_hex == me.pubkey_hex
                {
                    continue;
                }
                let now = now_unix_ms();
                let source_kind = if peer_addr.ip().is_loopback() {
                    "lan_local"
                } else {
                    "lan_multicast"
                };
                if let Ok(mut reg) = rx_reg.lock() {
                    reg.retain(|v| {
                        now.saturating_sub(v.last_seen_unix_ms) <= DEFAULT_NEARBY_TTL_MS
                    });
                    let entry = StoredNearbyEntry {
                        ident: beacon.ident,
                        source_ip: peer_addr.ip(),
                        discovery_source: source_kind,
                        last_seen_unix_ms: now,
                    };
                    if let Some(pos) = reg
                        .iter()
                        .position(|v| v.ident.node_id == entry.ident.node_id)
                    {
                        reg[pos] = entry;
                    } else if reg.len() < MAX_NEARBY_DEVICES {
                        reg.push(entry);
                    }
                }
                if beacon.reply_wanted
                    && let Ok(reply) = seal_nearby_beacon(&me, false)
                {
                    let _ = rx_sock.send_to(&reply, peer_addr).await;
                }
            }
        });

        Ok(Self {
            local_udp_addr,
            identity,
            registry,
            socket,
            join,
        })
    }

    /// Update the local advertised device name (e.g. after user renames self device).
    pub fn update_device_name(&self, name: &str) {
        let trimmed = name.trim();
        if !trimmed.is_empty()
            && let Ok(mut guard) = self.identity.lock()
        {
            guard.device_name = trimmed.chars().take(48).collect();
        }
    }

    /// Trigger an active LAN discovery scan (multicast + broadcast fallback + explicit targets)
    /// and return all live nearby devices with `trusted` status and deterministic 6-digit SAS.
    pub async fn discover_once(
        &self,
        scan_window: Duration,
        extra_targets: &[SocketAddr],
        trusted_keys: &[String],
    ) -> Result<Vec<DiscoveredNearbyDevice>, NearbyError> {
        let me = self
            .identity
            .lock()
            .map(|g| g.clone())
            .map_err(|_| NearbyError::Io("lock".into()))?;
        let probe = seal_nearby_beacon(&me, true)?;
        let mcast = SocketAddr::new(
            IpAddr::V4(NEARBY_MULTICAST_GROUP_V4),
            NEARBY_DISCOVERY_UDP_PORT,
        );
        let bcast = SocketAddr::new(IpAddr::V4(Ipv4Addr::BROADCAST), NEARBY_DISCOVERY_UDP_PORT);
        let _ = self.socket.send_to(&probe, mcast).await;
        let _ = self.socket.send_to(&probe, bcast).await;
        for &target in extra_targets {
            if target != self.local_udp_addr {
                let _ = self.socket.send_to(&probe, target).await;
            }
        }
        if !scan_window.is_zero() {
            tokio::time::sleep(scan_window).await;
        }
        Ok(self.snapshot_devices(&me.pubkey_hex, trusted_keys))
    }

    /// Snapshot currently cached live nearby devices without waiting.
    pub fn snapshot_devices(
        &self,
        local_pubkey_hex: &str,
        trusted_keys: &[String],
    ) -> Vec<DiscoveredNearbyDevice> {
        let now = now_unix_ms();
        let mut out = Vec::new();
        if let Ok(mut reg) = self.registry.lock() {
            reg.retain(|v| now.saturating_sub(v.last_seen_unix_ms) <= DEFAULT_NEARBY_TTL_MS);
            for e in reg.iter() {
                let id = &e.ident;
                let trusted = trusted_keys.iter().any(|k| {
                    k == &id.node_id
                        || k == &id.pubkey_fingerprint
                        || k.strip_prefix("flx://peer/") == Some(id.pubkey_hex.as_str())
                });
                let sas_code = derive_sas_code_hex(local_pubkey_hex, &id.pubkey_hex)
                    .unwrap_or_else(|_| "000 000".to_string());
                out.push(DiscoveredNearbyDevice {
                    node_id: id.node_id.clone(),
                    device_name: id.device_name.clone(),
                    os_type: id.os_type.clone(),
                    pubkey_hex: id.pubkey_hex.clone(),
                    pubkey_fingerprint: id.pubkey_fingerprint.clone(),
                    source_ip: e.source_ip,
                    listen_port: id.listen_port,
                    trusted,
                    discovery_source: e.discovery_source.to_string(),
                    sas_code,
                    last_seen_unix_ms: e.last_seen_unix_ms,
                });
            }
        }
        out.sort_by(|a, b| {
            b.trusted
                .cmp(&a.trusted)
                .then_with(|| b.last_seen_unix_ms.cmp(&a.last_seen_unix_ms))
                .then_with(|| a.device_name.cmp(&b.device_name))
        });
        out
    }

    pub async fn shutdown(self) {
        self.join.abort();
        let _ = self.join.await;
    }
}
