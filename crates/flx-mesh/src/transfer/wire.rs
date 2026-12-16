//! Bounded dynamic-port-0 receiver server for `sovereign.transfer.v1` (RSI #16 hardened).

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::transfer::contract::{TransferResumePlan, TransferState, UntrustedTransferManifestDto};
use crate::transfer::engine::MAX_PARALLEL_LANES;
use crate::transfer::error::TransferError;
use crate::transfer::storage::TransferPartReceiver;
use crate::transfer::wire_codec::{
    CHUNK_SLICE_BYTES, ConnLimiter, FRAME_CANCEL, FRAME_CHUNK_ACK, FRAME_CHUNK_SLICE,
    FRAME_COMPLETE, FRAME_ERROR, FRAME_FINALIZE, FRAME_HASH_BATCH, FRAME_OFFER, FRAME_RESUME_PLAN,
    MAX_CONTROL_FRAME_BYTES, MAX_WIRE_OFFER_CHUNKS, WireOfferPayload, WireResumeResponse,
    decode_hash_batch, read_frame, write_frame, write_json_frame,
};
use crate::transfer::wire_sessions::{
    ActiveReceiverSession, ActiveSessionHandle, SessionArc, SessionSlot, SessionTable,
    SlotCleanupGuard, acquire_active_slice_session, cancel_session_in_table, evict_idle_sessions,
    finalize_session_in_table, inspect_session_state,
};
pub use crate::transfer::wire_sessions::{MAX_SERVER_SESSIONS, SERVER_SESSION_IDLE_TIMEOUT};

/// Live dynamic-port-0 receiver server for `sovereign.transfer.v1`.
#[derive(Debug)]
pub struct SovereignTransferServer {
    pub listen_addr: SocketAddr,
    sessions: SessionTable,
    shutdown_tx: Option<watch::Sender<bool>>,
    join: JoinHandle<()>,
}

impl SovereignTransferServer {
    /// Start listening strictly on a loopback `bind_addr` (port `0` = OS-assigned dynamic port).
    pub async fn start(bind_addr: SocketAddr, dest_root: PathBuf) -> Result<Self, TransferError> {
        if !bind_addr.ip().is_loopback() {
            return Err(TransferError::UntrustedCaller(format!(
                "refusing non-loopback cleartext bind {bind_addr}"
            )));
        }
        let listener = TcpListener::bind(bind_addr).await?;
        let listen_addr = listener.local_addr()?;
        let sessions: SessionTable = Arc::new(Mutex::new(HashMap::new()));
        let sessions_bg = Arc::clone(&sessions);
        let limiter = Arc::new(Mutex::new(ConnLimiter::default()));
        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);

        let join = flx_core::spawn_boxed(async move {
            let mut reaper = tokio::time::interval(Duration::from_secs(10));
            reaper.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = shutdown_rx.changed() => {
                        if *shutdown_rx.borrow() { break; }
                    }
                    _ = reaper.tick() => evict_idle_sessions(&sessions_bg).await,
                    accepted = listener.accept() => {
                        let Ok((stream, peer)) = accepted else { break };
                        let allowed = limiter.lock().map(|mut g| g.acquire(peer.ip())).unwrap_or(false);
                        if !allowed {
                            drop(stream);
                            continue;
                        }
                        let s_arc = Arc::clone(&sessions_bg);
                        let l_arc = Arc::clone(&limiter);
                        let root = dest_root.clone();
                        let conn_shutdown = shutdown_rx.clone();
                        flx_core::spawn_boxed(async move {
                            let _ = handle_server_conn(stream, &root, &s_arc, conn_shutdown).await;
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
            sessions,
            shutdown_tx: Some(shutdown_tx),
            join,
        })
    }

    pub fn session_state(&self, tid: &str) -> Option<TransferState> {
        inspect_session_state(&self.sessions, tid)
    }

    pub fn cancel_session(&self, tid: &str, actor: Option<&str>) -> Result<(), TransferError> {
        cancel_session_in_table(&self.sessions, tid, actor)
    }

    pub async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(true);
        }
        let _ = self.join.await;
    }
}

async fn handle_server_conn(
    mut stream: TcpStream,
    dest_root: &Path,
    sessions: &SessionTable,
    mut shutdown_rx: watch::Receiver<bool>,
) -> Result<(), TransferError> {
    let mut owned: Option<(String, Option<String>, SessionArc)> = None;
    let res = run_conn_loop(
        &mut stream,
        dest_root,
        sessions,
        &mut owned,
        &mut shutdown_rx,
    )
    .await;
    if let Some((tid, _, owned_arc)) = owned
        && let Ok(mut g) = sessions.lock()
        && matches!(
            g.get(&tid),
            Some(SessionSlot::Active { session, .. }) if Arc::ptr_eq(session, &owned_arc)
        )
    {
        g.remove(&tid);
    }
    res
}

async fn run_conn_loop(
    stream: &mut TcpStream,
    dest_root: &Path,
    sessions: &SessionTable,
    owned: &mut Option<(String, Option<String>, SessionArc)>,
    shutdown_rx: &mut watch::Receiver<bool>,
) -> Result<(), TransferError> {
    loop {
        if *shutdown_rx.borrow() {
            return Ok(());
        }
        let (ftype, payload) = tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() { return Ok(()); }
                continue;
            }
            res = read_frame(stream, CHUNK_SLICE_BYTES + 256) => match res {
                Ok(frame) => frame,
                Err(_) => return Ok(()),
            }
        };
        match ftype {
            FRAME_OFFER => {
                if owned.is_some() {
                    write_frame(stream, FRAME_ERROR, b"BUDGET_EXCEEDED").await?;
                    return Ok(());
                }
                match handle_offer_handshake(stream, dest_root, sessions, &payload).await {
                    Ok((tid, actor, sess_arc, plan)) => {
                        *owned = Some((tid, actor, sess_arc));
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
            FRAME_CANCEL => {
                let tid = String::from_utf8_lossy(&payload).to_string();
                if !flx_core::is_valid_identifier_slug(&tid) {
                    write_frame(stream, FRAME_ERROR, b"INVALID_TRANSFER_ID").await?;
                    return Ok(());
                }
                let actor = match owned.as_ref() {
                    Some((o_tid, o_actor, _)) if o_tid == &tid => o_actor.as_deref(),
                    _ => {
                        write_frame(stream, FRAME_ERROR, b"NOT_FOUND").await?;
                        return Ok(());
                    }
                };
                match cancel_session_in_table(sessions, &tid, actor) {
                    Ok(()) => {
                        *owned = None;
                        write_frame(stream, FRAME_COMPLETE, b"CANCELLED").await?;
                    }
                    Err(err) => {
                        write_frame(stream, FRAME_ERROR, err.error_code().as_bytes()).await?;
                    }
                }
                return Ok(());
            }
            FRAME_FINALIZE => {
                let tid = String::from_utf8_lossy(&payload).to_string();
                if !flx_core::is_valid_identifier_slug(&tid) {
                    write_frame(stream, FRAME_ERROR, b"INVALID_TRANSFER_ID").await?;
                    return Ok(());
                }
                if owned.as_ref().map(|(t, _, _)| t.as_str()) != Some(tid.as_str()) {
                    write_frame(stream, FRAME_ERROR, b"NOT_FOUND").await?;
                    return Ok(());
                }
                match finalize_session_in_table(sessions, &tid).await {
                    Ok(done) => {
                        *owned = None;
                        write_json_frame(stream, FRAME_COMPLETE, &done).await?;
                    }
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
) -> Result<(String, Option<String>, SessionArc, TransferResumePlan), TransferError> {
    let wire: WireOfferPayload = flx_core::parse_json_utf8(payload)
        .map_err(|e| TransferError::Protocol(format!("decode offer: {e}")))?;
    let owner_actor = wire
        .owner_actor
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if let Some(ref a) = owner_actor
        && !flx_core::is_valid_identifier_slug(a)
    {
        return Err(TransferError::UntrustedCaller(
            "invalid owner_actor slug".into(),
        ));
    }
    let dto = UntrustedTransferManifestDto::from_json_value(&wire.manifest)
        .map_err(|e| TransferError::Protocol(format!("decode manifest dto: {e}")))?;
    let manifest = dto.into_validated_manifest(None)?;
    if manifest.chunk_count > MAX_WIRE_OFFER_CHUNKS {
        return Err(TransferError::BudgetExceeded(format!(
            "chunk_count {} exceeds wire offer cap {MAX_WIRE_OFFER_CHUNKS}",
            manifest.chunk_count
        )));
    }
    evict_idle_sessions(sessions).await;

    // RSI #16: Atomically reserve `transfer_id` under lock BEFORE reading hash batches or touching disk!
    let tid = manifest.transfer_id.clone();
    {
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
        guard.insert(
            tid.clone(),
            SessionSlot::Reserving {
                started_at: Instant::now(),
                owner_actor: owner_actor.clone(),
            },
        );
    }
    let mut reserve_guard = SlotCleanupGuard::new(Arc::clone(sessions), tid.clone());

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

    let root_owned = dest_root.to_path_buf();
    let actor_owned = owner_actor.clone();
    let (receiver, plan) = tokio::task::spawn_blocking(move || match actor_owned.as_deref() {
        Some(actor) => {
            TransferPartReceiver::prepare_for_actor(&root_owned, actor, manifest, hashes)
        }
        None => TransferPartReceiver::prepare(&root_owned, manifest, hashes),
    })
    .await
    .map_err(|e| TransferError::Protocol(format!("prepare join error: {e}")))??;

    let sess_arc = ActiveSessionHandle::new(ActiveReceiverSession {
        receiver,
        in_progress_hashers: HashMap::new(),
        last_activity: Instant::now(),
    });
    let mut guard = sessions
        .lock()
        .map_err(|_| TransferError::Protocol("session lock poisoned".into()))?;
    guard.insert(
        tid.clone(),
        SessionSlot::Active {
            session: Arc::clone(&sess_arc),
            owner_actor: owner_actor.clone(),
        },
    );
    reserve_guard.disarm();
    Ok((tid, owner_actor, sess_arc, plan))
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

    let (sess_arc, _guard) = acquire_active_slice_session(sessions, tid)?;
    let mut sess_guard = sess_arc.inner.lock().await;
    let mut sess_opt = sess_guard.take()?;
    let (returned, out) = tokio::task::spawn_blocking(move || {
        sess_opt.last_activity = Instant::now();
        if !sess_opt.in_progress_hashers.contains_key(&chunk_idx)
            && sess_opt.in_progress_hashers.len() >= MAX_PARALLEL_LANES
        {
            return (sess_opt, Some((chunk_idx, false)));
        }
        let data = &payload[data_start..];
        let entry = sess_opt
            .in_progress_hashers
            .entry(chunk_idx)
            .or_insert_with(|| (blake3::Hasher::new(), 0));
        if slice_off != entry.1
            || sess_opt
                .receiver
                .write_chunk_slice(chunk_idx, slice_off, data)
                .is_err()
        {
            sess_opt.in_progress_hashers.remove(&chunk_idx);
            return (sess_opt, Some((chunk_idx, false)));
        }
        entry.0.update(data);
        entry.1 += data.len();
        if is_last {
            let Some((hasher, _)) = sess_opt.in_progress_hashers.remove(&chunk_idx) else {
                return (sess_opt, None);
            };
            let digest = *hasher.finalize().as_bytes();
            let ok = sess_opt
                .receiver
                .commit_verified_chunk(chunk_idx, digest)
                .is_ok();
            return (sess_opt, Some((chunk_idx, ok)));
        }
        (sess_opt, None)
    })
    .await
    .ok()?;
    *sess_guard = Some(returned);
    out
}
