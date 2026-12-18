//! Wave 63 pure L1 `sovereign.transfer.v1` resumable chunked byte-stream transfer pipe.
//!
//! Enforces:
//! - Hard circle isolation, `peer.online`, peer revocation, and mandatory domain-separated
//!   `CircleManager` MAC verification signed with real `local_peer_id` (never `"local"`).
//! - Clamped `expires_at_ms <= now_ms + MAX_TRANSFER_TTL_SECS * 1000`.
//! - Single-winner mutex transitions for concurrent chunk writes and finalization.
//! - `O_NOFOLLOW | O_NONBLOCK` file I/O, `0600` `.flx-part.<transfer_id>.<pid>`, whole-file
//!   SHA-256 verification before atomic publish, and non-blocking cancel/cleanup.

mod chunk_ops;
pub mod codec;
pub mod fs_io;
mod offer_ops;
pub(crate) mod rpc_parse;
mod state;
pub mod types;

use flx_core::GuardrailError;
use flx_mesh::CircleManager;
use tokio::sync::{Mutex, RwLock};

use crate::handlers_wave8::now_unix_ms;

use chunk_ops::{
    ChunkPlan, PostChunk, commit_chunk_under_lock, finish_finalize_under_lock,
    reserve_chunk_under_lock,
};
pub use codec::{
    ChunkMacFields, OfferMacFields, clamp_expires_at_ms, compute_chunk_mac_input,
    compute_missing_ranges, compute_offer_mac_input, decode_chunk_b64, decode_mac_hex, sha256_hex,
    sign_chunk_mac, sign_offer_mac, validate_safe_basename, validate_sha256_hex,
    validate_transfer_geometry, validate_transfer_id_slug, validate_transfer_ttl,
};
pub use fs_io::{InspectedSourceFile, PreparedDestPaths, inspect_source_file};
use offer_ops::{
    build_verified_offer_session, insert_offer_under_lock, prepare_accept_under_lock, unlink_all,
};
use state::{PipeSession, TransferPipeInner};
pub use types::{
    DEFAULT_PIPE_CHUNK_BYTES, DEFAULT_TRANSFER_LIST_LIMIT, DEFAULT_TRANSFER_TTL_SECS,
    MAX_ACTIVE_TRANSFERS, MAX_CHUNKS_PER_TRANSFER, MAX_CONCURRENT_CHUNKS_PER_SESSION,
    MAX_HISTORY_TRANSFERS, MAX_PIPE_CHUNK_B64_LEN, MAX_PIPE_CHUNK_BYTES, MAX_TRANSFER_FILE_BYTES,
    MAX_TRANSFER_LIST_LIMIT, MAX_TRANSFER_TTL_SECS, MIN_PIPE_CHUNK_BYTES, MissingChunkRange,
    OBJECT_STREAM_MAX_INFLIGHT_CHUNKS, PipeTransferState, SCHEMA_SOVEREIGN_TRANSFER_V1,
    TransferAcceptInput, TransferAcceptReceipt, TransferCancelReceipt, TransferChunkInput,
    TransferChunkReceipt, TransferListFilter, TransferListPage, TransferOfferInput,
    TransferSessionView, max_inflight_chunks_for_qos,
};

/// Bounded, circle-isolated resumable chunked byte-stream transfer manager.
#[derive(Debug, Default)]
pub struct TransferPipeManager {
    inner: Mutex<TransferPipeInner>,
}

impl TransferPipeManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Return `(active_count, history_count)` after sweeping expired sessions.
    pub async fn summary_counts(&self) -> (usize, usize) {
        let now_ms = now_unix_ms();
        let (counts, stale) = {
            let mut st = self.inner.lock().await;
            let stale = st.purge_expired(now_ms);
            ((st.active.len(), st.history.len()), stale)
        };
        unlink_all(&stale);
        counts
    }

    /// Revoke a peer permanently, canceling all active transfers involving it and cleaning
    /// up any `.flx-part.*` temp files without awaiting external I/O.
    pub async fn revoke_peer(&self, peer_id: &str) -> usize {
        let now_ms = now_unix_ms();
        let (canceled_count, parts) = {
            let mut st = self.inner.lock().await;
            st.revoked_peers.insert(peer_id.to_string());
            let mut parts = st.purge_expired(now_ms);
            let matching: Vec<String> = st
                .active
                .iter()
                .filter(|(_, s)| s.peer_id == peer_id || s.sender_peer_id == peer_id)
                .map(|(id, _)| id.clone())
                .collect();
            let count = matching.len();
            for id in matching {
                if let Some((_, Some(part))) = st.archive_active(
                    &id,
                    PipeTransferState::Canceled,
                    Some("peer_revoked".to_string()),
                    now_ms,
                ) {
                    parts.push(part);
                }
            }
            (count, parts)
        };
        unlink_all(&parts);
        canceled_count
    }

    /// Clean up all active `.flx-part.*` temp files on daemon shutdown (non-blocking).
    pub async fn shutdown(&self) {
        let now_ms = now_unix_ms();
        let parts = {
            let mut st = self.inner.lock().await;
            let ids: Vec<String> = st.active.keys().cloned().collect();
            let mut parts = Vec::new();
            for id in ids {
                if let Some((_, Some(part))) = st.archive_active(
                    &id,
                    PipeTransferState::Canceled,
                    Some("daemon_shutdown".to_string()),
                    now_ms,
                ) {
                    parts.push(part);
                }
            }
            parts
        };
        unlink_all(&parts);
    }

    /// Initiate a signed `sovereign.transfer.v1` offer inside an enabled circle.
    pub async fn offer(
        &self,
        circles: &RwLock<CircleManager>,
        local_peer_id: &str,
        owner_actor: &str,
        input: TransferOfferInput,
    ) -> Result<TransferSessionView, GuardrailError> {
        let (session, now_ms) =
            build_verified_offer_session(circles, local_peer_id, owner_actor, input).await?;
        let (res, stale) = {
            let mut st = self.inner.lock().await;
            insert_offer_under_lock(&mut st, session, now_ms)
        };
        unlink_all(&stale);
        res
    }

    /// Accept an offered transfer and bind local `dest_dir`, or idempotently resume an active one.
    pub async fn accept(
        &self,
        circles: &RwLock<CircleManager>,
        owner_filter: Option<&str>,
        input: TransferAcceptInput,
    ) -> Result<TransferAcceptReceipt, GuardrailError> {
        let now_ms = now_unix_ms();
        let (prep_res, stale) = {
            let c = circles.read().await;
            let mut st = self.inner.lock().await;
            let stale = st.purge_expired(now_ms);
            let res = prepare_accept_under_lock(&mut st, &c, owner_filter, &input);
            (res, stale)
        };
        unlink_all(&stale);
        let (tid, file_name, existing_canon) = prep_res?;

        let dest_dir = input.dest_dir.clone();
        let overwrite = input.overwrite;
        let create_part = existing_canon.is_none();
        let prepared = tokio::task::spawn_blocking(move || {
            fs_io::prepare_dest_storage(&dest_dir, &tid, &file_name, overwrite, create_part)
        })
        .await
        .map_err(|e| GuardrailError::conflict(&format!("accept io task failed: {e}")))?;

        let mut st = self.inner.lock().await;
        match prepared {
            Err(err) => {
                if let Some(s) = st.active.get_mut(&input.transfer_id) {
                    s.accepting = false;
                }
                Err(err)
            }
            Ok(dest) => {
                let Some(s) = st.active.get_mut(&input.transfer_id) else {
                    drop(st);
                    if create_part {
                        fs_io::remove_part_file_best_effort(&dest.part_path);
                    }
                    return Err(GuardrailError::conflict(
                        "transfer was canceled during accept",
                    ));
                };
                s.accepting = false;
                if let Some(prev_canon) = existing_canon {
                    if dest.canon_dest_dir != prev_canon {
                        return Err(GuardrailError::conflict(
                            "cannot re-accept active transfer with a different dest_dir",
                        ));
                    }
                    return Ok(TransferAcceptReceipt {
                        view: s.to_view(),
                        resumed: true,
                    });
                }
                s.dest = Some(dest);
                s.overwrite = overwrite;
                s.state = PipeTransferState::Active;
                s.updated_at_ms = now_unix_ms();
                Ok(TransferAcceptReceipt {
                    view: s.to_view(),
                    resumed: false,
                })
            }
        }
    }

    /// Verify and write a single opaque chunk; the unique winner that completes the final chunk
    /// verifies whole-file SHA-256 and atomically publishes the destination file.
    pub async fn put_chunk(
        &self,
        circles: &RwLock<CircleManager>,
        local_peer_id: &str,
        owner_filter: Option<&str>,
        mut input: TransferChunkInput,
    ) -> Result<TransferChunkReceipt, GuardrailError> {
        let (data_back, observed_sha) = if input.data.len() >= 16 * 1024 {
            let raw = std::mem::take(&mut input.data);
            tokio::task::spawn_blocking(move || {
                let sha = sha256_hex(&raw);
                (raw, sha)
            })
            .await
            .map_err(|e| GuardrailError::conflict(&format!("chunk hash task failed: {e}")))?
        } else {
            let sha = sha256_hex(&input.data);
            (std::mem::take(&mut input.data), sha)
        };
        input.data = data_back;
        let now_ms = now_unix_ms();
        let (plan, stale) = {
            let c = circles.read().await;
            let mut st = self.inner.lock().await;
            let stale = st.purge_expired(now_ms);
            let res = reserve_chunk_under_lock(
                &mut st,
                &c,
                local_peer_id,
                owner_filter,
                &input,
                &observed_sha,
                now_ms,
            );
            (res, stale)
        };
        unlink_all(&stale);
        let part_path = match plan? {
            ChunkPlan::Duplicate(receipt) => return Ok(receipt),
            ChunkPlan::Write(p) => p,
        };

        let offset = input.offset;
        let data = input.data;
        let chunk_bytes = data.len();
        let write_res = tokio::task::spawn_blocking(move || {
            fs_io::write_chunk_to_part(&part_path, offset, &data)
        })
        .await
        .map_err(|e| GuardrailError::conflict(&format!("chunk io task failed: {e}")))?;

        let (post, stale_part) = {
            let mut st = self.inner.lock().await;
            commit_chunk_under_lock(
                &mut st,
                &input.transfer_id,
                input.chunk_index,
                offset,
                chunk_bytes,
                write_res,
            )
        };
        if let Some(p) = stale_part {
            fs_io::remove_part_file_best_effort(&p);
        }
        let job = match post? {
            PostChunk::Done(receipt) => return Ok(receipt),
            PostChunk::Finalize(job) => job,
        };

        let dest = job.dest.clone();
        let expected_bytes = job.total_bytes;
        let expected_sha = job.file_sha256.clone();
        let overwrite = job.overwrite;
        let fin_res = tokio::task::spawn_blocking(move || {
            fs_io::finalize_part_file(&dest, expected_bytes, &expected_sha, overwrite)
        })
        .await
        .map_err(|e| GuardrailError::conflict(&format!("finalize io task failed: {e}")))?;

        let mut st = self.inner.lock().await;
        finish_finalize_under_lock(&mut st, job, fin_res)
    }

    /// Inspect a single transfer session (active or terminal history).
    pub async fn status(
        &self,
        transfer_id: &str,
        owner_filter: Option<&str>,
    ) -> Result<TransferSessionView, GuardrailError> {
        let now_ms = now_unix_ms();
        let (view, stale) = {
            let mut st = self.inner.lock().await;
            let stale = st.purge_expired(now_ms);
            let view = st
                .find_any(transfer_id, owner_filter)
                .map(PipeSession::to_view);
            (view, stale)
        };
        unlink_all(&stale);
        view.ok_or_else(|| GuardrailError::not_found(transfer_id))
    }

    /// Bounded list query enforcing `.take(limit + 1)` BEFORE cloning views under the mutex.
    pub async fn list(
        &self,
        owner_filter: Option<&str>,
        filter: TransferListFilter,
    ) -> TransferListPage {
        let now_ms = now_unix_ms();
        let (page, stale) = {
            let mut st = self.inner.lock().await;
            let stale = st.purge_expired(now_ms);
            let active_count = st.active.len();
            let history_count = st.history.len();
            let mut matched: Vec<TransferSessionView> = st
                .active
                .values()
                .chain(st.history.iter().rev())
                .filter(|s| s.visible_to(owner_filter))
                .filter(|s| filter.state.is_none_or(|want| s.state == want))
                .filter(|s| {
                    filter
                        .circle_id
                        .as_deref()
                        .is_none_or(|cid| s.circle_id == cid)
                })
                .take(filter.limit.saturating_add(1))
                .map(PipeSession::to_view)
                .collect();
            let has_more = matched.len() > filter.limit;
            matched.truncate(filter.limit);
            (
                TransferListPage {
                    state: filter.state_label,
                    circle_id: filter.circle_id,
                    transfers: matched,
                    has_more,
                    active_count,
                    history_count,
                },
                stale,
            )
        };
        unlink_all(&stale);
        page
    }

    /// Idempotently cancel a transfer and remove its `.flx-part.*` temp file (non-blocking).
    pub async fn cancel(
        &self,
        transfer_id: &str,
        owner_filter: Option<&str>,
        reason: Option<String>,
    ) -> Result<TransferCancelReceipt, GuardrailError> {
        let now_ms = now_unix_ms();
        let (res, part_to_remove, stale) = {
            let mut st = self.inner.lock().await;
            st.cancel_transfer(transfer_id, owner_filter, reason, now_ms)
        };
        unlink_all(&stale);
        let mut receipt = res?;
        if let Some(part) = part_to_remove {
            receipt.part_removed = fs_io::remove_part_file_best_effort(&part);
        }
        Ok(receipt)
    }
}
