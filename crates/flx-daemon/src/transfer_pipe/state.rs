//! Bounded in-memory session state, expiration sweeper, and terminal history ring for
//! the Wave 63 `sovereign.transfer.v1` chunked transfer pipe.

use flx_core::{VecMap, VecSet};
use std::collections::VecDeque;
use std::path::PathBuf;

use flx_core::QosClass;
use flx_mesh::{ChunkBitmap, encode_hex};

use super::codec::compute_missing_ranges;
use super::fs_io::PreparedDestPaths;
use super::types::{MAX_HISTORY_TRANSFERS, PipeTransferState, TransferSessionView};

#[derive(Debug, Clone)]
pub(super) struct PipeSession {
    pub(super) transfer_id: String,
    pub(super) circle_id: String,
    pub(super) peer_id: String,
    pub(super) sender_peer_id: String,
    pub(super) owner_actor: String,
    pub(super) file_name: String,
    pub(super) total_bytes: u64,
    pub(super) chunk_size: u32,
    pub(super) total_chunks: u32,
    pub(super) qos_class: QosClass,
    pub(super) max_inflight_chunks: usize,
    pub(super) file_sha256: String,
    pub(super) bitmap: ChunkBitmap,
    pub(super) received_bytes: u64,
    pub(super) state: PipeTransferState,
    pub(super) overwrite: bool,
    pub(super) created_at_ms: u64,
    pub(super) updated_at_ms: u64,
    pub(super) expires_at_ms: u64,
    pub(super) offer_mac: [u8; 32],
    pub(super) dest: Option<PreparedDestPaths>,
    pub(super) in_flight_chunks: VecSet<u32>,
    pub(super) accepting: bool,
    pub(super) finalizing: bool,
    pub(super) error_reason: Option<String>,
}

impl PipeSession {
    pub(super) fn progress_bps(&self) -> u32 {
        if self.total_bytes == 0 {
            return 10_000;
        }
        let scaled = (self.received_bytes as u128)
            .saturating_mul(10_000)
            .checked_div(self.total_bytes as u128)
            .unwrap_or(0);
        scaled.min(10_000) as u32
    }

    pub(super) fn to_view(&self) -> TransferSessionView {
        TransferSessionView {
            transfer_id: self.transfer_id.clone(),
            circle_id: self.circle_id.clone(),
            peer_id: self.peer_id.clone(),
            sender_peer_id: self.sender_peer_id.clone(),
            file_name: self.file_name.clone(),
            total_bytes: self.total_bytes,
            chunk_size: self.chunk_size,
            total_chunks: self.total_chunks,
            qos_class: self.qos_class,
            max_inflight_chunks: self.max_inflight_chunks,
            received_chunks: self.bitmap.completed_count(),
            received_bytes: self.received_bytes,
            progress_bps: self.progress_bps(),
            file_sha256: self.file_sha256.clone(),
            state: self.state,
            overwrite: self.overwrite,
            created_at_ms: self.created_at_ms,
            updated_at_ms: self.updated_at_ms,
            expires_at_ms: self.expires_at_ms,
            circle_mac: encode_hex(&self.offer_mac),
            chunk_bitmap: self.bitmap.to_base64url(),
            missing_ranges: compute_missing_ranges(&self.bitmap),
            error_reason: self.error_reason.clone(),
        }
    }

    pub(super) fn visible_to(&self, owner_filter: Option<&str>) -> bool {
        owner_filter.is_none_or(|o| self.owner_actor == o)
    }
}

#[derive(Debug, Default)]
pub(super) struct TransferPipeInner {
    pub(super) active: VecMap<String, PipeSession>,
    pub(super) history: VecDeque<PipeSession>,
    pub(super) revoked_peers: VecSet<String>,
}

impl TransferPipeInner {
    pub(super) fn has_transfer_id(&self, transfer_id: &str) -> bool {
        self.active.contains_key(transfer_id)
            || self.history.iter().any(|s| s.transfer_id == transfer_id)
    }

    pub(super) fn push_history(&mut self, mut session: PipeSession) {
        session.in_flight_chunks.clear();
        session.accepting = false;
        session.finalizing = false;
        while self.history.len() >= MAX_HISTORY_TRANSFERS {
            let _ = self.history.pop_front();
        }
        self.history.push_back(session);
    }

    pub(super) fn archive_active(
        &mut self,
        transfer_id: &str,
        next_state: PipeTransferState,
        reason: Option<String>,
        now_ms: u64,
    ) -> Option<(PipeSession, Option<PathBuf>)> {
        let mut s = self.active.remove(transfer_id)?;
        s.state = next_state;
        s.updated_at_ms = now_ms;
        if reason.is_some() {
            s.error_reason = reason;
        }
        let part_path = s.dest.as_ref().map(|d| d.part_path.clone());
        let snapshot = s.clone();
        self.push_history(s);
        Some((snapshot, part_path))
    }

    /// Sweep expired sessions from `active` into `history`, returning `.flx-part.*` paths
    /// to unlink outside the mutex.
    pub(super) fn purge_expired(&mut self, now_ms: u64) -> Vec<PathBuf> {
        let expired_ids: Vec<String> = self
            .active
            .iter()
            .filter(|(_, s)| s.expires_at_ms <= now_ms && !s.finalizing)
            .map(|(id, _)| id.clone())
            .collect();
        let mut to_unlink = Vec::new();
        for id in expired_ids {
            if let Some((_, Some(part))) = self.archive_active(
                &id,
                PipeTransferState::Expired,
                Some("ttl_expired".to_string()),
                now_ms,
            ) {
                to_unlink.push(part);
            }
        }
        to_unlink
    }

    pub(super) fn find_any(
        &self,
        transfer_id: &str,
        owner_filter: Option<&str>,
    ) -> Option<&PipeSession> {
        if let Some(s) = self.active.get(transfer_id)
            && s.visible_to(owner_filter)
        {
            return Some(s);
        }
        self.history
            .iter()
            .rev()
            .find(|s| s.transfer_id == transfer_id && s.visible_to(owner_filter))
    }

    pub(super) fn cancel_transfer(
        &mut self,
        transfer_id: &str,
        owner_filter: Option<&str>,
        reason: Option<String>,
        now_ms: u64,
    ) -> (
        Result<super::types::TransferCancelReceipt, flx_core::GuardrailError>,
        Option<PathBuf>,
        Vec<PathBuf>,
    ) {
        let stale = self.purge_expired(now_ms);
        if let Some(s) = self.active.get(transfer_id) {
            if !s.visible_to(owner_filter) {
                return (
                    Err(flx_core::GuardrailError::not_found(transfer_id)),
                    None,
                    stale,
                );
            }
            if s.finalizing {
                return (
                    Err(flx_core::GuardrailError::conflict(
                        "cannot cancel transfer while finalizing",
                    )),
                    None,
                    stale,
                );
            }
            let (_, part) = self
                .archive_active(
                    transfer_id,
                    PipeTransferState::Canceled,
                    Some(reason.unwrap_or_else(|| "canceled_by_caller".to_string())),
                    now_ms,
                )
                .expect("active session verified");
            return (
                Ok(super::types::TransferCancelReceipt {
                    transfer_id: transfer_id.to_string(),
                    state: PipeTransferState::Canceled,
                    already_terminal: false,
                    part_removed: false,
                }),
                part,
                stale,
            );
        }
        if let Some(h) = self.find_any(transfer_id, owner_filter) {
            return (
                Ok(super::types::TransferCancelReceipt {
                    transfer_id: transfer_id.to_string(),
                    state: h.state,
                    already_terminal: true,
                    part_removed: false,
                }),
                None,
                stale,
            );
        }
        (
            Err(flx_core::GuardrailError::not_found(transfer_id)),
            None,
            stale,
        )
    }
}

#[cfg(test)]
mod tests {
    use flx_core::Actor;
    use flx_i18n::ResponseCode;
    use flx_mesh::CircleManager;

    use super::*;
    use crate::handlers_wave8::now_unix_ms;
    use crate::transfer_pipe::chunk_ops::{ChunkPlan, reserve_chunk_under_lock};
    use crate::transfer_pipe::codec::{ChunkMacFields, sha256_hex, sign_chunk_mac};
    use crate::transfer_pipe::types::{
        MAX_CONCURRENT_CHUNKS_PER_SESSION, OBJECT_STREAM_MAX_INFLIGHT_CHUNKS, TransferChunkInput,
        max_inflight_chunks_for_qos,
    };

    fn make_chunk_input(
        circles: &CircleManager,
        idx: u32,
        data: Vec<u8>,
        csha: &str,
        exp: u64,
    ) -> TransferChunkInput {
        let offset = u64::from(idx) * (data.len() as u64);
        let fields = ChunkMacFields {
            circle_id: "personal",
            transfer_id: "xfer-cap",
            sender_peer_id: "peer-local",
            chunk_index: idx,
            offset,
            len: data.len() as u32,
            chunk_sha256: csha,
            expires_at_ms: exp,
        };
        let mac = sign_chunk_mac(circles, &fields).unwrap();
        TransferChunkInput {
            transfer_id: "xfer-cap".into(),
            chunk_index: idx,
            offset,
            data,
            chunk_sha256: csha.to_string(),
            circle_mac: mac,
            sender_peer_id: Some("peer-local".into()),
            expires_at_ms: Some(exp),
        }
    }

    fn seed_session(qos: QosClass, cap: usize, now_ms: u64, exp: u64) -> PipeSession {
        let total = (cap + 2) as u32;
        let dest = PreparedDestPaths {
            raw_dest_dir: PathBuf::from("/tmp"),
            canon_dest_dir: PathBuf::from("/tmp"),
            part_path: PathBuf::from("/tmp/.flx-part.xfer-cap.1"),
            final_path: PathBuf::from("/tmp/cap.bin"),
        };
        PipeSession {
            transfer_id: "xfer-cap".into(),
            circle_id: "personal".into(),
            peer_id: "peer-recv".into(),
            sender_peer_id: "peer-local".into(),
            owner_actor: "owner".into(),
            file_name: "cap.bin".into(),
            total_bytes: u64::from(total) * 64,
            chunk_size: 64,
            total_chunks: total,
            qos_class: qos,
            max_inflight_chunks: cap,
            file_sha256: sha256_hex(b"meta"),
            bitmap: ChunkBitmap::empty(total).unwrap(),
            received_bytes: 0,
            state: PipeTransferState::Active,
            overwrite: false,
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
            expires_at_ms: exp,
            offer_mac: [0u8; 32],
            dest: Some(dest),
            in_flight_chunks: VecSet::new(),
            accepting: false,
            finalizing: false,
            error_reason: None,
        }
    }

    fn assert_inflight_cap(qos: QosClass, expected_cap: usize) {
        assert_eq!(max_inflight_chunks_for_qos(qos), expected_cap);
        let mut circles = CircleManager::default();
        circles
            .add_peer(
                "personal",
                "peer-recv",
                "mac",
                &Actor::Human("owner".into()),
            )
            .unwrap();
        let now_ms = now_unix_ms();
        let exp = now_ms + 60_000;
        let mut st = TransferPipeInner::default();
        st.active.insert(
            "xfer-cap".into(),
            seed_session(qos, expected_cap, now_ms, exp),
        );
        let data = vec![0x5Au8; 64];
        let csha = sha256_hex(&data);
        for idx in 0..expected_cap as u32 {
            let input = make_chunk_input(&circles, idx, data.clone(), &csha, exp);
            let res = reserve_chunk_under_lock(
                &mut st,
                &circles,
                "peer-local",
                None,
                &input,
                &csha,
                now_ms,
            );
            assert!(matches!(res, Ok(ChunkPlan::Write(_))), "idx={idx} {res:?}");
        }
        let overflow = make_chunk_input(&circles, expected_cap as u32, data, &csha, exp);
        let err = reserve_chunk_under_lock(
            &mut st,
            &circles,
            "peer-local",
            None,
            &overflow,
            &csha,
            now_ms,
        )
        .unwrap_err();
        assert_eq!(err.code, ResponseCode::Conflict);
    }

    #[test]
    fn object_stream_allows_16_inflight_while_bulk_caps_at_8() {
        assert_inflight_cap(QosClass::ObjectStream, OBJECT_STREAM_MAX_INFLIGHT_CHUNKS);
        assert_inflight_cap(QosClass::Bulk, MAX_CONCURRENT_CHUNKS_PER_SESSION);
    }
}
