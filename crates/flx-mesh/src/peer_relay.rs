//! Peer-Assisted Auto-Relay: when a trust circle contains a publicly reachable or
//! Cone-NAT node, that trusted node automatically forwards end-to-end encrypted
//! ciphertext frames for dual-Symmetric NAT peers without ever holding decryption keys.

use std::collections::VecDeque;
use std::io::Error;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flx_core::VecMap;

use serde::{Deserialize, Serialize};
use tokio::net::UdpSocket;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::peer_relay_wire::compute_reg_mac;
pub use crate::peer_relay_wire::{
    MAX_PEER_RELAY_PAYLOAD, PEER_RELAY_ACK_MAGIC, PEER_RELAY_AUTH_REG_LEN, PEER_RELAY_MAGIC,
    PEER_RELAY_REG_MAGIC, PeerRelayCandidate, PeerRelayEnvelope, encode_peer_relay_register,
    select_peer_relay_helper,
};

const REG_RATE_LIMIT_PER_SEC: u32 = 8;
const MAX_REPLAY_NONCES_PER_TAG: usize = 64;

/// Configuration for `PeerAssistedRelayNode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeerRelayConfig {
    pub listen_addr: SocketAddr,
    pub max_packets_per_sec_per_peer: u32,
}

impl Default for PeerRelayConfig {
    fn default() -> Self {
        Self {
            listen_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
            max_packets_per_sec_per_peer: 500,
        }
    }
}

/// Live telemetry counters for `PeerAssistedRelayNode`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerRelayStats {
    pub active_peers: usize,
    pub packets_forwarded: u64,
    pub bytes_forwarded: u64,
    pub dropped_untrusted: u64,
    pub dropped_rate_limited: u64,
    pub dropped_unknown_dst: u64,
}

#[derive(Debug, Default)]
struct PeerRelayState {
    stats: PeerRelayStats,
    last_forwarded_wire: Option<Vec<u8>>,
}

/// Zero-plaintext UDP peer-assisted relay running on a trusted public/Cone-NAT device.
#[derive(Debug)]
pub struct PeerAssistedRelayNode {
    listen_addr: SocketAddr,
    state: Arc<Mutex<PeerRelayState>>,
    task: JoinHandle<()>,
}

impl PeerAssistedRelayNode {
    /// Start a live peer-assisted UDP relay restricted to `allowed_peers` (`tag -> 32B auth key`),
    /// requiring MAC-authenticated registration before updating any peer endpoint.
    pub async fn start(
        config: PeerRelayConfig,
        allowed_peers: impl IntoIterator<Item = ([u8; 8], [u8; 32])>,
        mut shutdown_rx: watch::Receiver<bool>,
    ) -> Result<Self, Error> {
        let allowed_peers: VecMap<[u8; 8], [u8; 32]> = allowed_peers.into_iter().collect();
        let sock = UdpSocket::bind(config.listen_addr).await?;
        let listen_addr = sock.local_addr()?;
        let state = Arc::new(Mutex::new(PeerRelayState::default()));
        let state_bg = Arc::clone(&state);

        let task = flx_core::spawn_boxed(async move {
            let mut endpoints: VecMap<[u8; 8], SocketAddr> = VecMap::new();
            let mut rates: VecMap<[u8; 8], (Instant, u32)> = VecMap::new();
            let mut reg_ip_rates: VecMap<IpAddr, (Instant, u32)> = VecMap::new();
            let mut reg_tag_rates: VecMap<[u8; 8], (Instant, u32)> = VecMap::new();
            let mut seen_nonces: VecMap<[u8; 8], VecDeque<[u8; 12]>> = VecMap::new();
            let mut buf = [0u8; 2048];
            loop {
                if *shutdown_rx.borrow() {
                    break;
                }
                tokio::select! {
                    biased;
                    _ = shutdown_rx.changed() => break,
                    res = sock.recv_from(&mut buf) => {
                        let Ok((n, src_addr)) = res else { break };
                        let pkt = &buf[..n];
                        let now = Instant::now();
                        if n >= 6 && pkt[0..6] == PEER_RELAY_REG_MAGIC {
                            if !consume_rate(&mut reg_ip_rates, src_addr.ip(), now, REG_RATE_LIMIT_PER_SEC) {
                                state_bg.lock().unwrap_or_else(|e| e.into_inner()).stats.dropped_rate_limited += 1;
                                continue;
                            }
                            if n != PEER_RELAY_AUTH_REG_LEN {
                                state_bg.lock().unwrap_or_else(|e| e.into_inner()).stats.dropped_untrusted += 1;
                                continue;
                            }
                            let tag = copy_tag(&pkt[6..14]);
                            if !consume_rate(&mut reg_tag_rates, tag, now, REG_RATE_LIMIT_PER_SEC) {
                                state_bg.lock().unwrap_or_else(|e| e.into_inner()).stats.dropped_rate_limited += 1;
                                continue;
                            }
                            let Some(auth_key) = allowed_peers.get(&tag) else {
                                state_bg.lock().unwrap_or_else(|e| e.into_inner()).stats.dropped_untrusted += 1;
                                continue;
                            };
                            let mut reg_nonce = [0u8; 12];
                            reg_nonce.copy_from_slice(&pkt[14..26]);
                            let expected = compute_reg_mac(auth_key, tag, reg_nonce);
                            let mut actual = [0u8; 32];
                            actual.copy_from_slice(&pkt[26..58]);
                            if blake3::Hash::from(expected) != blake3::Hash::from(actual) {
                                state_bg.lock().unwrap_or_else(|e| e.into_inner()).stats.dropped_untrusted += 1;
                                continue;
                            }
                            if !seen_nonces.contains_key(&tag) {
                                seen_nonces.insert(tag, VecDeque::new());
                            }
                            let hist = seen_nonces.get_mut(&tag).expect("inserted above");
                            if hist.contains(&reg_nonce) {
                                state_bg.lock().unwrap_or_else(|e| e.into_inner()).stats.dropped_untrusted += 1;
                                continue;
                            }
                            if hist.len() >= MAX_REPLAY_NONCES_PER_TAG {
                                hist.pop_front();
                            }
                            hist.push_back(reg_nonce);
                            endpoints.insert(tag, src_addr);
                            state_bg.lock().unwrap_or_else(|e| e.into_inner()).stats.active_peers = endpoints.len();
                            let mut ack = [0u8; 14];
                            ack[0..6].copy_from_slice(&PEER_RELAY_ACK_MAGIC);
                            ack[6..14].copy_from_slice(&tag);
                            let _ = sock.send_to(&ack, src_addr).await;
                            continue;
                        }
                        let Ok(env) = PeerRelayEnvelope::decode(pkt) else {
                            continue;
                        };
                        if env.src_tag == env.dst_tag
                            || !allowed_peers.contains_key(&env.src_tag)
                            || !allowed_peers.contains_key(&env.dst_tag)
                            || endpoints.get(&env.src_tag) != Some(&src_addr)
                        {
                            state_bg.lock().unwrap_or_else(|e| e.into_inner()).stats.dropped_untrusted += 1;
                            continue;
                        }
                        if !consume_rate(&mut rates, env.src_tag, now, config.max_packets_per_sec_per_peer) {
                            state_bg.lock().unwrap_or_else(|e| e.into_inner()).stats.dropped_rate_limited += 1;
                            continue;
                        }
                        let Some(&dst_addr) = endpoints.get(&env.dst_tag) else {
                            let mut g = state_bg.lock().unwrap_or_else(|e| e.into_inner());
                            g.stats.active_peers = endpoints.len();
                            g.stats.dropped_unknown_dst += 1;
                            continue;
                        };
                        if sock.send_to(pkt, dst_addr).await.is_ok() {
                            let mut g = state_bg.lock().unwrap_or_else(|e| e.into_inner());
                            g.stats.active_peers = endpoints.len();
                            g.stats.packets_forwarded += 1;
                            g.stats.bytes_forwarded += pkt.len() as u64;
                            g.last_forwarded_wire = Some(pkt.to_vec());
                        }
                    }
                }
            }
        });

        Ok(Self {
            listen_addr,
            state,
            task,
        })
    }

    pub fn listen_addr(&self) -> SocketAddr {
        self.listen_addr
    }

    pub fn stats(&self) -> PeerRelayStats {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).stats
    }

    /// Snapshot of the exact raw wire bytes last forwarded (ciphertext only, zero plaintext).
    pub fn last_forwarded_wire(&self) -> Option<Vec<u8>> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .last_forwarded_wire
            .clone()
    }

    /// Wait for the helper relay loop to exit cleanly after signaling `shutdown_rx`.
    pub async fn join(self) -> Result<(), Error> {
        self.task
            .await
            .map_err(|e| Error::other(format!("peer relay task join failed: {e}")))
    }
}

fn consume_rate<K: Ord>(
    table: &mut VecMap<K, (Instant, u32)>,
    key: K,
    now: Instant,
    limit: u32,
) -> bool {
    if let Some(entry) = table.get_mut(&key) {
        if now.duration_since(entry.0) >= Duration::from_secs(1) {
            *entry = (now, 0);
        }
        if entry.1 >= limit {
            return false;
        }
        entry.1 += 1;
        true
    } else if limit == 0 {
        false
    } else {
        table.insert(key, (now, 1));
        true
    }
}

fn copy_tag(slice: &[u8]) -> [u8; 8] {
    let mut out = [0u8; 8];
    out.copy_from_slice(&slice[..8]);
    out
}
