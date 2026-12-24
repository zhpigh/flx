//! Per-stream 4-lane real-time QoS queue and strict-priority + SWRR/WFQ anti-starvation scheduler.

use std::collections::VecDeque;
use std::fmt;

use flx_core::GuardrailError;
use flx_mesh::encode_hex;

use super::abr::{
    StreamAbrSnapshot, StreamFeedbackInput, StreamFeedbackReceipt, StreamPathState,
    StreamTransportMode,
};
use super::dto::{StreamFrameView, StreamRecvPage, StreamSessionView};
use super::fec_types::StreamFecState;
use super::types::{
    LaneDepths, MAX_FRAMES_PER_LANE, OpaqueStreamPayload, StreamDirection, StreamLane, StreamState,
    WFQ_HIGH_BURST_LIMIT,
};

/// Single queued frame inside a stream lane (redacted `Debug`).
#[derive(Clone)]
pub(super) struct QueuedStreamFrame {
    pub(super) lane: StreamLane,
    pub(super) seq: u64,
    pub(super) direction: StreamDirection,
    pub(super) sender_peer_id: String,
    pub(super) payload: OpaqueStreamPayload,
    pub(super) circle_mac: [u8; 32],
    pub(super) enqueued_at_ms: u64,
    pub(super) expires_at_ms: u64,
}

impl fmt::Debug for QueuedStreamFrame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QueuedStreamFrame")
            .field("lane", &self.lane)
            .field("seq", &self.seq)
            .field("direction", &self.direction)
            .field("sender_peer_id", &self.sender_peer_id)
            .field("payload", &self.payload)
            .field("enqueued_at_ms", &self.enqueued_at_ms)
            .field("expires_at_ms", &self.expires_at_ms)
            .finish()
    }
}

impl QueuedStreamFrame {
    fn into_view(self) -> StreamFrameView {
        let payload_bytes = self.payload.decoded_len();
        StreamFrameView {
            lane: self.lane,
            seq: self.seq,
            direction: self.direction,
            sender_peer_id: self.sender_peer_id,
            payload_b64: self.payload,
            payload_bytes,
            circle_mac: encode_hex(&self.circle_mac),
            enqueued_at_ms: self.enqueued_at_ms,
            expires_at_ms: self.expires_at_ms,
        }
    }
}

/// Active or archived 4-lane stream session.
#[derive(Debug, Clone)]
pub(super) struct StreamSession {
    pub(super) stream_id: String,
    pub(super) circle_id: String,
    pub(super) peer_id: String,
    pub(super) local_peer_id: String,
    pub(super) owner_actor: String,
    pub(super) owner_app: Option<String>,
    pub(super) transport_mode: StreamTransportMode,
    pub(super) fec_enabled: bool,
    pub(super) fec: StreamFecState,
    pub(super) path: StreamPathState,
    pub(super) abr: StreamAbrSnapshot,
    pub(super) require_online: bool,
    pub(super) state: StreamState,
    pub(super) created_at_ms: u64,
    pub(super) updated_at_ms: u64,
    pub(super) expires_at_ms: u64,
    pub(super) roam_epoch: u64,
    pub(super) lanes: [VecDeque<QueuedStreamFrame>; 4],
    pub(super) sent_frames: u64,
    pub(super) received_frames: u64,
    pub(super) dequeued_frames: u64,
    pub(super) dropped_expired: u64,
    pub(super) dropped_overflow: u64,
    pub(super) dropped_stale: u64,
    pub(super) anti_starvation_grants: u64,
    pub(super) consecutive_high: u32,
    pub(super) consecutive_signaling: u32,
    pub(super) rt_deficit: [i32; 2],
    pub(super) close_reason: Option<String>,
}

impl StreamSession {
    pub(super) fn visible_to(&self, owner_filter: Option<&str>) -> bool {
        owner_filter.is_none_or(|o| self.owner_actor == o)
    }

    pub(super) fn lane_depths(&self) -> LaneDepths {
        LaneDepths::from_counts([
            self.lanes[0].len(),
            self.lanes[1].len(),
            self.lanes[2].len(),
            self.lanes[3].len(),
        ])
    }

    pub(super) fn pending_total(&self) -> usize {
        self.lanes.iter().map(VecDeque::len).sum()
    }

    pub(super) fn clear_all_lanes(&mut self) -> usize {
        let count = self.pending_total();
        for q in &mut self.lanes {
            q.clear();
        }
        let _ = self.fec.clear_inflight();
        count
    }

    /// Evict expired frames across all 4 lanes, incrementing `dropped_expired`.
    pub(super) fn purge_expired_frames(&mut self, now_ms: u64) -> u64 {
        let mut evicted = 0u64;
        for q in &mut self.lanes {
            let before = q.len();
            q.retain(|f| f.expires_at_ms > now_ms);
            evicted = evicted.saturating_add((before - q.len()) as u64);
        }
        if evicted > 0 {
            self.dropped_expired = self.dropped_expired.saturating_add(evicted);
        }
        evicted
    }

    /// Enqueue a verified frame into its lane, applying drop-oldest for real-time lanes
    /// (`realtime_av`, `spatial_sensor`) and explicit `CONFLICT` backpressure for reliable
    /// control lanes (`signaling`, `control_tunnel`).
    pub(super) fn enqueue_frame(
        &mut self,
        frame: QueuedStreamFrame,
        now_ms: u64,
    ) -> Result<usize, GuardrailError> {
        self.purge_expired_frames(now_ms);
        let lane = frame.lane;
        let idx = lane.index();
        if self.transport_mode.is_unreliable_lane(lane) {
            while self.lanes[idx].len() >= MAX_FRAMES_PER_LANE {
                let _ = self.lanes[idx].pop_front();
                self.dropped_overflow = self.dropped_overflow.saturating_add(1);
                self.dropped_stale = self.dropped_stale.saturating_add(1);
            }
        } else if self.lanes[idx].len() >= MAX_FRAMES_PER_LANE {
            return Err(GuardrailError::conflict(&format!(
                "lane '{}' full (cap {MAX_FRAMES_PER_LANE}); backpressure applied",
                lane.as_str()
            )));
        }
        match frame.direction {
            StreamDirection::Outbound => {
                self.sent_frames = self.sent_frames.saturating_add(1);
            }
            StreamDirection::Inbound => {
                self.received_frames = self.received_frames.saturating_add(1);
            }
        }
        self.lanes[idx].push_back(frame);
        self.updated_at_ms = now_ms;
        Ok(self.lanes[idx].len())
    }

    /// Purge expired frames and dequeue up to `limit` frames from either one specified lane
    /// or across all 4 lanes via strict-priority + SWRR/WFQ anti-starvation scheduling.
    pub(super) fn dequeue_frames(
        &mut self,
        lane_filter: Option<StreamLane>,
        limit: usize,
        now_ms: u64,
    ) -> StreamRecvPage {
        self.purge_expired_frames(now_ms);
        let mut frames = Vec::with_capacity(limit.min(self.pending_total()));
        for _ in 0..limit {
            let next = match lane_filter {
                Some(lane) => self.lanes[lane.index()].pop_front(),
                None => self.pop_next_wfq(),
            };
            let Some(frame) = next else {
                break;
            };
            self.dequeued_frames = self.dequeued_frames.saturating_add(1);
            frames.push(frame.into_view());
        }
        let has_more = match lane_filter {
            Some(lane) => !self.lanes[lane.index()].is_empty(),
            None => self.pending_total() > 0,
        };
        if !frames.is_empty() {
            self.updated_at_ms = now_ms;
        }
        StreamRecvPage {
            stream_id: self.stream_id.clone(),
            circle_id: self.circle_id.clone(),
            frames,
            lane_depths: self.lane_depths(),
            dropped_expired: self.dropped_expired,
            dropped_overflow: self.dropped_overflow,
            dropped_stale: self.dropped_stale,
            anti_starvation_grants: self.anti_starvation_grants,
            has_more,
        }
    }

    fn pop_next_wfq(&mut self) -> Option<QueuedStreamFrame> {
        let sig_idx = StreamLane::Signaling.index();
        let ctrl_idx = StreamLane::ControlTunnel.index();
        let has_rt = !self.lanes[StreamLane::SpatialSensor.index()].is_empty()
            || !self.lanes[StreamLane::RealtimeAv.index()].is_empty();

        if has_rt && self.consecutive_high >= WFQ_HIGH_BURST_LIMIT {
            self.consecutive_high = 0;
            self.consecutive_signaling = 0;
            self.anti_starvation_grants = self.anti_starvation_grants.saturating_add(1);
            return self.pop_realtime_swrr();
        }

        let has_sig = !self.lanes[sig_idx].is_empty();
        let has_ctrl = !self.lanes[ctrl_idx].is_empty();
        if has_sig && has_ctrl && self.consecutive_signaling >= WFQ_HIGH_BURST_LIMIT {
            self.consecutive_signaling = 0;
            if has_rt {
                self.consecutive_high = self.consecutive_high.saturating_add(1);
            }
            return self.lanes[ctrl_idx].pop_front();
        }
        if has_sig {
            if has_ctrl {
                self.consecutive_signaling = self.consecutive_signaling.saturating_add(1);
            } else {
                self.consecutive_signaling = 0;
            }
            if has_rt {
                self.consecutive_high = self.consecutive_high.saturating_add(1);
            }
            return self.lanes[sig_idx].pop_front();
        }
        if has_ctrl {
            self.consecutive_signaling = 0;
            if has_rt {
                self.consecutive_high = self.consecutive_high.saturating_add(1);
            }
            return self.lanes[ctrl_idx].pop_front();
        }

        self.consecutive_high = 0;
        self.consecutive_signaling = 0;
        self.pop_realtime_swrr()
    }

    fn pop_realtime_swrr(&mut self) -> Option<QueuedStreamFrame> {
        let sp_idx = StreamLane::SpatialSensor.index();
        let av_idx = StreamLane::RealtimeAv.index();
        match (
            !self.lanes[sp_idx].is_empty(),
            !self.lanes[av_idx].is_empty(),
        ) {
            (false, false) => None,
            (true, false) => self.lanes[sp_idx].pop_front(),
            (false, true) => self.lanes[av_idx].pop_front(),
            (true, true) => {
                let w_sp = StreamLane::SpatialSensor.wfq_weight() as i32;
                let w_av = StreamLane::RealtimeAv.wfq_weight() as i32;
                let total = w_sp.saturating_add(w_av);
                self.rt_deficit[0] = self.rt_deficit[0].saturating_add(w_sp);
                self.rt_deficit[1] = self.rt_deficit[1].saturating_add(w_av);
                if self.rt_deficit[0] >= self.rt_deficit[1] {
                    self.rt_deficit[0] = self.rt_deficit[0].saturating_sub(total);
                    self.lanes[sp_idx].pop_front()
                } else {
                    self.rt_deficit[1] = self.rt_deficit[1].saturating_sub(total);
                    self.lanes[av_idx].pop_front()
                }
            }
        }
    }

    /// Apply a link quality probe to update pure-integer EWMA ABR and smoothly switch paths
    /// without dropping stream identity or queued reliable control frames.
    pub(super) fn apply_feedback(
        &mut self,
        input: &StreamFeedbackInput,
        now_ms: u64,
    ) -> StreamFeedbackReceipt {
        self.purge_expired_frames(now_ms);
        self.abr.apply_feedback(input, now_ms);
        let (previous_path, path_switched) = self.path.evaluate_and_switch(input, now_ms);
        self.updated_at_ms = now_ms;
        StreamFeedbackReceipt {
            stream_id: self.stream_id.clone(),
            circle_id: self.circle_id.clone(),
            transport_mode: self.transport_mode,
            previous_path,
            active_path: self.path.active_path,
            path_switched,
            path_switches: self.path.path_switches,
            last_path_switch_ms: self.path.last_path_switch_ms,
            abr: self.abr,
            lane_depths: self.lane_depths(),
        }
    }

    pub(super) fn to_view(&self) -> StreamSessionView {
        StreamSessionView {
            stream_id: self.stream_id.clone(),
            circle_id: self.circle_id.clone(),
            peer_id: self.peer_id.clone(),
            local_peer_id: self.local_peer_id.clone(),
            owner_app: self.owner_app.clone(),
            state: self.state,
            transport_mode: self.transport_mode,
            fec_enabled: self.fec_enabled,
            lane_delivery: self.transport_mode.lane_delivery(),
            active_path: self.path.active_path,
            path_switches: self.path.path_switches,
            last_path_switch_ms: self.path.last_path_switch_ms,
            abr: self.abr,
            require_online: self.require_online,
            created_at_ms: self.created_at_ms,
            updated_at_ms: self.updated_at_ms,
            expires_at_ms: self.expires_at_ms,
            roam_epoch: self.roam_epoch,
            lane_depths: self.lane_depths(),
            sent_frames: self.sent_frames,
            received_frames: self.received_frames,
            dequeued_frames: self.dequeued_frames,
            dropped_expired: self.dropped_expired,
            dropped_overflow: self.dropped_overflow,
            dropped_stale: self.dropped_stale,
            anti_starvation_grants: self.anti_starvation_grants,
            fec_blocks_encoded: self.fec.blocks_encoded,
            fec_blocks_recovered: self.fec.blocks_recovered,
            fec_shards_recovered: self.fec.shards_recovered,
            fec_inflight_blocks: self.fec.inflight_len(),
            close_reason: self.close_reason.clone(),
        }
    }
}
