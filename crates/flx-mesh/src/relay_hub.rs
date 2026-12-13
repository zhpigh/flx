//! Zero-storage ciphertext Relay Hub: per-peer bounded backpressure isolation,
//! dedicated high-priority heartbeat/control channel, and configurable Socket Resume Grace.
//! Stores ONLY `SHA-256(routing_token)` in RAM (never plaintext tokens, zero disk writes).

use std::collections::{HashMap, VecDeque};
use std::io::Error;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex, MutexGuard};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::tcp::OwnedWriteHalf;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, mpsc, watch};
use tokio::task::JoinHandle;

use crate::relay::{RelayConfig, RelayStats};

pub const MAX_RELAY_FRAME_BYTES: usize = 65_536;
pub const DEFAULT_RESUME_GRACE_SECS: u64 = 30;
pub const RELAY_V2_MAGIC: [u8; 8] = *b"FLXR2\x00\x00\x01";
pub const CTRL_MAGIC_PING: [u8; 4] = *b"FLXP";
pub const CTRL_MAGIC_PONG: [u8; 4] = *b"FLXQ";
pub const CTRL_MAGIC_CONTROL: [u8; 4] = *b"FLXC";
pub const CTRL_MAGIC_ACK: [u8; 4] = *b"FLXA";

type DataQueue = Arc<StdMutex<VecDeque<Vec<u8>>>>;

#[derive(Debug)]
struct ActivePeer {
    conn_id: u64,
    ctrl_tx: mpsc::Sender<Vec<u8>>,
    data_queue: DataQueue,
    data_notify: Arc<Notify>,
    peer_stop: watch::Sender<bool>,
}

#[derive(Debug)]
struct SessionState {
    token_hash: [u8; 32],
    acked_seq: u64,
    cached_control: VecDeque<(u64, Vec<u8>)>,
    disconnected_at: Option<Instant>,
}

impl SessionState {
    fn advance_ack(&mut self, ack: u64) {
        self.acked_seq = self.acked_seq.max(ack);
        let floor = self.acked_seq;
        self.cached_control.retain(|(seq, _)| *seq > floor);
    }
}

#[derive(Debug, Default)]
struct HubInner {
    active: HashMap<[u8; 8], ActivePeer>,
    sessions: HashMap<[u8; 8], SessionState>,
    next_conn_id: u64,
    resumed_sessions: u64,
    expired_sessions: u64,
}

#[derive(Debug)]
pub(crate) struct RelayHub {
    config: RelayConfig,
    inner: StdMutex<HubInner>,
    dropped_slow_frames: AtomicU64,
    pongs_sent: AtomicU64,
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
        let g = self.lock();
        RelayStats {
            active_peers: g.active.len(),
            dormant_sessions: g
                .sessions
                .values()
                .filter(|s| s.disconnected_at.is_some())
                .count(),
            resumed_sessions: g.resumed_sessions,
            expired_sessions: g.expired_sessions,
            dropped_slow_frames: self.dropped_slow_frames.load(Ordering::Relaxed),
            pongs_sent: self.pongs_sent.load(Ordering::Relaxed),
        }
    }

    fn attach_peer(
        &self,
        tag: [u8; 8],
        token_hash: [u8; 32],
        last_acked_seq: u64,
        mut wr: OwnedWriteHalf,
        mut writer_stop: watch::Receiver<bool>,
    ) -> Option<(u64, mpsc::Sender<Vec<u8>>, JoinHandle<()>)> {
        let (ctrl_tx, mut ctrl_rx) = mpsc::channel(self.config.resume_cache_cap.max(64));
        let data_queue = Arc::new(StdMutex::new(VecDeque::with_capacity(
            self.config.data_queue_cap,
        )));
        let data_notify = Arc::new(Notify::new());
        let (peer_stop, mut peer_stop_rx) = watch::channel(false);

        let (conn_id, replay) = {
            let mut g = self.lock();
            let replay = match g.sessions.get_mut(&tag) {
                Some(s) if s.token_hash != token_hash => return None,
                Some(s) => {
                    let resumed = s.disconnected_at.take().is_some();
                    s.advance_ack(last_acked_seq);
                    let pending = s.cached_control.iter().map(|(_, f)| f.clone()).collect();
                    g.resumed_sessions += u64::from(resumed);
                    pending
                }
                None => {
                    g.sessions.insert(
                        tag,
                        SessionState {
                            token_hash,
                            acked_seq: last_acked_seq,
                            cached_control: VecDeque::new(),
                            disconnected_at: None,
                        },
                    );
                    Vec::new()
                }
            };
            g.next_conn_id += 1;
            let conn_id = g.next_conn_id;
            let peer = ActivePeer {
                conn_id,
                ctrl_tx: ctrl_tx.clone(),
                data_queue: Arc::clone(&data_queue),
                data_notify: Arc::clone(&data_notify),
                peer_stop,
            };
            if let Some(prev) = g.active.insert(tag, peer) {
                let _ = prev.peer_stop.send(true);
            }
            (conn_id, replay)
        };

        for frame in replay {
            let _ = ctrl_tx.try_send(frame);
        }
        let writer = tokio::spawn(async move {
            loop {
                tokio::select! {
                    biased;
                    _ = writer_stop.changed() => break,
                    _ = peer_stop_rx.changed() => break,
                    ctrl = ctrl_rx.recv() => {
                        let Some(frame) = ctrl else { break };
                        if wr.write_all(&frame).await.is_err() { break; }
                    }
                    _ = data_notify.notified() => {
                        while let Some(frame) = {
                            while let Ok(c) = ctrl_rx.try_recv() {
                                if wr.write_all(&c).await.is_err() { return; }
                            }
                            data_queue.lock().unwrap_or_else(|e| e.into_inner()).pop_front()
                        } {
                            if wr.write_all(&frame).await.is_err() { return; }
                        }
                    }
                }
            }
        });
        Some((conn_id, ctrl_tx, writer))
    }

    fn route_data(&self, dst_tag: [u8; 8], wire: Vec<u8>) {
        let target = self
            .lock()
            .active
            .get(&dst_tag)
            .map(|p| (Arc::clone(&p.data_queue), Arc::clone(&p.data_notify)));
        if let Some((queue, notify)) = target {
            let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
            if q.len() >= self.config.data_queue_cap {
                q.pop_front();
                self.dropped_slow_frames.fetch_add(1, Ordering::Relaxed);
            }
            q.push_back(wire);
            drop(q);
            notify.notify_one();
        }
    }

    fn route_control(&self, dst_tag: [u8; 8], ctrl_seq: u64, wire: Vec<u8>) {
        let ctrl_tx = {
            let mut g = self.lock();
            if let Some(sess) = g.sessions.get_mut(&dst_tag)
                && ctrl_seq > sess.acked_seq
            {
                if sess.cached_control.len() >= self.config.resume_cache_cap {
                    sess.cached_control.pop_front();
                }
                sess.cached_control.push_back((ctrl_seq, wire.clone()));
            }
            g.active.get(&dst_tag).map(|p| p.ctrl_tx.clone())
        };
        if let Some(tx) = ctrl_tx {
            let _ = tx.try_send(wire);
        }
    }

    fn ack_control(&self, tag: [u8; 8], acked_seq: u64) {
        if let Some(sess) = self.lock().sessions.get_mut(&tag) {
            sess.advance_ack(acked_seq);
        }
    }

    fn disconnect_peer(self: &Arc<Self>, tag: [u8; 8], conn_id: u64) {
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
        tokio::spawn(async move {
            tokio::time::sleep(grace).await;
            let mut g = hub.lock();
            if !g.active.contains_key(&tag)
                && g.sessions
                    .get(&tag)
                    .and_then(|s| s.disconnected_at)
                    .is_some_and(|at| at.elapsed() >= grace)
            {
                g.sessions.remove(&tag);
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
        let task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    biased;
                    _ = shutdown_rx.changed() => break,
                    accepted = listener.accept() => {
                        let Ok((stream, _)) = accepted else { break };
                        let (h, s) = (Arc::clone(&hub_bg), shutdown_rx.clone());
                        tokio::spawn(async move { let _ = handle_relay_client(stream, h, s).await; });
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

async fn handle_relay_client(
    stream: TcpStream,
    hub: Arc<RelayHub>,
    mut global_stop: watch::Receiver<bool>,
) -> Result<(), Error> {
    let _ = stream.set_nodelay(true);
    let (mut rd, wr) = stream.into_split();

    let mut head = [0u8; 8];
    rd.read_exact(&mut head).await?;
    let (my_tag, token_hash, last_acked_seq) = if head == RELAY_V2_MAGIC {
        let (mut tok_hash, mut ack_buf) = ([0u8; 32], [0u8; 8]);
        rd.read_exact(&mut tok_hash).await?;
        rd.read_exact(&mut ack_buf).await?;
        (tag8(&tok_hash[..8]), tok_hash, u64::from_be_bytes(ack_buf))
    } else {
        (head, Sha256::digest(head).into(), 0)
    };

    let Some((conn_id, ctrl_tx, writer)) =
        hub.attach_peer(my_tag, token_hash, last_acked_seq, wr, global_stop.clone())
    else {
        return Ok(());
    };

    let mut len_buf = [0u8; 4];
    while tokio::select! {
        biased;
        _ = global_stop.changed() => false,
        r = rd.read_exact(&mut len_buf) => r.is_ok(),
    } {
        let body_len = u32::from_be_bytes(len_buf) as usize;
        if !(12..=MAX_RELAY_FRAME_BYTES).contains(&body_len) {
            break;
        }
        let mut body = vec![0u8; body_len];
        if rd.read_exact(&mut body).await.is_err() {
            break;
        }

        match (body_len, &body[0..4]) {
            (20, b"FLXP") => {
                let pong = [&20u32.to_be_bytes()[..], &CTRL_MAGIC_PONG, &body[4..20]].concat();
                let _ = ctrl_tx.try_send(pong);
                hub.pongs_sent.fetch_add(1, Ordering::Relaxed);
            }
            (12, b"FLXA") => hub.ack_control(my_tag, u64::from_be_bytes(tag8(&body[4..12]))),
            (n, b"FLXC") if n >= 20 => {
                let seq = u64::from_be_bytes(tag8(&body[12..20]));
                hub.route_control(
                    tag8(&body[4..12]),
                    seq,
                    [len_buf.as_slice(), &body].concat(),
                );
            }
            (n, _) if n >= 28 => {
                hub.route_data(tag8(&body[0..8]), [len_buf.as_slice(), &body].concat());
            }
            _ => break,
        }
    }

    hub.disconnect_peer(my_tag, conn_id);
    writer.abort();
    Ok(())
}

fn tag8(slice: &[u8]) -> [u8; 8] {
    slice.try_into().unwrap_or([0u8; 8])
}
