//! Wave 59 P2P opaque encrypted sync payload pipe (`sovereign.sync.v1`).
//!
//! Provides topic- and circle-isolated bounded send/recv/ack queues over `CircleManager`
//! (hard isolation, `peer.online`, revocation), `OriSyncChannel` (monotonic epoch governance),
//! and `ReplayWindow` (wire-sequence anti-replay). Never decrypts, parses, or logs payloads.

pub mod codec;
mod ingest;
pub(crate) mod rpc_parse;
pub mod types;

use std::collections::BTreeSet;

use flx_core::GuardrailError;
use flx_mesh::CircleManager;
use tokio::sync::RwLock;

use crate::handlers_wave8::now_unix_ms;

pub use codec::{
    DEFAULT_RECV_LIMIT, DEFAULT_SYNC_TTL_SECS, EnvelopeMacFields, MAX_ACK_MSG_IDS,
    MAX_DEDUP_IDS_PER_TOPIC, MAX_PENDING_PER_TOPIC, MAX_RECV_LIMIT, MAX_SYNC_B64_LEN,
    MAX_SYNC_PAYLOAD_BYTES, MAX_SYNC_TTL_SECS, MAX_TOPIC_LEN, MAX_TOPICS, OpaqueCiphertext,
    SCHEMA_SOVEREIGN_SYNC_V1, TargetPeer, compute_envelope_mac_input, decode_strict_base64,
    encode_standard_base64, validate_circle_id, validate_msg_id, validate_peer_id,
    validate_target_peer, validate_topic_slug, validate_ttl_sec,
};
use ingest::{SyncPipeInner, ingest_remote_envelope_inner};
pub use types::{
    RemoteSyncEnvelope, SyncAckInput, SyncAckReceipt, SyncEnvelopeView, SyncOutboxPacket,
    SyncRecvPage, SyncRecvQuery, SyncSendInput, SyncSendReceipt, SyncStatusSnapshot,
    SyncTopicStatus,
};

/// Stateful, bounded, topic/circle-isolated encrypted sync payload pipe attached to `DaemonRuntime`.
#[derive(Debug)]
pub struct SyncPipeManager {
    inner: RwLock<SyncPipeInner>,
}

impl Default for SyncPipeManager {
    fn default() -> Self {
        Self::new()
    }
}

impl SyncPipeManager {
    pub fn new() -> Self {
        Self {
            inner: RwLock::new(SyncPipeInner::new()),
        }
    }

    /// Return the current monotonic sync epoch.
    pub async fn current_epoch(&self) -> u64 {
        self.inner.read().await.sync_epoch
    }

    /// Return `true` if `peer_id` has been revoked.
    pub async fn is_peer_revoked(&self, peer_id: &str) -> bool {
        self.inner.read().await.revoked_peers.contains(peer_id)
    }

    /// Advance `sync_epoch` (and underlying `OriSyncChannel` epoch) and reset wire replay windows.
    pub async fn rotate_epoch(&self) -> u64 {
        let mut st = self.inner.write().await;
        let next = st.ori_channel.rotate_epoch();
        st.sync_epoch = st.sync_epoch.max(next);
        st.replay_windows.clear();
        st.sync_epoch
    }

    /// Permanently revoke a peer, rotate `sync_epoch`, reset replay windows, and drop its queued
    /// outbox targets and unacknowledged inbox envelopes.
    pub async fn revoke_peer(&self, peer_id: &str) -> u64 {
        let mut st = self.inner.write().await;
        st.revoked_peers.insert(peer_id.to_string());
        let next = st.ori_channel.rotate_epoch();
        st.sync_epoch = st.sync_epoch.max(next);
        st.replay_windows.clear();
        for bucket in st.topics.values_mut() {
            for pkt in &mut bucket.outbox {
                pkt.target_peers.retain(|p| p != peer_id);
            }
            let out_before = bucket.outbox.len();
            bucket.outbox.retain(|p| !p.target_peers.is_empty());
            let in_before = bucket.inbox.len();
            bucket.inbox.retain(|e| e.sender_peer_id != peer_id);
            let dropped = (out_before - bucket.outbox.len()) + (in_before - bucket.inbox.len());
            bucket.dropped_count = bucket.dropped_count.saturating_add(dropped as u64);
        }
        st.sync_epoch
    }

    /// Enqueue an opaque ciphertext envelope for broadcast or single-peer delivery inside a circle.
    pub async fn send(
        &self,
        circles: &CircleManager,
        local_peer_id: &str,
        input: SyncSendInput,
    ) -> Result<SyncSendReceipt, GuardrailError> {
        let sender_peer_id = validate_peer_id(local_peer_id, "local_peer_id")?;
        let circle = circles
            .get_circle(&input.circle_id)
            .ok_or_else(|| GuardrailError::not_found(&input.circle_id))?;
        if !circle.enabled {
            return Err(GuardrailError::conflict(&format!(
                "circle '{}' is disabled",
                input.circle_id
            )));
        }

        let now_ms = now_unix_ms();
        let mut st = self.inner.write().await;

        let target_peers: Vec<String> = match &input.target_peer {
            TargetPeer::BroadcastOnline => {
                let peers: Vec<String> = circle
                    .peers
                    .iter()
                    .filter(|p| p.online && !st.revoked_peers.contains(&p.peer_id))
                    .map(|p| p.peer_id.clone())
                    .collect();
                if input.require_online && peers.is_empty() {
                    return Err(GuardrailError::conflict("no online peers in circle"));
                }
                peers
            }
            TargetPeer::Single(peer_id) => {
                if st.revoked_peers.contains(peer_id) {
                    st.global_dropped = st.global_dropped.saturating_add(1);
                    return Err(GuardrailError::unauthorized(
                        "sync.send",
                        "target peer is revoked",
                    ));
                }
                let Some(peer) = circle.peers.iter().find(|p| p.peer_id == *peer_id) else {
                    st.global_dropped = st.global_dropped.saturating_add(1);
                    return Err(GuardrailError::unauthorized(
                        "sync.send",
                        "target peer does not belong to circle",
                    ));
                };
                if input.require_online && !peer.online {
                    return Err(GuardrailError::conflict("target peer is offline"));
                }
                vec![peer.peer_id.clone()]
            }
        };

        let epoch = st.sync_epoch;
        let key = (input.circle_id.clone(), input.topic.clone());
        let bucket = st.ensure_bucket(key)?;
        bucket.purge_expired(now_ms);

        // Idempotent msg_id deduplication within (circle_id, topic).
        if let Some(existing) = bucket.send_receipts.get(&input.msg_id)
            && existing.expires_at_ms > now_ms
        {
            bucket.dedup_count = bucket.dedup_count.saturating_add(1);
            let mut dup = existing.clone();
            dup.deduplicated = true;
            return Ok(dup);
        }

        if bucket.outbox.len() >= MAX_PENDING_PER_TOPIC {
            bucket.dropped_count = bucket.dropped_count.saturating_add(1);
            return Err(GuardrailError::conflict(&format!(
                "outbox full for topic '{}' (cap {MAX_PENDING_PER_TOPIC})",
                input.topic
            )));
        }

        let expires_at_ms = now_ms.saturating_add(input.ttl_sec.saturating_mul(1000));
        let wire_seq = bucket.next_outbox_wire_seq.saturating_add(1);
        let mac_input = compute_envelope_mac_input(&EnvelopeMacFields {
            circle_id: &input.circle_id,
            topic: &input.topic,
            sender_peer_id: &sender_peer_id,
            msg_id: &input.msg_id,
            epoch,
            wire_seq: Some(wire_seq),
            expires_at_ms,
            ciphertext_b64: input.ciphertext.as_b64_str(),
        });
        let circle_mac = circles
            .authenticate_circle_frame(&input.circle_id, &mac_input)
            .map_err(|e| GuardrailError::conflict(&e.to_string()))?;
        bucket.next_outbox_wire_seq = wire_seq;
        let ciphertext_bytes = input.ciphertext.decoded_len();
        bucket.outbox.push_back(SyncOutboxPacket {
            topic: input.topic.clone(),
            circle_id: input.circle_id.clone(),
            sender_peer_id,
            msg_id: input.msg_id.clone(),
            epoch,
            wire_seq,
            target_peers: target_peers.clone(),
            ciphertext: input.ciphertext,
            circle_mac,
            queued_at_ms: now_ms,
            expires_at_ms,
        });

        let receipt = SyncSendReceipt {
            topic: input.topic,
            circle_id: input.circle_id,
            msg_id: input.msg_id,
            epoch,
            queued_peers: target_peers,
            expires_at_ms,
            deduplicated: false,
            ciphertext_bytes,
        };
        bucket.record_send_receipt(receipt.clone());
        Ok(receipt)
    }

    /// Pull unacknowledged, non-expired inbound opaque envelopes for `(circle_id, topic)`.
    pub async fn recv(
        &self,
        circles: &CircleManager,
        query: SyncRecvQuery,
    ) -> Result<SyncRecvPage, GuardrailError> {
        let circle = circles
            .get_circle(&query.circle_id)
            .ok_or_else(|| GuardrailError::not_found(&query.circle_id))?;
        if !circle.enabled {
            return Err(GuardrailError::conflict(&format!(
                "circle '{}' is disabled",
                query.circle_id
            )));
        }

        let now_ms = now_unix_ms();
        let mut st = self.inner.write().await;
        let key = (query.circle_id.clone(), query.topic.clone());
        let Some(bucket) = st.topics.get_mut(&key) else {
            return Ok(SyncRecvPage {
                topic: query.topic,
                circle_id: query.circle_id,
                envelopes: Vec::new(),
                next_cursor: query.cursor,
                has_more: false,
            });
        };
        bucket.purge_expired(now_ms);

        let mut matched: Vec<SyncEnvelopeView> = bucket
            .inbox
            .iter()
            .filter(|e| e.seq > query.cursor)
            .filter(|e| {
                query
                    .peer_id
                    .as_deref()
                    .is_none_or(|pid| e.sender_peer_id == pid)
            })
            .take(query.limit.saturating_add(1))
            .cloned()
            .collect();
        let has_more = matched.len() > query.limit;
        matched.truncate(query.limit);
        let next_cursor = matched.last().map(|e| e.seq).unwrap_or(query.cursor);
        Ok(SyncRecvPage {
            topic: query.topic,
            circle_id: query.circle_id,
            envelopes: matched,
            next_cursor,
            has_more,
        })
    }

    /// Idempotently acknowledge inbox envelopes by `up_to_seq` and/or `msg_ids`, freeing queue slots.
    pub async fn ack(
        &self,
        circles: &CircleManager,
        input: SyncAckInput,
    ) -> Result<SyncAckReceipt, GuardrailError> {
        if circles.get_circle(&input.circle_id).is_none() {
            return Err(GuardrailError::not_found(&input.circle_id));
        }
        let now_ms = now_unix_ms();
        let mut st = self.inner.write().await;
        let key = (input.circle_id.clone(), input.topic.clone());
        let Some(bucket) = st.topics.get_mut(&key) else {
            return Ok(SyncAckReceipt {
                topic: input.topic,
                circle_id: input.circle_id,
                acked_count: 0,
                remaining_inbox: 0,
            });
        };
        bucket.purge_expired(now_ms);
        let id_set: BTreeSet<&str> = input.msg_ids.iter().map(String::as_str).collect();
        let before = bucket.inbox.len();
        bucket.inbox.retain(|e| {
            let by_seq = input.up_to_seq.is_some_and(|u| e.seq <= u);
            let by_id = id_set.contains(e.msg_id.as_str());
            !(by_seq || by_id)
        });
        let acked_count = before - bucket.inbox.len();
        Ok(SyncAckReceipt {
            topic: input.topic,
            circle_id: input.circle_id,
            acked_count,
            remaining_inbox: bucket.inbox.len(),
        })
    }

    /// Snapshot per-topic queue depths, monotonic `sync_epoch`, active peer count, and counters.
    pub async fn status(
        &self,
        circles: &CircleManager,
        topic_filter: Option<&str>,
        circle_filter: Option<&str>,
    ) -> SyncStatusSnapshot {
        let now_ms = now_unix_ms();
        let mut st = self.inner.write().await;
        for bucket in st.topics.values_mut() {
            bucket.purge_expired(now_ms);
        }

        let mut active_peer_set = BTreeSet::new();
        for c in circles.list_circles() {
            if !c.enabled || circle_filter.is_some_and(|cf| cf != c.circle_id) {
                continue;
            }
            for p in c.peers {
                if p.online && !st.revoked_peers.contains(&p.peer_id) {
                    active_peer_set.insert(p.peer_id);
                }
            }
        }

        let mut topics = Vec::new();
        let (mut total_outbox, mut total_inbox) = (0usize, 0usize);
        let (mut total_dropped, mut total_expired, mut total_dedup) =
            (st.global_dropped, st.global_expired, st.global_dedup);
        for ((cid, top), bucket) in &st.topics {
            if topic_filter.is_some_and(|tf| tf != top) || circle_filter.is_some_and(|cf| cf != cid)
            {
                continue;
            }
            total_outbox += bucket.outbox.len();
            total_inbox += bucket.inbox.len();
            total_dropped = total_dropped.saturating_add(bucket.dropped_count);
            total_expired = total_expired.saturating_add(bucket.expired_count);
            total_dedup = total_dedup.saturating_add(bucket.dedup_count);
            topics.push(SyncTopicStatus {
                topic: top.clone(),
                circle_id: cid.clone(),
                outbox_depth: bucket.outbox.len(),
                inbox_depth: bucket.inbox.len(),
                next_seq: bucket.next_inbound_seq,
                dropped_count: bucket.dropped_count,
                expired_count: bucket.expired_count,
                dedup_count: bucket.dedup_count,
            });
        }

        SyncStatusSnapshot {
            sync_epoch: st.sync_epoch,
            active_peers: active_peer_set.len(),
            revoked_peers_count: st.revoked_peers.len(),
            topic_count: topics.len(),
            total_outbox,
            total_inbox,
            total_dropped,
            total_expired,
            total_dedup,
            topics,
        }
    }

    /// Ingest an inbound remote `sovereign.sync.v1` envelope from the live mesh or E2E harness.
    pub async fn ingest_remote_envelope(
        &self,
        circles: &CircleManager,
        env: RemoteSyncEnvelope,
    ) -> Result<SyncEnvelopeView, GuardrailError> {
        let mut st = self.inner.write().await;
        ingest_remote_envelope_inner(&mut st, circles, env)
    }

    /// Drain queued outbound packets for `(circle_id, topic)` for mesh transport or E2E loopback.
    pub async fn take_outbox_packets(&self, circle_id: &str, topic: &str) -> Vec<SyncOutboxPacket> {
        let now_ms = now_unix_ms();
        let mut st = self.inner.write().await;
        let key = (circle_id.to_string(), topic.to_string());
        let Some(bucket) = st.topics.get_mut(&key) else {
            return Vec::new();
        };
        bucket.purge_expired(now_ms);
        bucket.outbox.drain(..).collect()
    }
}
