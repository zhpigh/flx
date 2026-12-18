//! Bounded stream table, expiry sweeper, revocation cascade, and `.take(limit + 1)` global status.

use flx_core::{VecMap, VecSet};
use std::collections::VecDeque;

use flx_core::GuardrailError;

use super::dto::{StreamCloseReceipt, StreamGlobalStatus, StreamSessionView};
use super::session::StreamSession;
use super::types::{LaneDepths, MAX_ACTIVE_STREAMS, MAX_HISTORY_STREAMS, StreamState};

#[derive(Debug, Default)]
pub(super) struct StreamPipeInner {
    pub(super) active: VecMap<String, StreamSession>,
    pub(super) history: VecDeque<StreamSession>,
    pub(super) revoked_peers: VecSet<String>,
}

impl StreamPipeInner {
    pub(super) fn has_stream_id(&self, stream_id: &str) -> bool {
        self.active.contains_key(stream_id) || self.history.iter().any(|s| s.stream_id == stream_id)
    }

    pub(super) fn archive_active(
        &mut self,
        stream_id: &str,
        next_state: StreamState,
        reason: Option<String>,
        now_ms: u64,
    ) -> Option<(StreamSessionView, usize)> {
        let mut s = self.active.remove(stream_id)?;
        let cleared = s.clear_all_lanes();
        s.state = next_state;
        s.updated_at_ms = now_ms;
        if reason.is_some() {
            s.close_reason = reason;
        }
        let view = s.to_view();
        while self.history.len() >= MAX_HISTORY_STREAMS {
            let _ = self.history.pop_front();
        }
        self.history.push_back(s);
        Some((view, cleared))
    }

    pub(super) fn purge_expired_streams(&mut self, now_ms: u64) -> usize {
        let expired: Vec<String> = self
            .active
            .iter()
            .filter(|(_, s)| s.expires_at_ms <= now_ms)
            .map(|(id, _)| id.clone())
            .collect();
        let count = expired.len();
        for id in expired {
            let _ = self.archive_active(
                &id,
                StreamState::Expired,
                Some("ttl_expired".to_string()),
                now_ms,
            );
        }
        count
    }

    pub(super) fn insert_open(
        &mut self,
        session: StreamSession,
        now_ms: u64,
    ) -> Result<StreamSessionView, GuardrailError> {
        self.purge_expired_streams(now_ms);
        if self.revoked_peers.contains(&session.peer_id) {
            return Err(GuardrailError::unauthorized(
                "stream.open",
                "target peer is revoked",
            ));
        }
        if self.has_stream_id(&session.stream_id) {
            return Err(GuardrailError::invalid_argument(
                "stream_id",
                "duplicate stream_id",
            ));
        }
        if self.active.len() >= MAX_ACTIVE_STREAMS {
            return Err(GuardrailError::conflict(&format!(
                "maximum active streams ({MAX_ACTIVE_STREAMS}) reached"
            )));
        }
        let view = session.to_view();
        self.active.insert(session.stream_id.clone(), session);
        Ok(view)
    }

    pub(super) fn close_stream(
        &mut self,
        stream_id: &str,
        owner_filter: Option<&str>,
        reason: Option<String>,
        now_ms: u64,
    ) -> Result<StreamCloseReceipt, GuardrailError> {
        self.purge_expired_streams(now_ms);
        if let Some(s) = self.active.get(stream_id) {
            if !s.visible_to(owner_filter) {
                return Err(GuardrailError::not_found(stream_id));
            }
            let close_reason = reason.unwrap_or_else(|| "closed_by_caller".to_string());
            let (_, cleared) = self
                .archive_active(
                    stream_id,
                    StreamState::Closed,
                    Some(close_reason.clone()),
                    now_ms,
                )
                .expect("active stream verified");
            return Ok(StreamCloseReceipt {
                stream_id: stream_id.to_string(),
                state: StreamState::Closed,
                already_closed: false,
                cleared_frames: cleared,
                reason: Some(close_reason),
            });
        }
        if let Some(h) = self
            .history
            .iter()
            .rev()
            .find(|s| s.stream_id == stream_id && s.visible_to(owner_filter))
        {
            return Ok(StreamCloseReceipt {
                stream_id: h.stream_id.clone(),
                state: h.state,
                already_closed: true,
                cleared_frames: 0,
                reason: h.close_reason.clone(),
            });
        }
        Err(GuardrailError::not_found(stream_id))
    }

    pub(super) fn find_view_mut(
        &mut self,
        stream_id: &str,
        owner_filter: Option<&str>,
        now_ms: u64,
    ) -> Option<StreamSessionView> {
        self.purge_expired_streams(now_ms);
        if let Some(s) = self.active.get_mut(stream_id)
            && s.visible_to(owner_filter)
        {
            s.purge_expired_frames(now_ms);
            return Some(s.to_view());
        }
        self.history
            .iter()
            .rev()
            .find(|s| s.stream_id == stream_id && s.visible_to(owner_filter))
            .map(StreamSession::to_view)
    }

    pub(super) fn global_status(
        &mut self,
        owner_filter: Option<&str>,
        circle_filter: Option<&str>,
        limit: usize,
        now_ms: u64,
    ) -> StreamGlobalStatus {
        self.purge_expired_streams(now_ms);
        let mut lane_depths = LaneDepths::default();
        let (mut total_sent, mut total_recv, mut total_deq) = (0u64, 0u64, 0u64);
        let (mut total_exp, mut total_ovf, mut total_stale) = (0u64, 0u64, 0u64);
        let mut matched_active = 0usize;
        for s in self.active.values_mut() {
            s.purge_expired_frames(now_ms);
            if !s.visible_to(owner_filter) || circle_filter.is_some_and(|cf| s.circle_id != cf) {
                continue;
            }
            matched_active += 1;
            lane_depths.add_assign(&s.lane_depths());
            total_sent = total_sent.saturating_add(s.sent_frames);
            total_recv = total_recv.saturating_add(s.received_frames);
            total_deq = total_deq.saturating_add(s.dequeued_frames);
            total_exp = total_exp.saturating_add(s.dropped_expired);
            total_ovf = total_ovf.saturating_add(s.dropped_overflow);
            total_stale = total_stale.saturating_add(s.dropped_stale);
        }
        let history_streams = self
            .history
            .iter()
            .filter(|s| {
                s.visible_to(owner_filter) && circle_filter.is_none_or(|cf| s.circle_id == cf)
            })
            .count();
        // Bound lock-held clones strictly to `limit + 1` before materializing views.
        let mut streams: Vec<StreamSessionView> = self
            .active
            .values()
            .filter(|s| {
                s.visible_to(owner_filter) && circle_filter.is_none_or(|cf| s.circle_id == cf)
            })
            .take(limit.saturating_add(1))
            .map(StreamSession::to_view)
            .collect();
        let has_more = streams.len() > limit;
        streams.truncate(limit);
        StreamGlobalStatus {
            active_streams: matched_active,
            history_streams,
            revoked_peers_count: self.revoked_peers.len(),
            lane_depths,
            total_sent_frames: total_sent,
            total_received_frames: total_recv,
            total_dequeued_frames: total_deq,
            total_dropped_expired: total_exp,
            total_dropped_overflow: total_ovf,
            total_dropped_stale: total_stale,
            has_more,
            streams,
        }
    }

    pub(super) fn classify_inactive(
        &self,
        stream_id: &str,
        owner_filter: Option<&str>,
        step: &str,
    ) -> GuardrailError {
        if let Some(h) = self
            .history
            .iter()
            .rev()
            .find(|h| h.stream_id == stream_id && h.visible_to(owner_filter))
        {
            if h.state == StreamState::Revoked {
                return GuardrailError::unauthorized(step, "stream peer was revoked");
            }
            return GuardrailError::conflict(&format!(
                "stream '{}' is {}",
                stream_id,
                h.state.as_str()
            ));
        }
        GuardrailError::not_found(stream_id)
    }
}
