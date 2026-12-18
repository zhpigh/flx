//! Wave 65 pure L1 4-lane low-latency real-time stream pipe (`sovereign.stream.v1`).
//!
//! Coordinates 4 fixed QoS lanes (`signaling`, `control_tunnel`, `spatial_sensor`, `realtime_av`)
//! with hard OOM caps, drop-oldest anti-bufferbloat on real-time lanes, backpressure on control
//! lanes, mandatory domain-separated `CircleManager` MAC verification, real `local_peer_id`
//! signing, peer revocation cascade, and zero payload parsing or logging.

pub mod abr;
pub mod codec;
pub mod dto;
pub mod fec_bridge;
mod fec_types;
pub mod probe_bridge;
pub(crate) mod rpc_parse;
pub(crate) mod rpc_parse_w73;
mod send_ops;
mod session;
mod state;
pub mod types;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};

use flx_core::GuardrailError;
use flx_mesh::{CircleManager, encode_hex};
use tokio::sync::RwLock;

use crate::handlers_wave8::now_unix_ms;
use crate::sync_pipe::validate_peer_id;

pub use abr::{
    CongestionState, DEFAULT_BITRATE_KBPS, DEFAULT_FEEDBACK_WINDOW_MS, LAN_DIRECT_MAX_RTT_MS,
    LaneDeliveryModes, MAX_BITRATE_KBPS, MAX_FEC_REDUNDANCY_BPS, MAX_FEEDBACK_ACKED_BYTES,
    MAX_FEEDBACK_JITTER_MS, MAX_FEEDBACK_RTT_MS, MAX_FEEDBACK_WINDOW_MS, MAX_LOSS_RATE_BPS,
    MIN_BITRATE_KBPS, StreamAbrSnapshot, StreamActivePath, StreamFeedbackInput,
    StreamFeedbackReceipt, StreamPathState, StreamTransportMode,
};
pub use codec::{
    StreamFrameMacFields, clamp_frame_deadline_ms, clamp_stream_expires_at_ms,
    compute_stream_frame_mac_input, generate_stream_id, sign_stream_frame_mac,
    validate_close_reason, validate_max_age_ms, validate_owner_app, validate_stream_id,
    validate_stream_ttl, verify_stream_frame_mac,
};
pub use dto::{
    StreamCloseReceipt, StreamFrameView, StreamGlobalStatus, StreamOpenInput, StreamRecvPage,
    StreamRecvQuery, StreamSendInput, StreamSendReceipt, StreamSessionView, StreamStatusQuery,
};
pub use fec_bridge::{
    DEFAULT_FEC_MAX_AGE_MS, FecEncodedShard, FecRecoverShardInput, MAX_FEC_BLOCKS,
    MAX_FEC_FRAME_BYTES, MAX_FEC_SHARDS_PER_BLOCK, StreamFecEncodeInput, StreamFecEncodeReceipt,
    StreamFecRecoverInput, StreamFecRecoverReceipt,
};
use fec_types::StreamFecState;
pub use probe_bridge::{
    DEFAULT_STREAM_PROBE_COUNT, DEFAULT_STREAM_PROBE_TIMEOUT_MS, MAX_STREAM_PROBE_COUNT,
    MAX_STREAM_PROBE_TIMEOUT_MS, MIN_STREAM_PROBE_TIMEOUT_MS, StreamProbeInput, StreamProbeReceipt,
    run_stream_udp_probe,
};
use send_ops::{
    SessionBinding, authenticate_or_verify_frame, check_circle_peer, resolve_bound_sender,
};
use session::{QueuedStreamFrame, StreamSession};
use state::StreamPipeInner;
pub use types::{
    DEFAULT_CONTROL_MAX_AGE_MS, DEFAULT_REALTIME_MAX_AGE_MS, DEFAULT_STREAM_RECV_LIMIT,
    DEFAULT_STREAM_STATUS_LIMIT, DEFAULT_STREAM_TTL_SECS, LaneDepths, MAX_ACTIVE_STREAMS,
    MAX_FRAME_MAX_AGE_MS, MAX_FRAMES_PER_LANE, MAX_HISTORY_STREAMS, MAX_STREAM_B64_LEN,
    MAX_STREAM_PAYLOAD_BYTES, MAX_STREAM_RECV_LIMIT, MAX_STREAM_STATUS_LIMIT, MAX_STREAM_TTL_SECS,
    OpaqueStreamPayload, SCHEMA_SOVEREIGN_STREAM_V1, StreamDirection, StreamLane, StreamState,
    WFQ_HIGH_BURST_LIMIT,
};

/// Single-stream or global status response from `StreamPipeManager::status`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamStatusResult {
    Single(Box<StreamSessionView>),
    Global(StreamGlobalStatus),
}

/// Stateful, bounded, circle-isolated 4-lane real-time stream pipe attached to `DaemonRuntime`.
#[derive(Debug)]
pub struct StreamPipeManager {
    inner: RwLock<StreamPipeInner>,
    allow_loopback_probe: AtomicBool,
}

impl Default for StreamPipeManager {
    fn default() -> Self {
        Self::new()
    }
}

impl StreamPipeManager {
    pub fn new() -> Self {
        Self {
            inner: RwLock::new(StreamPipeInner::default()),
            allow_loopback_probe: AtomicBool::new(false),
        }
    }

    /// Test-only escape hatch allowing `stream.probe` to target loopback (`127.0.0.1` / `::1`).
    pub fn set_allow_loopback_probe_for_test(&self, allow: bool) {
        self.allow_loopback_probe.store(allow, Ordering::Relaxed);
    }

    pub fn allow_loopback_probe(&self) -> bool {
        self.allow_loopback_probe.load(Ordering::Relaxed)
    }

    pub async fn is_peer_revoked(&self, peer_id: &str) -> bool {
        self.inner.read().await.revoked_peers.contains(peer_id)
    }

    /// Permanently revoke `peer_id`: immediately close all active streams involving `peer_id`
    /// and clear all 4 lane buffers.
    pub async fn revoke_peer(&self, peer_id: &str) -> usize {
        let now_ms = now_unix_ms();
        let mut st = self.inner.write().await;
        st.revoked_peers.insert(peer_id.to_string());
        let affected: Vec<String> = st
            .active
            .iter()
            .filter(|(_, s)| s.peer_id == peer_id || s.local_peer_id == peer_id)
            .map(|(id, _)| id.clone())
            .collect();
        let closed = affected.len();
        for id in affected {
            let _ = st.archive_active(
                &id,
                StreamState::Revoked,
                Some("peer_revoked".to_string()),
                now_ms,
            );
        }
        closed
    }

    /// Lightweight `network.roam` hook: purge expired streams & expired frames in the roamed
    /// circle (or globally) and record `roam_epoch` on affected active streams.
    pub async fn on_network_roam(&self, circle_id: Option<&str>, roam_epoch: u64) -> (usize, u64) {
        let now_ms = now_unix_ms();
        let mut st = self.inner.write().await;
        let _ = st.purge_expired_streams(now_ms);
        let mut refreshed_streams = 0usize;
        let mut purged_frames = 0u64;
        for s in st.active.values_mut() {
            if circle_id.is_some_and(|cid| s.circle_id != cid) {
                continue;
            }
            purged_frames = purged_frames.saturating_add(s.purge_expired_frames(now_ms));
            s.roam_epoch = roam_epoch;
            s.updated_at_ms = now_ms;
            refreshed_streams += 1;
        }
        (refreshed_streams, purged_frames)
    }

    /// Open a new 4-lane stream session bound to `(circle_id, peer_id, local_peer_id)`.
    pub async fn open(
        &self,
        circles: &RwLock<CircleManager>,
        local_peer_id: &str,
        owner_actor: &str,
        input: StreamOpenInput,
    ) -> Result<StreamSessionView, GuardrailError> {
        let local_id = validate_peer_id(local_peer_id, "local_peer_id")?;
        check_circle_peer(
            circles,
            &input.circle_id,
            &input.peer_id,
            input.require_online,
            "stream.open",
        )
        .await?;

        let now_ms = now_unix_ms();
        let raw_exp = input
            .expires_at_ms
            .unwrap_or_else(|| now_ms.saturating_add(input.ttl_secs.saturating_mul(1000)));
        let expires_at_ms = clamp_stream_expires_at_ms(raw_exp, now_ms);
        if expires_at_ms <= now_ms {
            return Err(GuardrailError::conflict("stream TTL already expired"));
        }
        let session = StreamSession {
            stream_id: input.stream_id.unwrap_or_else(generate_stream_id),
            circle_id: input.circle_id,
            peer_id: input.peer_id,
            local_peer_id: local_id,
            owner_actor: owner_actor.to_string(),
            owner_app: input.owner_app,
            transport_mode: input.transport_mode,
            fec_enabled: input.fec_enabled,
            fec: StreamFecState::default(),
            path: StreamPathState::default(),
            abr: StreamAbrSnapshot::default(),
            require_online: input.require_online,
            state: StreamState::Open,
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
            expires_at_ms,
            roam_epoch: 0,
            lanes: [
                VecDeque::new(),
                VecDeque::new(),
                VecDeque::new(),
                VecDeque::new(),
            ],
            sent_frames: 0,
            received_frames: 0,
            dequeued_frames: 0,
            dropped_expired: 0,
            dropped_overflow: 0,
            dropped_stale: 0,
            anti_starvation_grants: 0,
            consecutive_high: 0,
            consecutive_signaling: 0,
            rt_deficit: [0; 2],
            close_reason: None,
        };
        let mut st = self.inner.write().await;
        st.insert_open(session, now_ms)
    }

    /// Submit one opaque byte frame onto a stream lane (`outbound` signed by real `local_peer_id`;
    /// `inbound` fail-closed verified with mandatory `circle_mac` and strict `sender_peer_id` binding).
    pub async fn send(
        &self,
        circles: &RwLock<CircleManager>,
        local_peer_id: &str,
        owner_filter: Option<&str>,
        input: StreamSendInput,
    ) -> Result<StreamSendReceipt, GuardrailError> {
        let local_id = validate_peer_id(local_peer_id, "local_peer_id")?;
        let now_ms = now_unix_ms();

        let binding = {
            let mut st = self.inner.write().await;
            st.purge_expired_streams(now_ms);
            let Some(s) = st.active.get(&input.stream_id) else {
                return Err(st.classify_inactive(&input.stream_id, owner_filter, "stream.send"));
            };
            if !s.visible_to(owner_filter) {
                return Err(GuardrailError::not_found(&input.stream_id));
            }
            if st.revoked_peers.contains(&s.peer_id) || st.revoked_peers.contains(&s.local_peer_id)
            {
                return Err(GuardrailError::unauthorized(
                    "stream.send",
                    "stream peer is revoked",
                ));
            }
            SessionBinding {
                circle_id: s.circle_id.clone(),
                peer_id: s.peer_id.clone(),
                local_peer_id: s.local_peer_id.clone(),
                require_online: s.require_online,
                expires_at_ms: s.expires_at_ms,
            }
        };

        let expected_sender = resolve_bound_sender(&binding, &local_id, &input)?;
        let (frame_mac, clamped_deadline) =
            authenticate_or_verify_frame(circles, &binding, expected_sender, &input, now_ms)
                .await?;

        let payload_bytes = input.payload.decoded_len();
        let frame = QueuedStreamFrame {
            lane: input.lane,
            seq: input.seq,
            direction: input.direction,
            sender_peer_id: expected_sender.to_string(),
            payload: input.payload,
            circle_mac: frame_mac,
            enqueued_at_ms: now_ms,
            expires_at_ms: clamped_deadline,
        };
        let mut st = self.inner.write().await;
        st.purge_expired_streams(now_ms);
        if st.revoked_peers.contains(&binding.peer_id)
            || st.revoked_peers.contains(&binding.local_peer_id)
        {
            return Err(GuardrailError::unauthorized(
                "stream.send",
                "stream peer is revoked",
            ));
        }
        let Some(s) = st.active.get_mut(&input.stream_id) else {
            return Err(GuardrailError::conflict(
                "stream was closed or expired before frame enqueue",
            ));
        };
        if !s.visible_to(owner_filter) {
            return Err(GuardrailError::not_found(&input.stream_id));
        }
        let lane_depth = s.enqueue_frame(frame, now_ms)?;
        Ok(StreamSendReceipt {
            stream_id: s.stream_id.clone(),
            circle_id: s.circle_id.clone(),
            peer_id: s.peer_id.clone(),
            sender_peer_id: expected_sender.to_string(),
            lane: input.lane,
            seq: input.seq,
            direction: input.direction,
            payload_bytes,
            circle_mac: encode_hex(&frame_mac),
            expires_at_ms: clamped_deadline,
            lane_depth,
            lane_depths: s.lane_depths(),
            dropped_overflow: s.dropped_overflow,
            dropped_stale: s.dropped_stale,
            dropped_expired: s.dropped_expired,
        })
    }

    /// Dequeue up to `query.limit` non-expired frames across all 4 lanes (strict-priority + WFQ)
    /// or a single requested lane.
    pub async fn recv(
        &self,
        owner_filter: Option<&str>,
        query: StreamRecvQuery,
    ) -> Result<StreamRecvPage, GuardrailError> {
        let now_ms = now_unix_ms();
        let mut st = self.inner.write().await;
        st.purge_expired_streams(now_ms);
        let Some(s) = st.active.get_mut(&query.stream_id) else {
            return Err(st.classify_inactive(&query.stream_id, owner_filter, "stream.recv"));
        };
        if !s.visible_to(owner_filter) {
            return Err(GuardrailError::not_found(&query.stream_id));
        }
        Ok(s.dequeue_frames(query.lane, query.limit, now_ms))
    }

    /// Apply link probe feedback to recompute integer ABR & smoothly switch active path
    /// without dropping stream identity or reliable control lane frames.
    pub async fn feedback(
        &self,
        owner_filter: Option<&str>,
        input: StreamFeedbackInput,
    ) -> Result<StreamFeedbackReceipt, GuardrailError> {
        let now_ms = now_unix_ms();
        let mut st = self.inner.write().await;
        st.purge_expired_streams(now_ms);
        let Some(s) = st.active.get(&input.stream_id) else {
            return Err(st.classify_inactive(&input.stream_id, owner_filter, "stream.feedback"));
        };
        if !s.visible_to(owner_filter) {
            return Err(GuardrailError::not_found(&input.stream_id));
        }
        if st.revoked_peers.contains(&s.peer_id) || st.revoked_peers.contains(&s.local_peer_id) {
            return Err(GuardrailError::unauthorized(
                "stream.feedback",
                "stream peer is revoked",
            ));
        }
        let s = st.active.get_mut(&input.stream_id).expect("active stream");
        Ok(s.apply_feedback(&input, now_ms))
    }

    /// Idempotently close a stream and clear all 4 lane buffers.
    pub async fn close(
        &self,
        stream_id: &str,
        owner_filter: Option<&str>,
        reason: Option<String>,
    ) -> Result<StreamCloseReceipt, GuardrailError> {
        let now_ms = now_unix_ms();
        let mut st = self.inner.write().await;
        st.close_stream(stream_id, owner_filter, reason, now_ms)
    }

    /// Inspect a single stream or bounded global 4-lane telemetry summary.
    pub async fn status(
        &self,
        owner_filter: Option<&str>,
        query: StreamStatusQuery,
    ) -> Result<StreamStatusResult, GuardrailError> {
        let now_ms = now_unix_ms();
        let mut st = self.inner.write().await;
        if let Some(ref sid) = query.stream_id {
            let view = st
                .find_view_mut(sid, owner_filter, now_ms)
                .ok_or_else(|| GuardrailError::not_found(sid))?;
            return Ok(StreamStatusResult::Single(Box::new(view)));
        }
        Ok(StreamStatusResult::Global(st.global_status(
            owner_filter,
            query.circle_id.as_deref(),
            query.limit,
            now_ms,
        )))
    }
}
