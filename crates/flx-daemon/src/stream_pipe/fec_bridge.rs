//! Wave 73 FEC block-level erasure coding & bounded reassembly bridge for `sovereign.stream.v1`.
//!
//! 100% reuses `flx_mesh::fec::{RealtimeFecCodec, RealtimeFecProfile}` with strict anti-OOM caps
//! (`MAX_FEC_BLOCKS = 16`, `1 <= k <= 16`, `0 <= m <= 8`, single shard `<= 65_536 B`), real
//! domain-separated `CircleManager` MAC verification, `sender_peer_id` binding, `expires_at_ms`
//! clamping, revocation cleanup, and zero payload logging.

use std::collections::BTreeMap;

use flx_core::GuardrailError;
use flx_mesh::{CircleManager, RealtimeFecCodec, RealtimeFecProfile, encode_hex};
use tokio::sync::RwLock;

use crate::handlers_wave8::now_unix_ms;
use crate::sync_pipe::{encode_standard_base64, validate_peer_id};

use super::StreamPipeManager;
use super::codec::clamp_frame_deadline_ms;
use super::fec_types::{
    FecMacFields, PendingFecBlock, compute_fec_mac_input, pack_length_prefixed_shards,
    unpack_length_prefixed_frames, validate_recover_shards,
};
use super::send_ops::{SessionBinding, check_circle_active_peer, resolve_fec_sender};
use super::session::StreamSession;
use super::state::StreamPipeInner;
use super::types::MAX_FRAME_MAX_AGE_MS;

pub use super::fec_types::{
    DEFAULT_FEC_MAX_AGE_MS, FecEncodedShard, FecRecoverShardInput, MAX_FEC_BLOCKS,
    MAX_FEC_FRAME_BYTES, MAX_FEC_SHARDS_PER_BLOCK, StreamFecEncodeInput, StreamFecEncodeReceipt,
    StreamFecRecoverInput, StreamFecRecoverReceipt,
};

fn load_fec_binding(
    st: &mut StreamPipeInner,
    stream_id: &str,
    owner_filter: Option<&str>,
    now_ms: u64,
    step: &str,
) -> Result<(SessionBinding, u16), GuardrailError> {
    st.purge_expired_streams(now_ms);
    let Some(s) = st.active.get(stream_id) else {
        return Err(st.classify_inactive(stream_id, owner_filter, step));
    };
    if !s.visible_to(owner_filter) {
        return Err(GuardrailError::not_found(stream_id));
    }
    if st.revoked_peers.contains(&s.peer_id) || st.revoked_peers.contains(&s.local_peer_id) {
        return Err(GuardrailError::unauthorized(step, "stream peer is revoked"));
    }
    if !s.fec_enabled {
        return Err(GuardrailError::conflict(
            "FEC is disabled on this stream session",
        ));
    }
    Ok((
        SessionBinding {
            circle_id: s.circle_id.clone(),
            peer_id: s.peer_id.clone(),
            local_peer_id: s.local_peer_id.clone(),
            require_online: s.require_online,
            expires_at_ms: s.expires_at_ms,
        },
        s.abr.fec_redundancy_bps,
    ))
}

fn lock_active_after_verify<'a>(
    st: &'a mut StreamPipeInner,
    stream_id: &str,
    binding: &SessionBinding,
    owner_filter: Option<&str>,
    now_ms: u64,
    step: &str,
) -> Result<&'a mut StreamSession, GuardrailError> {
    st.purge_expired_streams(now_ms);
    if st.revoked_peers.contains(&binding.peer_id)
        || st.revoked_peers.contains(&binding.local_peer_id)
    {
        return Err(GuardrailError::unauthorized(step, "stream peer is revoked"));
    }
    let Some(s) = st.active.get_mut(stream_id) else {
        return Err(GuardrailError::conflict(
            "stream closed or expired before FEC operation completed",
        ));
    };
    if !s.visible_to(owner_filter) {
        return Err(GuardrailError::not_found(stream_id));
    }
    Ok(s)
}

impl StreamPipeManager {
    /// Encode `1..=16` opaque frames into `k` systematic data shards + `m` Cauchy parity shards
    /// using `flx_mesh::fec::RealtimeFecCodec`, auto-selecting `(k, m)` from stream ABR
    /// `fec_redundancy_bps` when not explicitly overridden.
    pub async fn fec_encode(
        &self,
        circles: &RwLock<CircleManager>,
        local_peer_id: &str,
        owner_filter: Option<&str>,
        input: StreamFecEncodeInput,
    ) -> Result<StreamFecEncodeReceipt, GuardrailError> {
        let local_id = validate_peer_id(local_peer_id, "local_peer_id")?;
        let now_ms = now_unix_ms();

        let (binding, abr_fec_bps, block_id) = {
            let mut st = self.inner.write().await;
            let (b, bps) = load_fec_binding(
                &mut st,
                &input.stream_id,
                owner_filter,
                now_ms,
                "stream.fec_encode",
            )?;
            let bid = st
                .active
                .get_mut(&input.stream_id)
                .expect("active stream")
                .fec
                .alloc_block_id(input.block_id);
            (b, bps, bid)
        };

        if binding.local_peer_id != local_id
            || input
                .sender_peer_id
                .as_deref()
                .is_some_and(|s| s != binding.local_peer_id)
        {
            return Err(GuardrailError::unauthorized(
                "stream.fec_encode",
                "outbound sender_peer_id must match local_peer_id",
            ));
        }

        let k = input.frames.len();
        let profile = match (input.parity_shards, input.redundancy_bps) {
            (Some(m), None) => RealtimeFecProfile::new(k, m),
            (None, Some(bps)) => RealtimeFecProfile::from_redundancy_bps(k, bps),
            (None, None) => RealtimeFecProfile::from_redundancy_bps(k, abr_fec_bps),
            (Some(_), Some(_)) => {
                return Err(GuardrailError::invalid_argument(
                    "parity_shards",
                    "specify at most one of parity_shards or redundancy_bps",
                ));
            }
        }
        .map_err(|e| GuardrailError::invalid_argument("fec", &e.to_string()))?;

        let (data_shards, shard_bytes) = pack_length_prefixed_shards(&input.frames)?;
        let refs: Vec<&[u8]> = data_shards.iter().map(Vec::as_slice).collect();
        let parity_shards = RealtimeFecCodec::new(profile)
            .encode_parity(&refs)
            .map_err(|e| GuardrailError::invalid_argument("fec", &e.to_string()))?;

        let raw_exp = input.expires_at_ms.unwrap_or_else(|| {
            now_ms.saturating_add(input.max_age_ms.unwrap_or(DEFAULT_FEC_MAX_AGE_MS))
        });
        let clamped_exp = clamp_frame_deadline_ms(
            raw_exp,
            now_ms,
            binding.expires_at_ms,
            input.max_age_ms.unwrap_or(MAX_FRAME_MAX_AGE_MS),
        );
        if clamped_exp <= now_ms {
            return Err(GuardrailError::conflict("FEC block already expired"));
        }

        let shards = {
            let c = circles.read().await;
            check_circle_active_peer(&c, &binding, "stream.fec_encode")?;
            let mut encoded = Vec::with_capacity(profile.total_shards());
            for (idx, raw) in data_shards.iter().chain(parity_shards.iter()).enumerate() {
                let b64 = encode_standard_base64(raw);
                let mac_in = compute_fec_mac_input(&FecMacFields {
                    circle_id: &binding.circle_id,
                    stream_id: &input.stream_id,
                    sender_peer_id: &binding.local_peer_id,
                    payload_b64: &b64,
                    block_id,
                    shard_index: idx,
                    data_shards: profile.data_shards,
                    parity_shards: profile.parity_shards,
                    expires_at_ms: clamped_exp,
                });
                let mac = c
                    .authenticate_circle_frame(&binding.circle_id, &mac_in)
                    .map_err(|e| GuardrailError::conflict(&e.to_string()))?;
                encoded.push(FecEncodedShard {
                    shard_index: idx,
                    is_parity: idx >= profile.data_shards,
                    payload_b64: b64,
                    payload_bytes: raw.len(),
                    circle_mac: encode_hex(&mac),
                });
            }
            encoded
        };

        let mut st = self.inner.write().await;
        let s = lock_active_after_verify(
            &mut st,
            &input.stream_id,
            &binding,
            owner_filter,
            now_ms,
            "stream.fec_encode",
        )?;
        s.fec.blocks_encoded = s.fec.blocks_encoded.saturating_add(1);
        s.updated_at_ms = now_ms;
        Ok(StreamFecEncodeReceipt {
            stream_id: s.stream_id.clone(),
            circle_id: s.circle_id.clone(),
            peer_id: s.peer_id.clone(),
            sender_peer_id: binding.local_peer_id,
            block_id,
            data_shards: profile.data_shards,
            parity_shards: profile.parity_shards,
            total_shards: profile.total_shards(),
            shard_bytes,
            redundancy_bps: profile.redundancy_bps,
            expires_at_ms: clamped_exp,
            fec_blocks_encoded: s.fec.blocks_encoded,
            shards,
        })
    }

    /// Verify authenticated FEC shards, buffer incomplete blocks up to `MAX_FEC_BLOCKS = 16`
    /// (evicting oldest when full), and reconstruct all `k` original frames byte-for-byte once
    /// `>= k` distinct shards arrive.
    pub async fn fec_recover(
        &self,
        circles: &RwLock<CircleManager>,
        local_peer_id: &str,
        owner_filter: Option<&str>,
        input: StreamFecRecoverInput,
    ) -> Result<StreamFecRecoverReceipt, GuardrailError> {
        let local_id = validate_peer_id(local_peer_id, "local_peer_id")?;
        let profile = RealtimeFecProfile::new(input.data_shards, input.parity_shards)
            .map_err(|e| GuardrailError::invalid_argument("fec", &e.to_string()))?;
        let shard_len = validate_recover_shards(&input, profile.total_shards())?;

        let now_ms = now_unix_ms();
        let (binding, _) = {
            let mut st = self.inner.write().await;
            load_fec_binding(
                &mut st,
                &input.stream_id,
                owner_filter,
                now_ms,
                "stream.fec_recover",
            )?
        };
        let expected_sender = resolve_fec_sender(&binding, &local_id, &input)?;
        let raw_exp = input.expires_at_ms.unwrap_or(binding.expires_at_ms);
        let clamped_exp = clamp_frame_deadline_ms(
            raw_exp,
            now_ms,
            binding.expires_at_ms,
            input.max_age_ms.unwrap_or(MAX_FRAME_MAX_AGE_MS),
        );
        if clamped_exp <= now_ms {
            return Err(GuardrailError::conflict("FEC block already expired"));
        }

        {
            let c = circles.read().await;
            check_circle_active_peer(&c, &binding, "stream.fec_recover")?;
            for sh in &input.shards {
                let mac_in = compute_fec_mac_input(&FecMacFields {
                    circle_id: &binding.circle_id,
                    stream_id: &input.stream_id,
                    sender_peer_id: expected_sender,
                    payload_b64: &sh.payload_b64,
                    block_id: input.block_id,
                    shard_index: sh.shard_index,
                    data_shards: profile.data_shards,
                    parity_shards: profile.parity_shards,
                    expires_at_ms: raw_exp,
                });
                if !c.verify_circle_frame(&binding.circle_id, &mac_in, &sh.circle_mac) {
                    return Err(GuardrailError::unauthorized(
                        "stream.fec_recover",
                        "FEC shard circle_mac verification failed",
                    ));
                }
            }
        }

        let mut st = self.inner.write().await;
        let s = lock_active_after_verify(
            &mut st,
            &input.stream_id,
            &binding,
            owner_filter,
            now_ms,
            "stream.fec_recover",
        )?;
        s.fec.purge_expired(now_ms);
        let block_key = (expected_sender.to_string(), input.block_id);
        if !s.fec.inflight.contains_key(&block_key) {
            s.fec.evict_oldest_if_full();
            s.fec.inflight.insert(
                block_key.clone(),
                PendingFecBlock {
                    sender_peer_id: expected_sender.to_string(),
                    data_shards: profile.data_shards,
                    parity_shards: profile.parity_shards,
                    shard_len,
                    created_at_ms: now_ms,
                    expires_at_ms: clamped_exp,
                    shards: BTreeMap::new(),
                },
            );
        }
        let block = s.fec.inflight.get_mut(&block_key).expect("block");
        if block.sender_peer_id != expected_sender
            || block.data_shards != profile.data_shards
            || block.parity_shards != profile.parity_shards
            || block.shard_len != shard_len
        {
            return Err(GuardrailError::invalid_argument(
                "block_id",
                "shard geometry does not match existing inflight FEC block",
            ));
        }
        for sh in input.shards {
            block
                .shards
                .entry(sh.shard_index)
                .or_insert(sh.payload_bytes);
        }
        let received_shards = block.shards.len();
        let (recovered, missing_data_shards, frames_b64) = if received_shards >= profile.data_shards
        {
            let done = s.fec.inflight.remove(&block_key).expect("block");
            let missing = (0..profile.data_shards)
                .filter(|i| !done.shards.contains_key(i))
                .count();
            let refs: Vec<(usize, &[u8])> = done
                .shards
                .iter()
                .map(|(&i, b)| (i, b.as_slice()))
                .collect();
            let decoded = RealtimeFecCodec::new(profile)
                .decode_shards(&refs)
                .map_err(|e| GuardrailError::conflict(&e.to_string()))?;
            let frames = unpack_length_prefixed_frames(&decoded)?;
            s.fec.blocks_recovered = s.fec.blocks_recovered.saturating_add(1);
            s.fec.shards_recovered = s.fec.shards_recovered.saturating_add(missing as u64);
            (true, missing, frames)
        } else {
            (false, 0, Vec::new())
        };
        s.updated_at_ms = now_ms;
        Ok(StreamFecRecoverReceipt {
            stream_id: s.stream_id.clone(),
            circle_id: s.circle_id.clone(),
            peer_id: s.peer_id.clone(),
            sender_peer_id: expected_sender.to_string(),
            block_id: input.block_id,
            data_shards: profile.data_shards,
            parity_shards: profile.parity_shards,
            recovered,
            received_shards,
            needed_shards: if recovered {
                0
            } else {
                profile.data_shards.saturating_sub(received_shards)
            },
            missing_data_shards,
            frames_b64,
            fec_blocks_recovered: s.fec.blocks_recovered,
            fec_shards_recovered: s.fec.shards_recovered,
            inflight_blocks: s.fec.inflight_len(),
        })
    }
}
