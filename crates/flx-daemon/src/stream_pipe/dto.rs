//! Request, receipt, frame view, and status DTOs for the Wave 65 `sovereign.stream.v1` pipe.
//!
//! All structures carrying opaque payloads implement redacted `Debug`.

use std::fmt;

use serde::Serialize;

use super::abr::{LaneDeliveryModes, StreamAbrSnapshot, StreamActivePath, StreamTransportMode};
use super::types::{LaneDepths, OpaqueStreamPayload, StreamDirection, StreamLane, StreamState};

/// Validated input for `stream.open`.
#[derive(Debug, Clone)]
pub struct StreamOpenInput {
    pub peer_id: String,
    pub circle_id: String,
    pub stream_id: Option<String>,
    pub owner_app: Option<String>,
    pub ttl_secs: u64,
    pub expires_at_ms: Option<u64>,
    pub require_online: bool,
    pub transport_mode: StreamTransportMode,
    pub fec_enabled: bool,
}

/// Validated input for `stream.send` (redacted `Debug`).
#[derive(Clone)]
pub struct StreamSendInput {
    pub stream_id: String,
    pub lane: StreamLane,
    pub seq: u64,
    pub payload: OpaqueStreamPayload,
    pub circle_mac: Option<[u8; 32]>,
    pub sender_peer_id: Option<String>,
    pub max_age_ms: Option<u64>,
    pub expires_at_ms: Option<u64>,
    pub direction: StreamDirection,
}

impl fmt::Debug for StreamSendInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamSendInput")
            .field("stream_id", &self.stream_id)
            .field("lane", &self.lane)
            .field("seq", &self.seq)
            .field("payload", &self.payload)
            .field("has_circle_mac", &self.circle_mac.is_some())
            .field("sender_peer_id", &self.sender_peer_id)
            .field("max_age_ms", &self.max_age_ms)
            .field("expires_at_ms", &self.expires_at_ms)
            .field("direction", &self.direction)
            .finish()
    }
}

/// Validated query for `stream.recv`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamRecvQuery {
    pub stream_id: String,
    pub lane: Option<StreamLane>,
    pub limit: usize,
}

/// Validated query for `stream.status`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamStatusQuery {
    pub stream_id: Option<String>,
    pub circle_id: Option<String>,
    pub limit: usize,
}

/// Frame returned by `stream.recv` (redacted `Debug`).
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct StreamFrameView {
    pub lane: StreamLane,
    pub seq: u64,
    pub direction: StreamDirection,
    pub sender_peer_id: String,
    pub payload_b64: OpaqueStreamPayload,
    pub payload_bytes: usize,
    pub circle_mac: String,
    pub enqueued_at_ms: u64,
    pub expires_at_ms: u64,
}

impl fmt::Debug for StreamFrameView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamFrameView")
            .field("lane", &self.lane)
            .field("seq", &self.seq)
            .field("direction", &self.direction)
            .field("sender_peer_id", &self.sender_peer_id)
            .field("payload_b64", &self.payload_b64)
            .field("payload_bytes", &self.payload_bytes)
            .field("enqueued_at_ms", &self.enqueued_at_ms)
            .field("expires_at_ms", &self.expires_at_ms)
            .finish()
    }
}

/// Receipt returned by `stream.send`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StreamSendReceipt {
    pub stream_id: String,
    pub circle_id: String,
    pub peer_id: String,
    pub sender_peer_id: String,
    pub lane: StreamLane,
    pub seq: u64,
    pub direction: StreamDirection,
    pub payload_bytes: usize,
    pub circle_mac: String,
    pub expires_at_ms: u64,
    pub lane_depth: usize,
    pub lane_depths: LaneDepths,
    pub dropped_overflow: u64,
    pub dropped_stale: u64,
    pub dropped_expired: u64,
}

/// Page returned by `stream.recv`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StreamRecvPage {
    pub stream_id: String,
    pub circle_id: String,
    pub frames: Vec<StreamFrameView>,
    pub lane_depths: LaneDepths,
    pub dropped_expired: u64,
    pub dropped_overflow: u64,
    pub dropped_stale: u64,
    pub anti_starvation_grants: u64,
    pub has_more: bool,
}

/// Receipt returned by `stream.close`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StreamCloseReceipt {
    pub stream_id: String,
    pub state: StreamState,
    pub already_closed: bool,
    pub cleared_frames: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Snapshot view of a single stream session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StreamSessionView {
    pub stream_id: String,
    pub circle_id: String,
    pub peer_id: String,
    pub local_peer_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_app: Option<String>,
    pub state: StreamState,
    pub transport_mode: StreamTransportMode,
    pub fec_enabled: bool,
    pub lane_delivery: LaneDeliveryModes,
    pub active_path: StreamActivePath,
    pub path_switches: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_path_switch_ms: Option<u64>,
    pub abr: StreamAbrSnapshot,
    pub require_online: bool,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    pub expires_at_ms: u64,
    pub roam_epoch: u64,
    pub lane_depths: LaneDepths,
    pub sent_frames: u64,
    pub received_frames: u64,
    pub dequeued_frames: u64,
    pub dropped_expired: u64,
    pub dropped_overflow: u64,
    pub dropped_stale: u64,
    pub anti_starvation_grants: u64,
    pub fec_blocks_encoded: u64,
    pub fec_blocks_recovered: u64,
    pub fec_shards_recovered: u64,
    pub fec_inflight_blocks: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub close_reason: Option<String>,
}

/// Global/filtered status summary returned by `stream.status` when `stream_id` is omitted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StreamGlobalStatus {
    pub active_streams: usize,
    pub history_streams: usize,
    pub revoked_peers_count: usize,
    pub lane_depths: LaneDepths,
    pub total_sent_frames: u64,
    pub total_received_frames: u64,
    pub total_dequeued_frames: u64,
    pub total_dropped_expired: u64,
    pub total_dropped_overflow: u64,
    pub total_dropped_stale: u64,
    pub has_more: bool,
    pub streams: Vec<StreamSessionView>,
}
