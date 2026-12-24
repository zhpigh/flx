//! Zero-storage ciphertext Relay Hub: per-peer bounded backpressure isolation,
//! dedicated high-priority heartbeat/control channel, double-hashed server verifier auth,
//! byte-capped Socket Resume Grace, and Slowloris handshake/body read timeouts.

use std::io::Error;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, MutexGuard};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::pairing::{derive_group_verifier, derive_routing_tag, derive_server_verifier};
use crate::relay_state::{BoundedDataQueue, DataQueue, HubInner, PeerHandshake};
pub use crate::relay_state::{
    CTRL_MAGIC_ACK, CTRL_MAGIC_CONTROL, CTRL_MAGIC_PING, CTRL_MAGIC_PONG,
    DEFAULT_RESUME_GRACE_SECS, MAX_RELAY_FRAME_BYTES, RELAY_V2_MAGIC, RelayConfig, RelayStats,
};

#[derive(Debug)]
pub(crate) struct RelayHub {
    config: RelayConfig,
    inner: StdMutex<HubInner>,
    dropped_slow_frames: AtomicU64,
    pongs_sent: AtomicU64,
}

struct AttachedPeer {
    conn_id: u64,
    ctrl_tx: mpsc::Sender<Vec<u8>>,
    peer_stop_rx: watch::Receiver<bool>,
    writer: JoinHandle<()>,
}

impl RelayHub {
    fn new(config: RelayConfig) -> Self {
        Self {
            config,
            inner: StdMutex::new(HubInner::default()),
            dropped_slow_frames: AtomicU64::new(0),
            pongs_sent: AtomicU64::new(0),
        }
    }

    fn lock(&self) -> MutexGuard<'_, HubInner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn stats(&self) -> RelayStats {
        self.lock().snapshot_stats(
            self.dropped_slow_frames.load(Ordering::Relaxed),
            self.pongs_sent.load(Ordering::Relaxed),
        )
    }

    fn attach_peer(
        &self,
        hs: PeerHandshake,
        mut wr: OwnedWriteHalf,
        mut writer_stop: watch::Receiver<bool>,
    ) -> Option<AttachedPeer> {
        let (ctrl_tx, mut ctrl_rx) = mpsc::channel(self.config.resume_cache_cap.max(64));
        let data_queue: DataQueue = Arc::new(StdMutex::new(BoundedDataQueue::with_capacity(
            self.config.data_queue_cap,
        )));
        let data_notify = Arc::new(Notify::new());
        let (peer_stop, peer_stop_rx) = watch::channel(false);
        let mut writer_peer_stop = peer_stop_rx.clone();

        let (conn_id, replay) = self.lock().admit_and_attach(
            hs,
            &self.config,
            ctrl_tx.clone(),
            Arc::clone(&data_queue),
            Arc::clone(&data_notify),
            peer_stop,
        )?;
        for frame in replay {
            let _ = ctrl_tx.try_send(frame);
        }
        let writer = flx_core::spawn_boxed(async move {
            loop {
                tokio::select! {
                    biased;
                    _ = writer_stop.changed() => break,
                    _ = writer_peer_stop.changed() => break,
                    ctrl = ctrl_rx.recv() => {
                        let Some(frame) = ctrl else { break };
                        if wr.write_all(&frame).await.is_err() { break; }
                    }
                    _ = data_notify.notified() => {
                        while let Some(frame) = {
                            while let Ok(c) = ctrl_rx.try_recv() {
                                if wr.write_all(&c).await.is_err() { return; }
                            }
                            data_queue.lock().unwrap_or_else(|e| e.into_inner()).pop()
                        } {
                            if wr.write_all(&frame).await.is_err() { return; }
                        }
                    }
                }
            }
        });
        Some(AttachedPeer {
            conn_id,
            ctrl_tx,
            peer_stop_rx,
            writer,
        })
    }

    fn route_data(&self, dst_tag: [u8; 8], wire: Vec<u8>) {
        let target = self
            .lock()
            .active
            .get(&dst_tag)
            .map(|p| (Arc::clone(&p.data_queue), Arc::clone(&p.data_notify)));
        if let Some((queue, notify)) = target {
            let dropped = queue
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_bounded(
                    wire,
                    self.config.data_queue_cap,
                    self.config.data_queue_max_bytes,
                );
            if dropped > 0 {
                self.dropped_slow_frames
                    .fetch_add(dropped, Ordering::Relaxed);
            }
            notify.notify_one();
        }
    }

    fn route_control(
        &self,
        src_tag: [u8; 8],
        src_group_verifier: [u8; 32],
        dst_tag: [u8; 8],
        ctrl_seq: u64,
        wire: Vec<u8>,
    ) {
        let ctrl_tx = {
            let mut g = self.lock();
            let global_bytes = g.global_cached_bytes;
            let Some(sess) = g.sessions.get_mut(&dst_tag) else {
                return;
            };
            if sess.group_verifier != src_group_verifier {
                return;
            }
            let added =
                sess.try_cache_control(src_tag, ctrl_seq, wire.clone(), &self.config, global_bytes);
            g.global_cached_bytes = g.global_cached_bytes.saturating_add(added);
            g.active.get(&dst_tag).map(|p| p.ctrl_tx.clone())
        };
        if let Some(tx) = ctrl_tx {
            let _ = tx.try_send(wire);
        }
    }

    fn ack_control(&self, tag: [u8; 8], conn_id: u64, acked_seq: u64) {
        let mut g = self.lock();
        if !g.active.get(&tag).is_some_and(|p| p.conn_id == conn_id) {
            return;
        }
        let freed = g
            .sessions
            .get_mut(&tag)
            .map_or(0, |s| s.advance_ack(acked_seq));
        g.global_cached_bytes = g.global_cached_bytes.saturating_sub(freed);
    }

    fn disconnect_peer(
        self: &Arc<Self>,
        tag: [u8; 8],
        conn_id: u64,
        mut stop: watch::Receiver<bool>,
    ) {
        let mut g = self.lock();
        if !g.active.get(&tag).is_some_and(|p| p.conn_id == conn_id) {
            return;
        }
        g.active.remove(&tag);
        let Some(sess) = g.sessions.get_mut(&tag) else {
            return;
        };
        sess.disconnected_at = Some(Instant::now());
        drop(g);

        let (hub, grace) = (Arc::clone(self), self.config.resume_grace);
        flx_core::spawn_boxed(async move {
            tokio::select! {
                biased;
                _ = stop.changed() => return,
                _ = tokio::time::sleep(grace) => {}
            }
            let mut g = hub.lock();
            if !g.active.contains_key(&tag)
                && g.sessions
                    .get(&tag)
                    .and_then(|s| s.disconnected_at)
                    .is_some_and(|at| at.elapsed() >= grace)
                && let Some(removed) = g.sessions.remove(&tag)
            {
                g.global_cached_bytes = g.global_cached_bytes.saturating_sub(removed.cached_bytes);
                g.expired_sessions += 1;
            }
        });
    }
}

/// Real TCP zero-storage ciphertext relay forwarding opaque AEAD frames by 8-byte peer tag.
#[derive(Debug)]
pub struct LocalMeshRelay {
    pub listen_addr: SocketAddr,
    hub: Arc<RelayHub>,
    shutdown_tx: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl LocalMeshRelay {
    pub async fn start_loopback() -> Result<Self, Error> {
        Self::start(RelayConfig::loopback()).await
    }

    pub async fn start(config: RelayConfig) -> Result<Self, Error> {
        let listener = TcpListener::bind(config.listen_addr).await?;
        let listen_addr = listener.local_addr()?;
        let hub = Arc::new(RelayHub::new(config));
        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
        let hub_bg = Arc::clone(&hub);
        let task = flx_core::spawn_boxed(async move {
            loop {
                tokio::select! {
                    biased;
                    _ = shutdown_rx.changed() => break,
                    accepted = listener.accept() => {
                        let Ok((stream, _)) = accepted else { break };
                        let (h, s) = (Arc::clone(&hub_bg), shutdown_rx.clone());
                        flx_core::spawn_boxed(async move { let _ = handle_relay_client(stream, h, s).await; });
                    }
                }
            }
        });
        Ok(Self {
            listen_addr,
            hub,
            shutdown_tx,
            task,
        })
    }

    pub fn stats(&self) -> RelayStats {
        self.hub.stats()
    }

    pub fn shutdown(self) {
        let _ = self.shutdown_tx.send(true);
        self.task.abort();
    }

    pub async fn shutdown_graceful(self) {
        let _ = self.shutdown_tx.send(true);
        let _ = tokio::time::timeout(Duration::from_secs(2), self.task).await;
    }
}

async fn read_handshake(
    rd: &mut OwnedReadHalf,
    wait: Duration,
    global_stop: &mut watch::Receiver<bool>,
) -> Option<PeerHandshake> {
    tokio::select! {
        biased;
        _ = global_stop.changed() => None,
        res = timeout(wait, async {
            let mut head = [0u8; 8];
            rd.read_exact(&mut head).await?;
            if head == RELAY_V2_MAGIC {
                let (mut claimed, mut wire_auth, mut grp_auth, mut ack_b) =
                    ([0u8; 8], [0u8; 32], [0u8; 32], [0u8; 8]);
                rd.read_exact(&mut claimed).await?;
                rd.read_exact(&mut wire_auth).await?;
                rd.read_exact(&mut grp_auth).await?;
                rd.read_exact(&mut ack_b).await?;
                let server_verifier = derive_server_verifier(&wire_auth);
                if claimed != derive_routing_tag(&server_verifier) {
                    return Ok(None);
                }
                Ok(Some(PeerHandshake {
                    tag: claimed,
                    server_verifier,
                    group_verifier: derive_group_verifier(&grp_auth),
                    last_acked_seq: u64::from_be_bytes(ack_b),
                }))
            } else {
                let v1_auth: [u8; 32] =
                    Sha256::digest([b"flx-v1-compat:".as_slice(), &head].concat()).into();
                Ok(Some(PeerHandshake {
                    tag: head,
                    server_verifier: derive_server_verifier(&v1_auth),
                    group_verifier: [0u8; 32],
                    last_acked_seq: 0,
                }))
            }
        }) => res.ok().and_then(|r: Result<_, Error>| r.ok()).flatten(),
    }
}

async fn handle_relay_client(
    stream: TcpStream,
    hub: Arc<RelayHub>,
    mut global_stop: watch::Receiver<bool>,
) -> Result<(), Error> {
    let _ = stream.set_nodelay(true);
    let (mut rd, wr) = stream.into_split();

    let Some(hs) = read_handshake(&mut rd, hub.config.handshake_timeout, &mut global_stop).await
    else {
        hub.lock().rejected_connections += 1;
        return Ok(());
    };
    let (my_tag, group_verifier) = (hs.tag, hs.group_verifier);
    let Some(mut att) = hub.attach_peer(hs, wr, global_stop.clone()) else {
        return Ok(());
    };

    let body_wait = hub.config.frame_body_timeout;
    let mut len_buf = [0u8; 4];
    loop {
        let first_ok = tokio::select! {
            biased;
            _ = global_stop.changed() => false,
            _ = att.peer_stop_rx.changed() => false,
            r = rd.read_exact(&mut len_buf[0..1]) => r.is_ok(),
        };
        if !first_ok {
            break;
        }
        let body = tokio::select! {
            biased;
            _ = global_stop.changed() => None,
            _ = att.peer_stop_rx.changed() => None,
            res = timeout(body_wait, async {
                rd.read_exact(&mut len_buf[1..4]).await?;
                let body_len = u32::from_be_bytes(len_buf) as usize;
                if !(12..=MAX_RELAY_FRAME_BYTES).contains(&body_len) {
                    return Ok(None);
                }
                let mut body = vec![0u8; body_len];
                rd.read_exact(&mut body).await?;
                Ok(Some(body))
            }) => res.ok().and_then(|r: Result<_, Error>| r.ok()).flatten(),
        };
        let Some(body) = body else { break };
        if *att.peer_stop_rx.borrow() {
            break;
        }
        match (body.len(), &body[0..4]) {
            (20, b"FLXP") => {
                let pong = [&20u32.to_be_bytes()[..], &CTRL_MAGIC_PONG, &body[4..20]].concat();
                let _ = att.ctrl_tx.try_send(pong);
                hub.pongs_sent.fetch_add(1, Ordering::Relaxed);
            }
            (12, b"FLXA") => {
                hub.ack_control(my_tag, att.conn_id, u64::from_be_bytes(tag8(&body[4..12])))
            }
            (n, b"FLXC") if n >= 20 => {
                let seq = u64::from_be_bytes(tag8(&body[12..20]));
                hub.route_control(
                    my_tag,
                    group_verifier,
                    tag8(&body[4..12]),
                    seq,
                    [len_buf.as_slice(), &body].concat(),
                );
            }
            (n, _) if n >= 28 => {
                hub.route_data(tag8(&body[0..8]), [len_buf.as_slice(), &body].concat())
            }
            _ => break,
        }
    }

    hub.disconnect_peer(my_tag, att.conn_id, global_stop);
    att.writer.abort();
    Ok(())
}

fn tag8(slice: &[u8]) -> [u8; 8] {
    slice.try_into().unwrap_or([0u8; 8])
}
