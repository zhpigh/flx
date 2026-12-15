//! Bounded dynamic-port-0 receiver server for `sovereign.transfer.v1` (P1-4 / P2-3 / P2-5).
//!
//! Security & resource bounds:
//! - Loopback-only by default (`start` refuses non-loopback; LAN/WAN TLS+PinnedCertVerifier in Wave 15B).
//! - Hard caps: `MAX_SERVER_SESSIONS = 16`, 1 active session per control connection, 60s idle eviction,
//!   and `in_progress_hashers.len() <= MAX_PARALLEL_LANES` (4) to prevent FD/RAM exhaustion.
//! - Rejects duplicate active `FRAME_OFFER` for an in-flight `transfer_id`; releases session on control
//!   disconnect so resumed transfers recover cleanly from durable `.flxpart` + `.meta.json`.
//! - Offloads blocking disk I/O (`prepare`, chunk writes, `finalize`) to `tokio::task::spawn_blocking`.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Mutex as AsyncMutex, oneshot};
use tokio::task::JoinHandle;

use crate::transfer::contract::{TransferResumePlan, UntrustedTransferManifestDto};
use crate::transfer::engine::MAX_PARALLEL_LANES;
use crate::transfer::error::TransferError;
use crate::transfer::storage::TransferPartReceiver;
use crate::transfer::wire_codec::{
    CHUNK_SLICE_BYTES, ConnLimiter, FRAME_CHUNK_ACK, FRAME_CHUNK_SLICE, FRAME_COMPLETE,
    FRAME_ERROR, FRAME_FINALIZE, FRAME_HASH_BATCH, FRAME_OFFER, FRAME_RESUME_PLAN,
    MAX_CONTROL_FRAME_BYTES, MAX_WIRE_OFFER_CHUNKS, WireCompletePayload, WireOfferPayload,
    WireResumeResponse, decode_hash_batch, read_frame, write_frame, write_json_frame,
};

pub const MAX_SERVER_SESSIONS: usize = 16;
pub const SERVER_SESSION_IDLE_TIMEOUT: Duration = Duration::from_secs(60);

struct ActiveReceiverSession {
    receiver: TransferPartReceiver,
    in_progress_hashers: HashMap<u32, (blake3::Hasher, usize)>,
    last_activity: Instant,
}

type SessionArc = Arc<AsyncMutex<ActiveReceiverSession>>;
type SessionTable = Arc<Mutex<HashMap<String, SessionArc>>>;

/// Live dynamic-port-0 receiver server for `sovereign.transfer.v1`.
#[derive(Debug)]
pub struct SovereignTransferServer {
    pub listen_addr: SocketAddr,
    shutdown_tx: Option<oneshot::Sender<()>>,
    join: JoinHandle<()>,
}

impl SovereignTransferServer {
    /// Start listening strictly on a loopback `bind_addr` (port `0` = OS-assigned dynamic port).
    /// Non-loopback binds are refused fail-closed until Wave 15B adds QUIC/TLS mTLS (P2-5).
    pub async fn start(bind_addr: SocketAddr, dest_root: PathBuf) -> Result<Self, TransferError> {
        if !bind_addr.ip().is_loopback() {
            return Err(TransferError::UntrustedCaller(format!(
                "refusing non-loopback cleartext bind {bind_addr} (Wave 15B adds TLS/QUIC mTLS)"
            )));
        }
        let listener = TcpListener::bind(bind_addr).await?;
        let listen_addr = listener.local_addr()?;
        let sessions: SessionTable = Arc::new(Mutex::new(HashMap::new()));
        let limiter = Arc::new(Mutex::new(ConnLimiter::default()));
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel();

        let join = tokio::spawn(async move {
            let mut reaper = tokio::time::interval(Duration::from_secs(10));
            reaper.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => break,
                    _ = reaper.tick() => {
                        evict_idle_sessions(&sessions).await;
                    }
                    accepted = listener.accept() => {
                        let Ok((stream, peer)) = accepted else { break };
                        let allowed = limiter
                            .lock()
                            .map(|mut g| g.acquire(peer.ip()))
                            .unwrap_or(false);
                        if !allowed {
                            drop(stream);
                            continue;
                        }
                        let s_arc = Arc::clone(&sessions);
                        let l_arc = Arc::clone(&limiter);
                        let root = dest_root.clone();
                        tokio::spawn(async move {
                            let _ = handle_server_conn(stream, &root, &s_arc).await;
                            if let Ok(mut g) = l_arc.lock() {
                                g.release(peer.ip());
                            }
                        });
                    }
                }
            }
        });

        Ok(Self {
            listen_addr,
            shutdown_tx: Some(shutdown_tx),
            join,
        })
    }

    pub async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        let _ = self.join.await;
    }
}

async fn evict_idle_sessions(sessions: &SessionTable) {
    let entries: Vec<(String, SessionArc)> = sessions
        .lock()
        .map(|g| g.iter().map(|(k, v)| (k.clone(), Arc::clone(v))).collect())
        .unwrap_or_default();
    let mut expired = Vec::new();
    for (tid, arc) in entries {
        if let Ok(g) = arc.try_lock()
            && g.last_activity.elapsed() > SERVER_SESSION_IDLE_TIMEOUT
        {
            expired.push(tid);
        }
    }
    if !expired.is_empty()
        && let Ok(mut g) = sessions.lock()
    {
        for tid in expired {
            g.remove(&tid);
        }
    }
}

async fn handle_server_conn(
    mut stream: TcpStream,
    dest_root: &Path,
    sessions: &SessionTable,
) -> Result<(), TransferError> {
    let mut owned_tid: Option<String> = None;
    let res = run_conn_loop(&mut stream, dest_root, sessions, &mut owned_tid).await;
    if let Some(tid) = owned_tid
        && let Ok(mut g) = sessions.lock()
    {
        g.remove(&tid);
    }
    res
}

async fn run_conn_loop(
    stream: &mut TcpStream,
    dest_root: &Path,
    sessions: &SessionTable,
    owned_tid: &mut Option<String>,
) -> Result<(), TransferError> {
    loop {
        let Ok((ftype, payload)) = read_frame(stream, CHUNK_SLICE_BYTES + 256).await else {
            return Ok(());
        };
        match ftype {
            FRAME_OFFER => {
                if owned_tid.is_some() {
                    write_frame(stream, FRAME_ERROR, b"BUDGET_EXCEEDED").await?;
                    return Ok(());
                }
                match handle_offer_handshake(stream, dest_root, sessions, &payload).await {
                    Ok((tid, plan)) => {
                        *owned_tid = Some(tid);
                        let resp = WireResumeResponse {
                            transfer_id: plan.transfer_id,
                            chunk_bitmap: plan.chunk_bitmap.to_base64url(),
                            missing_chunks: plan.missing_chunks,
                            skip_zero_bytes: plan.skip_zero_bytes,
                            bytes_remaining: plan.bytes_remaining,
                        };
                        write_json_frame(stream, FRAME_RESUME_PLAN, &resp).await?;
                    }
                    Err(err) => {
                        write_frame(stream, FRAME_ERROR, err.error_code().as_bytes()).await?;
                        return Ok(());
                    }
                }
            }
            FRAME_CHUNK_SLICE => {
                if let Some((chunk_idx, ok)) = handle_slice(sessions, payload).await {
                    let mut out = [0u8; 5];
                    out[..4].copy_from_slice(&chunk_idx.to_be_bytes());
                    out[4] = u8::from(ok);
                    write_frame(stream, FRAME_CHUNK_ACK, &out).await?;
                }
            }
            FRAME_FINALIZE => {
                let tid = String::from_utf8_lossy(&payload).to_string();
                if owned_tid.as_deref() == Some(tid.as_str()) {
                    *owned_tid = None;
                }
                match handle_finalize(sessions, &tid).await {
                    Ok(done) => write_json_frame(stream, FRAME_COMPLETE, &done).await?,
                    Err(err) => {
                        write_frame(stream, FRAME_ERROR, err.error_code().as_bytes()).await?;
                    }
                }
                return Ok(());
            }
            _ => return Ok(()),
        }
    }
}

async fn handle_offer_handshake(
    stream: &mut TcpStream,
    dest_root: &Path,
    sessions: &SessionTable,
    payload: &[u8],
) -> Result<(String, TransferResumePlan), TransferError> {
    let wire: WireOfferPayload = serde_json::from_slice(payload)
        .map_err(|e| TransferError::Protocol(format!("decode offer: {e}")))?;
    let dto: UntrustedTransferManifestDto = serde_json::from_value(wire.manifest)
        .map_err(|e| TransferError::Protocol(format!("decode manifest dto: {e}")))?;
    let manifest = dto.into_validated_manifest(None)?;
    if manifest.chunk_count > MAX_WIRE_OFFER_CHUNKS {
        return Err(TransferError::BudgetExceeded(format!(
            "chunk_count {} exceeds wire offer cap {MAX_WIRE_OFFER_CHUNKS}",
            manifest.chunk_count
        )));
    }
    evict_idle_sessions(sessions).await;
    {
        let guard = sessions
            .lock()
            .map_err(|_| TransferError::Protocol("session lock poisoned".into()))?;
        if guard.contains_key(&manifest.transfer_id) {
            return Err(TransferError::DuplicateTransferId(
                manifest.transfer_id.clone(),
            ));
        }
        if guard.len() >= MAX_SERVER_SESSIONS {
            return Err(TransferError::BudgetExceeded(
                "server active transfer session cap reached".into(),
            ));
        }
    }

    let total_chunks = manifest.chunk_count as usize;
    let mut hashes = Vec::with_capacity(total_chunks);
    while hashes.len() < total_chunks {
        let (ftype, batch_bytes) = read_frame(stream, MAX_CONTROL_FRAME_BYTES).await?;
        if ftype != FRAME_HASH_BATCH {
            return Err(TransferError::Protocol("expected FRAME_HASH_BATCH".into()));
        }
        let (start_idx, batch) = decode_hash_batch(&batch_bytes)?;
        if start_idx as usize != hashes.len() || hashes.len() + batch.len() > total_chunks {
            return Err(TransferError::Protocol(
                "out-of-order or overflowing hash batch".into(),
            ));
        }
        hashes.extend_from_slice(&batch);
    }

    let tid = manifest.transfer_id.clone();
    let root_owned = dest_root.to_path_buf();
    let (receiver, plan) = tokio::task::spawn_blocking(move || {
        TransferPartReceiver::prepare(&root_owned, manifest, hashes)
    })
    .await
    .map_err(|e| TransferError::Protocol(format!("prepare join error: {e}")))??;

    let sess_arc = Arc::new(AsyncMutex::new(ActiveReceiverSession {
        receiver,
        in_progress_hashers: HashMap::new(),
        last_activity: Instant::now(),
    }));
    let mut guard = sessions
        .lock()
        .map_err(|_| TransferError::Protocol("session lock poisoned".into()))?;
    if guard.contains_key(&tid) {
        return Err(TransferError::DuplicateTransferId(tid));
    }
    if guard.len() >= MAX_SERVER_SESSIONS {
        return Err(TransferError::BudgetExceeded(
            "server active transfer session cap reached".into(),
        ));
    }
    guard.insert(tid.clone(), sess_arc);
    Ok((tid, plan))
}

async fn handle_slice(sessions: &SessionTable, payload: Vec<u8>) -> Option<(u32, bool)> {
    if payload.len() < 11 {
        return None;
    }
    let tid_len = u16::from_be_bytes([payload[0], payload[1]]) as usize;
    if payload.len() < 2 + tid_len + 9 {
        return None;
    }
    let tid = std::str::from_utf8(&payload[2..2 + tid_len]).ok()?;
    let hdr = &payload[2 + tid_len..];
    let chunk_idx = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]);
    let slice_off = u32::from_be_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as usize;
    let is_last = hdr[8] == 1;
    let data_start = 2 + tid_len + 9;

    let sess_arc = sessions.lock().ok()?.get(tid).cloned()?;
    let mut sess_guard = sess_arc.lock_owned().await;
    tokio::task::spawn_blocking(move || {
        let sess = &mut *sess_guard;
        sess.last_activity = Instant::now();
        if !sess.in_progress_hashers.contains_key(&chunk_idx)
            && sess.in_progress_hashers.len() >= MAX_PARALLEL_LANES
        {
            return Some((chunk_idx, false));
        }
        let data = &payload[data_start..];
        let entry = sess
            .in_progress_hashers
            .entry(chunk_idx)
            .or_insert_with(|| (blake3::Hasher::new(), 0));
        if slice_off != entry.1 {
            sess.in_progress_hashers.remove(&chunk_idx);
            return Some((chunk_idx, false));
        }
        if sess
            .receiver
            .write_chunk_slice(chunk_idx, slice_off, data)
            .is_err()
        {
            sess.in_progress_hashers.remove(&chunk_idx);
            return Some((chunk_idx, false));
        }
        entry.0.update(data);
        entry.1 += data.len();
        if is_last {
            let (hasher, _) = sess.in_progress_hashers.remove(&chunk_idx)?;
            let digest = *hasher.finalize().as_bytes();
            let ok = sess
                .receiver
                .commit_verified_chunk(chunk_idx, digest)
                .is_ok();
            return Some((chunk_idx, ok));
        }
        None
    })
    .await
    .ok()?
}

async fn handle_finalize(
    sessions: &SessionTable,
    tid: &str,
) -> Result<WireCompletePayload, TransferError> {
    let sess_arc = sessions
        .lock()
        .map_err(|_| TransferError::Protocol("session lock poisoned".into()))?
        .remove(tid)
        .ok_or_else(|| TransferError::NotFound(tid.to_string()))?;
    let sess = Arc::try_unwrap(sess_arc)
        .map_err(|_| TransferError::Protocol("session still busy during finalize".into()))?
        .into_inner();
    let tid_owned = tid.to_string();
    tokio::task::spawn_blocking(move || {
        let skipped = sess.receiver.skipped_zero_bytes();
        let root = sess.receiver.manifest().blake3_root.clone();
        let rel = sess.receiver.manifest().files[0].rel_path.clone();
        let _final_path = sess.receiver.finalize()?;
        Ok(WireCompletePayload {
            transfer_id: tid_owned,
            blake3_root: root,
            final_rel_path: rel,
            skipped_zero_bytes: skipped,
        })
    })
    .await
    .map_err(|e| TransferError::Protocol(format!("finalize join error: {e}")))?
}
