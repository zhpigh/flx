//! Peer-Assisted Auto-Relay: when a trust circle contains a publicly reachable or
//! Cone-NAT node, that trusted node automatically forwards end-to-end encrypted
//! ciphertext frames for dual-Symmetric NAT peers without ever holding decryption keys.

use std::collections::{BTreeSet, HashMap};
use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use serde::{Deserialize, Serialize};
use tokio::net::UdpSocket;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::nat_traversal::DetailedNatType;

/// Wire magic for an E2EE peer-assisted relayed data frame (`FLXPR1`).
pub const PEER_RELAY_MAGIC: [u8; 6] = *b"FLXPR1";
/// Wire magic for peer registration with a helper node (`FLXPRR`).
pub const PEER_RELAY_REG_MAGIC: [u8; 6] = *b"FLXPRR";
/// Wire magic for helper registration acknowledgement (`FLXPRA`).
pub const PEER_RELAY_ACK_MAGIC: [u8; 6] = *b"FLXPRA";
/// Maximum ciphertext payload bytes inside a single UDP peer-assisted relay envelope.
pub const MAX_PEER_RELAY_PAYLOAD: usize = 1350;

/// Trust-circle candidate node evaluated for peer-assisted auto-relay eligibility.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerRelayCandidate {
    pub peer_id: String,
    pub endpoint: SocketAddr,
    pub nat_type: DetailedNatType,
    pub rtt_ms: u32,
    pub trusted: bool,
    pub connected: bool,
    pub relay_opt_in: bool,
}

/// Select the best eligible trust-circle helper node for dual-Symmetric NAT peers.
///
/// Only trusted, connected, opt-in nodes with `OpenInternet`, `FullCone`, or `RestrictedCone`
/// NAT are eligible. Prefers `OpenInternet > FullCone > RestrictedCone`, then lowest RTT.
pub fn select_peer_relay_helper(candidates: &[PeerRelayCandidate]) -> Option<PeerRelayCandidate> {
    candidates
        .iter()
        .filter(|c| {
            c.trusted && c.connected && c.relay_opt_in && c.nat_type.can_assist_peer_relay()
        })
        .min_by_key(|c| {
            let tier = match c.nat_type {
                DetailedNatType::OpenInternet => 0u8,
                DetailedNatType::FullCone => 1u8,
                DetailedNatType::RestrictedCone => 2u8,
                _ => 9u8,
            };
            (tier, c.rtt_ms, c.peer_id.as_str())
        })
        .cloned()
}

/// End-to-end encrypted UDP envelope forwarded opaquely by a helper peer.
///
/// The helper node only inspects `(magic, src_tag, dst_tag)` to route the packet;
/// `ciphertext` is authenticated and encrypted end-to-end between the two peers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerRelayEnvelope {
    pub src_tag: [u8; 8],
    pub dst_tag: [u8; 8],
    pub nonce: [u8; 12],
    pub ciphertext: Vec<u8>,
}

impl PeerRelayEnvelope {
    /// Seal plaintext with pairwise `e2ee_key` (ChaCha20-Poly1305) bound to `(magic, src_tag, dst_tag)`.
    pub fn seal_e2ee(
        src_tag: [u8; 8],
        dst_tag: [u8; 8],
        e2ee_key: &[u8; 32],
        nonce: [u8; 12],
        plaintext: &[u8],
    ) -> Result<Self, Error> {
        if src_tag == dst_tag {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "cannot relay to self tag",
            ));
        }
        if plaintext.len() + 16 > MAX_PEER_RELAY_PAYLOAD {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "peer relay plaintext exceeds MTU budget",
            ));
        }
        let aad = build_aad(src_tag, dst_tag);
        let ub = UnboundKey::new(&CHACHA20_POLY1305, e2ee_key)
            .map_err(|_| Error::other("invalid e2ee key"))?;
        let key = LessSafeKey::new(ub);
        let mut ct = plaintext.to_vec();
        key.seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(&aad),
            &mut ct,
        )
        .map_err(|_| Error::other("e2ee seal failed"))?;
        Ok(Self {
            src_tag,
            dst_tag,
            nonce,
            ciphertext: ct,
        })
    }

    /// Open and authenticate an E2EE envelope at the destination peer.
    pub fn open_e2ee(
        &self,
        expected_dst_tag: [u8; 8],
        e2ee_key: &[u8; 32],
    ) -> Result<Vec<u8>, Error> {
        if self.dst_tag != expected_dst_tag {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                "peer relay recipient mismatch",
            ));
        }
        if self.src_tag == self.dst_tag {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                "peer relay reflection rejected",
            ));
        }
        let aad = build_aad(self.src_tag, self.dst_tag);
        let ub = UnboundKey::new(&CHACHA20_POLY1305, e2ee_key)
            .map_err(|_| Error::other("invalid e2ee key"))?;
        let key = LessSafeKey::new(ub);
        let mut ct = self.ciphertext.clone();
        let plain = key
            .open_in_place(
                Nonce::assume_unique_for_key(self.nonce),
                Aad::from(&aad),
                &mut ct,
            )
            .map_err(|_| Error::new(ErrorKind::PermissionDenied, "peer relay AEAD auth failed"))?;
        Ok(plain.to_vec())
    }

    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        if self.ciphertext.len() > MAX_PEER_RELAY_PAYLOAD {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "peer relay ciphertext too large",
            ));
        }
        let mut out = Vec::with_capacity(36 + self.ciphertext.len());
        out.extend_from_slice(&PEER_RELAY_MAGIC);
        out.extend_from_slice(&self.src_tag);
        out.extend_from_slice(&self.dst_tag);
        out.extend_from_slice(&self.nonce);
        out.extend_from_slice(&(self.ciphertext.len() as u16).to_be_bytes());
        out.extend_from_slice(&self.ciphertext);
        Ok(out)
    }

    pub fn decode(buf: &[u8]) -> Result<Self, Error> {
        if buf.len() < 36 || buf[0..6] != PEER_RELAY_MAGIC {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "invalid peer relay envelope header",
            ));
        }
        let ct_len = u16::from_be_bytes([buf[34], buf[35]]) as usize;
        if ct_len > MAX_PEER_RELAY_PAYLOAD || 36 + ct_len != buf.len() {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "invalid peer relay ciphertext length",
            ));
        }
        let mut src_tag = [0u8; 8];
        let mut dst_tag = [0u8; 8];
        let mut nonce = [0u8; 12];
        src_tag.copy_from_slice(&buf[6..14]);
        dst_tag.copy_from_slice(&buf[14..22]);
        nonce.copy_from_slice(&buf[22..34]);
        Ok(Self {
            src_tag,
            dst_tag,
            nonce,
            ciphertext: buf[36..].to_vec(),
        })
    }
}

/// Encode a 14-byte peer registration datagram for a `PeerAssistedRelayNode`.
pub fn encode_peer_relay_register(peer_tag: [u8; 8]) -> [u8; 14] {
    let mut out = [0u8; 14];
    out[0..6].copy_from_slice(&PEER_RELAY_REG_MAGIC);
    out[6..14].copy_from_slice(&peer_tag);
    out
}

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
    /// Start a live peer-assisted UDP relay restricted to `allowed_tags` (fail-closed)
    /// and cleanly terminated when `shutdown_rx` signals `true`.
    pub async fn start(
        config: PeerRelayConfig,
        allowed_tags: BTreeSet<[u8; 8]>,
        mut shutdown_rx: watch::Receiver<bool>,
    ) -> Result<Self, Error> {
        let sock = UdpSocket::bind(config.listen_addr).await?;
        let listen_addr = sock.local_addr()?;
        let state = Arc::new(Mutex::new(PeerRelayState::default()));
        let state_bg = Arc::clone(&state);

        let task = tokio::spawn(async move {
            let mut endpoints: HashMap<[u8; 8], SocketAddr> = HashMap::new();
            let mut rates: HashMap<[u8; 8], (Instant, u32)> = HashMap::new();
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
                        if n == 14 && pkt[0..6] == PEER_RELAY_REG_MAGIC {
                            let tag = copy_tag(&pkt[6..14]);
                            if !allowed_tags.contains(&tag) {
                                state_bg.lock().unwrap_or_else(|e| e.into_inner()).stats.dropped_untrusted += 1;
                                continue;
                            }
                            endpoints.insert(tag, src_addr);
                            state_bg.lock().unwrap_or_else(|e| e.into_inner()).stats.active_peers = endpoints.len();
                            let mut ack = [0u8; 14];
                            ack[0..6].copy_from_slice(&PEER_RELAY_ACK_MAGIC);
                            ack[6..14].copy_from_slice(&tag);
                            let _ = sock.send_to(&ack, src_addr).await;
                            continue;
                        }
                        if n < 36 || pkt[0..6] != PEER_RELAY_MAGIC {
                            continue;
                        }
                        let src_tag = copy_tag(&pkt[6..14]);
                        let dst_tag = copy_tag(&pkt[14..22]);
                        if !allowed_tags.contains(&src_tag) || !allowed_tags.contains(&dst_tag) {
                            state_bg.lock().unwrap_or_else(|e| e.into_inner()).stats.dropped_untrusted += 1;
                            continue;
                        }
                        endpoints.insert(src_tag, src_addr);
                        let now = Instant::now();
                        let entry = rates.entry(src_tag).or_insert((now, 0));
                        if now.duration_since(entry.0) >= Duration::from_secs(1) {
                            *entry = (now, 0);
                        }
                        if entry.1 >= config.max_packets_per_sec_per_peer {
                            state_bg.lock().unwrap_or_else(|e| e.into_inner()).stats.dropped_rate_limited += 1;
                            continue;
                        }
                        entry.1 += 1;

                        let Some(&dst_addr) = endpoints.get(&dst_tag) else {
                            let mut g = state_bg.lock().unwrap_or_else(|e| e.into_inner());
                            g.stats.active_peers = endpoints.len();
                            g.stats.dropped_unknown_dst += 1;
                            continue;
                        };
                        // Opaque ciphertext forwarding: relay never decrypts or modifies bytes.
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

fn build_aad(src_tag: [u8; 8], dst_tag: [u8; 8]) -> [u8; 22] {
    let mut aad = [0u8; 22];
    aad[0..6].copy_from_slice(&PEER_RELAY_MAGIC);
    aad[6..14].copy_from_slice(&src_tag);
    aad[14..22].copy_from_slice(&dst_tag);
    aad
}

fn copy_tag(slice: &[u8]) -> [u8; 8] {
    let mut out = [0u8; 8];
    out.copy_from_slice(&slice[..8]);
    out
}
