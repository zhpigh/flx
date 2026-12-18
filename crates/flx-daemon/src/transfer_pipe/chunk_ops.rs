//! Chunk reservation, commit, and single-winner finalization helpers for `TransferPipeManager`.

use std::path::PathBuf;
use std::sync::Arc;

use constant_time_eq::constant_time_eq;
use flx_core::GuardrailError;
use flx_mesh::{CircleManager, expected_chunk_len};
use tokio::sync::Mutex;

use crate::handlers_wave8::now_unix_ms;

use super::codec::{
    ChunkMacFields, clamp_expires_at_ms, compute_chunk_mac_input, compute_missing_ranges,
};
use super::fs_io::PreparedDestPaths;
use super::offer_ops::{require_enabled_circle, require_online_circle_peer};
use super::state::TransferPipeInner;
use super::types::{PipeTransferState, TransferChunkInput, TransferChunkReceipt};

pub(super) async fn hash_chunk_payload(data: Vec<u8>) -> Result<(Vec<u8>, String), GuardrailError> {
    if data.len() >= 16 * 1024 {
        flx_core::spawn_blocking_boxed(move || {
            let sha = super::codec::sha256_hex(&data);
            (data, sha)
        })
        .await
        .map_err(|e| GuardrailError::conflict(&format!("chunk hash task failed: {e}")))
    } else {
        let sha = super::codec::sha256_hex(&data);
        Ok((data, sha))
    }
}

pub(super) fn flatten_io_join<T>(
    res: Result<Result<T, GuardrailError>, tokio::task::JoinError>,
    label: &str,
) -> Result<T, GuardrailError> {
    match res {
        Ok(inner) => inner,
        Err(e) => Err(GuardrailError::conflict(&format!("{label}: {e}"))),
    }
}

/// RAII drop guard ensuring a reserved `in_flight_chunks` slot is unconditionally released
/// even if `spawn_blocking` returns `JoinError` or the enclosing `put_chunk` future is canceled.
pub(super) struct InFlightChunkGuard {
    inner: Arc<Mutex<TransferPipeInner>>,
    transfer_id: String,
    chunk_index: u32,
    armed: bool,
}

impl InFlightChunkGuard {
    pub(super) fn new(
        inner: Arc<Mutex<TransferPipeInner>>,
        transfer_id: String,
        chunk_index: u32,
    ) -> Self {
        Self {
            inner,
            transfer_id,
            chunk_index,
            armed: true,
        }
    }

    pub(super) fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for InFlightChunkGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        if let Ok(mut st) = self.inner.try_lock() {
            if let Some(s) = st.active.get_mut(&self.transfer_id) {
                s.in_flight_chunks.remove(&self.chunk_index);
            }
            return;
        }
        let inner = Arc::clone(&self.inner);
        let transfer_id = std::mem::take(&mut self.transfer_id);
        let chunk_index = self.chunk_index;
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(async move {
                let mut st = inner.lock().await;
                if let Some(s) = st.active.get_mut(&transfer_id) {
                    s.in_flight_chunks.remove(&chunk_index);
                }
            });
        }
    }
}

#[derive(Debug)]
pub(super) enum ChunkPlan {
    Duplicate(TransferChunkReceipt),
    Write(PathBuf),
}

pub(super) enum PostChunk {
    Done(TransferChunkReceipt),
    Finalize(FinalizeJob),
}

pub(super) struct FinalizeJob {
    pub(super) transfer_id: String,
    pub(super) chunk_index: u32,
    pub(super) offset: u64,
    pub(super) chunk_bytes: usize,
    pub(super) total_bytes: u64,
    pub(super) file_sha256: String,
    pub(super) overwrite: bool,
    pub(super) dest: PreparedDestPaths,
}

pub(super) fn reserve_chunk_under_lock(
    st: &mut TransferPipeInner,
    circles: &CircleManager,
    local_peer_id: &str,
    owner_filter: Option<&str>,
    input: &TransferChunkInput,
    observed_sha: &str,
    now_ms: u64,
) -> Result<ChunkPlan, GuardrailError> {
    let Some(s) = st.active.get(&input.transfer_id) else {
        return Err(GuardrailError::not_found(&input.transfer_id));
    };
    if !s.visible_to(owner_filter) {
        return Err(GuardrailError::not_found(&input.transfer_id));
    }
    if s.state != PipeTransferState::Active {
        return Err(GuardrailError::conflict(
            "transfer must be accepted (active) before receiving chunks",
        ));
    }
    if let Some(ref input_sender) = input.sender_peer_id
        && input_sender != &s.sender_peer_id
    {
        return Err(GuardrailError::unauthorized(
            "transfer.chunk",
            "sender_peer_id does not match transfer session sender",
        ));
    }
    let sender = s.sender_peer_id.as_str();
    if st.revoked_peers.contains(&s.peer_id) || st.revoked_peers.contains(sender) {
        return Err(GuardrailError::unauthorized(
            "transfer.chunk",
            "transfer peer is revoked",
        ));
    }
    let circle = require_enabled_circle(circles, &s.circle_id)?;
    require_online_circle_peer(&circle, &s.peer_id, "transfer.chunk", "target peer")?;
    if sender != local_peer_id {
        require_online_circle_peer(&circle, sender, "transfer.chunk", "sender peer")?;
    }

    let raw_exp = input.expires_at_ms.unwrap_or(s.expires_at_ms);
    let mac_in = compute_chunk_mac_input(&ChunkMacFields {
        circle_id: &s.circle_id,
        transfer_id: &s.transfer_id,
        sender_peer_id: sender,
        chunk_index: input.chunk_index,
        offset: input.offset,
        len: input.data.len() as u32,
        chunk_sha256: &input.chunk_sha256,
        expires_at_ms: raw_exp,
    });
    if !circles.verify_circle_frame(&s.circle_id, &mac_in, &input.circle_mac) {
        return Err(GuardrailError::unauthorized(
            "transfer.chunk",
            "chunk circle_mac verification failed",
        ));
    }
    if clamp_expires_at_ms(raw_exp, now_ms) <= now_ms {
        return Err(GuardrailError::conflict("chunk frame already expired"));
    }
    if input.chunk_index >= s.total_chunks {
        return Err(GuardrailError::invalid_argument(
            "chunk_index",
            "chunk_index out of bounds",
        ));
    }
    let expected_off = (input.chunk_index as u64)
        .checked_mul(s.chunk_size as u64)
        .ok_or_else(|| GuardrailError::invalid_argument("offset", "offset overflow"))?;
    if input.offset != expected_off {
        return Err(GuardrailError::invalid_argument(
            "offset",
            "offset does not match chunk_index * chunk_size",
        ));
    }
    let exp_len = expected_chunk_len(s.total_bytes, s.chunk_size, input.chunk_index);
    if input.data.len() != exp_len {
        return Err(GuardrailError::invalid_argument(
            "data_b64",
            &format!("chunk length {} != expected {exp_len}", input.data.len()),
        ));
    }
    if !constant_time_eq(observed_sha.as_bytes(), input.chunk_sha256.as_bytes()) {
        return Err(GuardrailError::invalid_argument(
            "chunk_sha256",
            "chunk SHA-256 digest mismatch",
        ));
    }
    if s.bitmap.is_set(input.chunk_index) {
        return Ok(ChunkPlan::Duplicate(TransferChunkReceipt {
            transfer_id: s.transfer_id.clone(),
            chunk_index: input.chunk_index,
            offset: input.offset,
            chunk_bytes: input.data.len(),
            duplicate: true,
            received_chunks: s.bitmap.completed_count(),
            total_chunks: s.total_chunks,
            received_bytes: s.received_bytes,
            total_bytes: s.total_bytes,
            state: s.state,
            completed: false,
            chunk_bitmap: s.bitmap.to_base64url(),
            missing_ranges: compute_missing_ranges(&s.bitmap),
            final_file_name: None,
        }));
    }
    if s.finalizing || s.accepting {
        return Err(GuardrailError::conflict("transfer is finalizing"));
    }
    if s.in_flight_chunks.contains(&input.chunk_index) {
        return Err(GuardrailError::conflict("chunk is already in flight"));
    }
    if s.in_flight_chunks.len() >= s.max_inflight_chunks {
        return Err(GuardrailError::conflict(
            "maximum concurrent chunks in flight reached",
        ));
    }
    let part_path = s
        .dest
        .as_ref()
        .ok_or_else(|| GuardrailError::conflict("missing receiver storage"))?
        .part_path
        .clone();
    st.active
        .get_mut(&input.transfer_id)
        .expect("active session")
        .in_flight_chunks
        .insert(input.chunk_index);
    Ok(ChunkPlan::Write(part_path))
}

pub(super) fn commit_chunk_under_lock(
    st: &mut TransferPipeInner,
    transfer_id: &str,
    chunk_index: u32,
    offset: u64,
    chunk_bytes: usize,
    write_res: Result<(), GuardrailError>,
) -> (Result<PostChunk, GuardrailError>, Option<PathBuf>) {
    let Some(s) = st.active.get_mut(transfer_id) else {
        return (
            Err(GuardrailError::conflict(
                "transfer was canceled while chunk was writing",
            )),
            None,
        );
    };
    s.in_flight_chunks.remove(&chunk_index);
    if let Err(err) = write_res {
        return (Err(err), None);
    }
    if s.state != PipeTransferState::Active {
        let stale = if s.in_flight_chunks.is_empty() {
            s.dest.as_ref().map(|d| d.part_path.clone())
        } else {
            None
        };
        return (
            Err(GuardrailError::conflict("transfer is no longer active")),
            stale,
        );
    }
    if !s.bitmap.is_set(chunk_index) {
        let _ = s.bitmap.set(chunk_index);
        s.received_bytes = s.received_bytes.saturating_add(chunk_bytes as u64);
    }
    s.updated_at_ms = now_unix_ms();

    if s.bitmap.is_complete() && !s.finalizing && s.in_flight_chunks.is_empty() {
        s.finalizing = true;
        let dest = s.dest.clone().expect("active transfer has dest");
        return (
            Ok(PostChunk::Finalize(FinalizeJob {
                transfer_id: s.transfer_id.clone(),
                chunk_index,
                offset,
                chunk_bytes,
                total_bytes: s.total_bytes,
                file_sha256: s.file_sha256.clone(),
                overwrite: s.overwrite,
                dest,
            })),
            None,
        );
    }
    (
        Ok(PostChunk::Done(TransferChunkReceipt {
            transfer_id: s.transfer_id.clone(),
            chunk_index,
            offset,
            chunk_bytes,
            duplicate: false,
            received_chunks: s.bitmap.completed_count(),
            total_chunks: s.total_chunks,
            received_bytes: s.received_bytes,
            total_bytes: s.total_bytes,
            state: s.state,
            completed: false,
            chunk_bitmap: s.bitmap.to_base64url(),
            missing_ranges: compute_missing_ranges(&s.bitmap),
            final_file_name: None,
        })),
        None,
    )
}

pub(super) fn finish_finalize_under_lock(
    st: &mut TransferPipeInner,
    job: FinalizeJob,
    fin_res: Result<(), GuardrailError>,
) -> Result<TransferChunkReceipt, GuardrailError> {
    let now_ms = now_unix_ms();
    if !st.active.contains_key(&job.transfer_id) {
        return Err(GuardrailError::conflict(
            "transfer was canceled during finalization",
        ));
    }
    match fin_res {
        Ok(()) => {
            let (snap, _) = st
                .archive_active(&job.transfer_id, PipeTransferState::Completed, None, now_ms)
                .expect("active transfer verified");
            Ok(TransferChunkReceipt {
                transfer_id: snap.transfer_id,
                chunk_index: job.chunk_index,
                offset: job.offset,
                chunk_bytes: job.chunk_bytes,
                duplicate: false,
                received_chunks: snap.bitmap.completed_count(),
                total_chunks: snap.total_chunks,
                received_bytes: snap.received_bytes,
                total_bytes: snap.total_bytes,
                state: PipeTransferState::Completed,
                completed: true,
                chunk_bitmap: snap.bitmap.to_base64url(),
                missing_ranges: Vec::new(),
                final_file_name: Some(snap.file_name),
            })
        }
        Err(err) => {
            let reason = err.diagnostic.clone().unwrap_or_else(|| err.to_string());
            let _ = st.archive_active(
                &job.transfer_id,
                PipeTransferState::Failed,
                Some(reason),
                now_ms,
            );
            Err(err)
        }
    }
}
