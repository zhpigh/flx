//! Ultra-lightweight stateless DERP-equivalent TCP relay engine (`MeshRelayServer` + `DerpRelayClient`).
//!
//! Features:
//! - Zero-plaintext forwarding (server never possesses E2EE keys)
//! - Per-IP connection quota & global peer capacity enforcement
//! - Per-peer packet/byte rate limiting with `QuotaExceeded` feedback
//! - Automatic idle peer timeout reaping
//! - Deadlock-free graceful shutdown via `tokio::sync::watch::Receiver<bool>`

use std::collections::HashMap;
use std::io::{Error, ErrorKind};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;

use crate::derp_client::{authenticate_derp_peer, read_derp_frame, send_reject_ack, write_loop};
use crate::derp_state::{DerpFrame, MeshRelayServerConfig, MeshRelayServerStats, PeerRateLimiter};

struct PeerSlot {
    conn_id: u64,
    signer_pubkey: [u8; 32],
    tx: mpsc::Sender<Vec<u8>>,
    peer_stop: watch::Sender<bool>,
}

#[derive(Default)]
struct ServerInner {
    peers: HashMap<[u8; 32], PeerSlot>,
    conns_per_ip: HashMap<IpAddr, usize>,
    next_conn_id: u64,
    stats: MeshRelayServerStats,
    last_forwarded_ciphertext: Option<Vec<u8>>,
}

struct ServerShared {
    cfg: MeshRelayServerConfig,
    inner: Mutex<ServerInner>,
}

impl ServerShared {
    fn lock(&self) -> std::sync::MutexGuard<'_, ServerInner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn admit_ip(&self, ip: IpAddr) -> bool {
        let mut g = self.lock();
        let count = g.conns_per_ip.get(&ip).copied().unwrap_or(0);
        if count >= self.cfg.max_conns_per_ip {
            g.stats.rejected_conn_quota += 1;
            return false;
        }
        g.conns_per_ip.insert(ip, count + 1);
        g.stats.total_connections += 1;
        true
    }

    fn release_ip(&self, ip: IpAddr) {
        let mut g = self.lock();
        if let Some(cnt) = g.conns_per_ip.get_mut(&ip) {
            if *cnt <= 1 {
                g.conns_per_ip.remove(&ip);
            } else {
                *cnt -= 1;
            }
        }
    }

    fn register_peer(
        &self,
        peer_key: [u8; 32],
        signer_pubkey: [u8; 32],
        tx: mpsc::Sender<Vec<u8>>,
        peer_stop: watch::Sender<bool>,
    ) -> Result<u64, u8> {
        let mut g = self.lock();
        if let Some(existing) = g.peers.get(&peer_key) {
            if existing.signer_pubkey != signer_pubkey {
                g.stats.rejected_conn_quota += 1;
                return Err(3);
            }
        } else if g.peers.len() >= self.cfg.max_total_peers {
            g.stats.rejected_conn_quota += 1;
            return Err(1);
        }
        g.next_conn_id += 1;
        let conn_id = g.next_conn_id;
        if let Some(prev) = g.peers.insert(
            peer_key,
            PeerSlot {
                conn_id,
                signer_pubkey,
                tx,
                peer_stop,
            },
        ) {
            let _ = prev.peer_stop.send(true);
        }
        g.stats.active_peers = g.peers.len();
        Ok(conn_id)
    }

    fn unregister_peer(&self, peer_key: [u8; 32], conn_id: u64, reaped_idle: bool) {
        let mut g = self.lock();
        if g.peers
            .get(&peer_key)
            .is_some_and(|slot| slot.conn_id == conn_id)
        {
            g.peers.remove(&peer_key);
            g.stats.active_peers = g.peers.len();
            if reaped_idle {
                g.stats.reaped_idle_peers += 1;
            }
        }
    }

    fn forward_ciphertext(&self, src_peer: [u8; 32], dst_peer: [u8; 32], ciphertext: Vec<u8>) {
        let byte_len = ciphertext.len() as u64;
        let wire = match (DerpFrame::RecvPacket {
            src_peer,
            ciphertext: ciphertext.clone(),
        })
        .encode()
        {
            Ok(w) => w,
            Err(_) => return,
        };
        let target_tx = {
            let mut g = self.lock();
            match g.peers.get(&dst_peer) {
                Some(slot) => slot.tx.clone(),
                None => {
                    g.stats.dropped_unknown_peer += 1;
                    return;
                }
            }
        };
        match target_tx.try_send(wire) {
            Ok(()) => {
                let mut g = self.lock();
                g.stats.forwarded_packets += 1;
                g.stats.forwarded_bytes += byte_len;
                g.last_forwarded_ciphertext = Some(ciphertext);
            }
            Err(_) => {
                self.lock().stats.dropped_slow_consumer += 1;
            }
        }
    }
}

/// Lightweight stateless DERP-equivalent relay server for self-hosting or community pools.
#[derive(Debug)]
pub struct MeshRelayServer {
    listen_addr: SocketAddr,
    region_id: u16,
    shared: Arc<ServerShared>,
    task: JoinHandle<()>,
}

impl std::fmt::Debug for ServerShared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerShared")
            .field("region_id", &self.cfg.region_id)
            .finish()
    }
}

impl MeshRelayServer {
    /// Start `MeshRelayServer` bound to `config.listen_addr`. Setting `shutdown_rx` to `true`
    /// gracefully shuts down the accept loop and all active peer tasks without deadlock.
    pub async fn start(
        config: MeshRelayServerConfig,
        mut shutdown_rx: watch::Receiver<bool>,
    ) -> Result<Self, Error> {
        let listener = TcpListener::bind(config.listen_addr).await?;
        let listen_addr = listener.local_addr()?;
        let region_id = config.region_id;
        let shared = Arc::new(ServerShared {
            cfg: config,
            inner: Mutex::new(ServerInner::default()),
        });
        let shared_bg = Arc::clone(&shared);

        let task = flx_core::spawn_boxed(async move {
            let mut conns: Vec<JoinHandle<()>> = Vec::new();
            loop {
                if *shutdown_rx.borrow() {
                    break;
                }
                tokio::select! {
                    biased;
                    _ = shutdown_rx.changed() => break,
                    accepted = listener.accept() => {
                        let Ok((stream, remote)) = accepted else { break };
                        conns.retain(|h| !h.is_finished());
                        let max_conns = shared_bg.cfg.max_total_peers.saturating_mul(2).max(16);
                        if conns.len() >= max_conns {
                            shared_bg.lock().stats.rejected_conn_quota += 1;
                            drop(stream);
                            continue;
                        }
                        let s = Arc::clone(&shared_bg);
                        let stop = shutdown_rx.clone();
                        conns.push(flx_core::spawn_boxed(async move {
                            handle_peer_conn(stream, remote.ip(), s, stop).await;
                        }));
                    }
                }
            }
            // Wait for every spawned peer task to observe shutdown and drain cleanly.
            for h in conns {
                let _ = h.await;
            }
        });

        Ok(Self {
            listen_addr,
            region_id,
            shared,
            task,
        })
    }

    pub fn listen_addr(&self) -> SocketAddr {
        self.listen_addr
    }

    pub fn region_id(&self) -> u16 {
        self.region_id
    }

    pub fn stats(&self) -> MeshRelayServerStats {
        self.shared.lock().stats
    }

    /// Snapshot of the last raw ciphertext payload forwarded (verifies zero plaintext inspection).
    pub fn last_forwarded_ciphertext(&self) -> Option<Vec<u8>> {
        self.shared.lock().last_forwarded_ciphertext.clone()
    }

    /// Await clean termination of the server and all active peer handlers after signaling shutdown.
    pub async fn join(self) -> Result<(), Error> {
        self.task
            .await
            .map_err(|e| Error::other(format!("MeshRelayServer task join failed: {e}")))
    }
}

async fn handle_peer_conn(
    stream: TcpStream,
    remote_ip: IpAddr,
    shared: Arc<ServerShared>,
    mut global_stop: watch::Receiver<bool>,
) {
    let _ = stream.set_nodelay(true);
    if !shared.admit_ip(remote_ip) {
        return;
    }
    let (mut rd, mut wr) = stream.into_split();
    let (peer_key, signer_pubkey) =
        match authenticate_derp_peer(&mut rd, &mut wr, &shared.cfg, &mut global_stop).await {
            Ok(ids) => ids,
            Err(reason_code) => {
                if reason_code != 0 {
                    shared.lock().stats.rejected_conn_quota += 1;
                    send_reject_ack(&mut wr, shared.cfg.region_id, reason_code, &mut global_stop)
                        .await;
                }
                shared.release_ip(remote_ip);
                return;
            }
        };

    let (tx, mut rx) = mpsc::channel::<Vec<u8>>(shared.cfg.per_peer_queue_cap.max(8));
    let (peer_stop_tx, mut peer_stop_rx) = watch::channel(false);
    let conn_id = match shared.register_peer(peer_key, signer_pubkey, tx.clone(), peer_stop_tx) {
        Ok(id) => id,
        Err(reason_code) => {
            send_reject_ack(&mut wr, shared.cfg.region_id, reason_code, &mut global_stop).await;
            shared.release_ip(remote_ip);
            return;
        }
    };

    if let Ok(ack) = (DerpFrame::RegisterAck {
        accepted: true,
        server_region_id: shared.cfg.region_id,
        reason_code: 0,
    })
    .encode()
    {
        let _ = tx.try_send(ack);
    }

    let mut wr_global_stop = global_stop.clone();
    let mut wr_peer_stop = peer_stop_rx.clone();
    let writer = flx_core::spawn_boxed(async move {
        write_loop(&mut wr, &mut rx, &mut wr_global_stop, &mut wr_peer_stop).await;
    });

    let mut limiter = PeerRateLimiter::new(Instant::now());
    let mut ka_limiter = PeerRateLimiter::new(Instant::now());
    let mut reaped_idle = false;
    loop {
        if *global_stop.borrow() || *peer_stop_rx.borrow() {
            break;
        }
        let frame_res = tokio::select! {
            biased;
            _ = global_stop.changed() => break,
            _ = peer_stop_rx.changed() => break,
            res = read_derp_frame(&mut rd, shared.cfg.idle_timeout, shared.cfg.max_frame_bytes) => res,
        };
        let frame = match frame_res {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::TimedOut => {
                reaped_idle = true;
                break;
            }
            Err(_) => break,
        };
        match frame {
            DerpFrame::SendPacket {
                dst_peer,
                ciphertext,
            } => {
                let bytes = ciphertext.len() as u64;
                if let Err(retry_after_ms) = limiter.try_consume(
                    bytes,
                    Instant::now(),
                    shared.cfg.max_packets_per_sec_per_peer,
                    shared.cfg.max_bytes_per_sec_per_peer,
                ) {
                    shared.lock().stats.dropped_rate_limited += 1;
                    if let Ok(w) = (DerpFrame::QuotaExceeded { retry_after_ms }).encode() {
                        let _ = tx.try_send(w);
                    }
                    continue;
                }
                shared.forward_ciphertext(peer_key, dst_peer, ciphertext);
            }
            DerpFrame::KeepAlive { nonce } => {
                let ka_cap = shared.cfg.max_packets_per_sec_per_peer.clamp(1, 8);
                if let Err(retry_after_ms) =
                    ka_limiter.try_consume(14, Instant::now(), ka_cap, 1024)
                {
                    shared.lock().stats.dropped_rate_limited += 1;
                    if let Ok(w) = (DerpFrame::QuotaExceeded { retry_after_ms }).encode() {
                        let _ = tx.try_send(w);
                    }
                    continue;
                }
                if let Ok(w) = (DerpFrame::KeepAliveAck { nonce }).encode() {
                    let _ = tx.try_send(w);
                }
            }
            _ => {}
        }
    }

    drop(tx);
    shared.unregister_peer(peer_key, conn_id, reaped_idle);
    shared.release_ip(remote_ip);
    let _ = writer.await;
}
