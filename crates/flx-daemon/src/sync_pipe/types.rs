//! Wire views and request/response structures for the Wave 59 `sync.*` P2P encrypted sync pipe.
//!
//! All structures carrying opaque ciphertext implement redacted `Debug` so ciphertext NEVER leaks
//! into logs, panics, or diagnostic strings.

use std::fmt;

use serde::Serialize;

use super::codec::{OpaqueCiphertext, TargetPeer};

/// Validated input for `sync.send`.
#[derive(Clone)]
pub struct SyncSendInput {
    pub topic: String,
    pub circle_id: String,
    pub target_peer: TargetPeer,
    pub msg_id: String,
    pub ciphertext: OpaqueCiphertext,
    pub ttl_sec: u64,
    pub require_online: bool,
}

impl fmt::Debug for SyncSendInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SyncSendInput")
            .field("topic", &self.topic)
            .field("circle_id", &self.circle_id)
            .field("target_peer", &self.target_peer)
            .field("msg_id", &self.msg_id)
            .field("ciphertext", &self.ciphertext)
            .field("ttl_sec", &self.ttl_sec)
            .field("require_online", &self.require_online)
            .finish()
    }
}

/// Receipt returned by `sync.send`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SyncSendReceipt {
    pub topic: String,
    pub circle_id: String,
    pub msg_id: String,
    pub epoch: u64,
    pub queued_peers: Vec<String>,
    pub expires_at_ms: u64,
    pub deduplicated: bool,
    pub ciphertext_bytes: usize,
}

/// Queued outbound `sovereign.sync.v1` transport packet ready for P2P / relay delivery.
#[derive(Clone)]
pub struct SyncOutboxPacket {
    pub topic: String,
    pub circle_id: String,
    pub sender_peer_id: String,
    pub msg_id: String,
    pub epoch: u64,
    pub wire_seq: u64,
    pub target_peers: Vec<String>,
    pub ciphertext: OpaqueCiphertext,
    pub circle_mac: [u8; 32],
    pub queued_at_ms: u64,
    pub expires_at_ms: u64,
}

impl fmt::Debug for SyncOutboxPacket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SyncOutboxPacket")
            .field("topic", &self.topic)
            .field("circle_id", &self.circle_id)
            .field("sender_peer_id", &self.sender_peer_id)
            .field("msg_id", &self.msg_id)
            .field("epoch", &self.epoch)
            .field("wire_seq", &self.wire_seq)
            .field("target_peers", &self.target_peers)
            .field("ciphertext", &self.ciphertext)
            .field("queued_at_ms", &self.queued_at_ms)
            .field("expires_at_ms", &self.expires_at_ms)
            .finish()
    }
}

/// Validated query for `sync.recv`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncRecvQuery {
    pub topic: String,
    pub circle_id: String,
    pub cursor: u64,
    pub limit: usize,
    pub peer_id: Option<String>,
}

/// Unacknowledged inbound opaque ciphertext envelope returned by `sync.recv`.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct SyncEnvelopeView {
    pub msg_id: String,
    pub seq: u64,
    pub topic: String,
    pub circle_id: String,
    pub sender_peer_id: String,
    pub epoch: u64,
    pub ciphertext_b64: OpaqueCiphertext,
    pub received_at_ms: u64,
    pub expires_at_ms: u64,
}

impl fmt::Debug for SyncEnvelopeView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SyncEnvelopeView")
            .field("msg_id", &self.msg_id)
            .field("seq", &self.seq)
            .field("topic", &self.topic)
            .field("circle_id", &self.circle_id)
            .field("sender_peer_id", &self.sender_peer_id)
            .field("epoch", &self.epoch)
            .field("ciphertext_b64", &self.ciphertext_b64)
            .field("received_at_ms", &self.received_at_ms)
            .field("expires_at_ms", &self.expires_at_ms)
            .finish()
    }
}

/// Paginated response returned by `sync.recv`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SyncRecvPage {
    pub topic: String,
    pub circle_id: String,
    pub envelopes: Vec<SyncEnvelopeView>,
    pub next_cursor: u64,
    pub has_more: bool,
}

/// Validated input for `sync.ack`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncAckInput {
    pub topic: String,
    pub circle_id: String,
    pub up_to_seq: Option<u64>,
    pub msg_ids: Vec<String>,
}

/// Receipt returned by `sync.ack`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SyncAckReceipt {
    pub topic: String,
    pub circle_id: String,
    pub acked_count: usize,
    pub remaining_inbox: usize,
}

/// Inbound remote transport envelope injected from the live mesh or loopback E2E harness.
#[derive(Clone)]
pub struct RemoteSyncEnvelope {
    pub topic: String,
    pub circle_id: String,
    pub sender_peer_id: String,
    pub msg_id: String,
    pub epoch: u64,
    pub ciphertext_b64: String,
    pub ttl_sec: Option<u64>,
    pub received_at_ms: Option<u64>,
    pub expires_at_ms: Option<u64>,
    pub wire_seq: Option<u64>,
    pub circle_mac: Option<[u8; 32]>,
}

impl fmt::Debug for RemoteSyncEnvelope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RemoteSyncEnvelope")
            .field("topic", &self.topic)
            .field("circle_id", &self.circle_id)
            .field("sender_peer_id", &self.sender_peer_id)
            .field("msg_id", &self.msg_id)
            .field("epoch", &self.epoch)
            .field("ciphertext_b64", &"[REDACTED]")
            .field("ttl_sec", &self.ttl_sec)
            .field("received_at_ms", &self.received_at_ms)
            .field("expires_at_ms", &self.expires_at_ms)
            .field("wire_seq", &self.wire_seq)
            .field("has_circle_mac", &self.circle_mac.is_some())
            .finish()
    }
}

/// Per-`(circle_id, topic)` status summary returned by `sync.status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SyncTopicStatus {
    pub topic: String,
    pub circle_id: String,
    pub outbox_depth: usize,
    pub inbox_depth: usize,
    pub next_seq: u64,
    pub dropped_count: u64,
    pub expired_count: u64,
    pub dedup_count: u64,
}

/// Global/filtered snapshot returned by `sync.status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SyncStatusSnapshot {
    pub sync_epoch: u64,
    pub active_peers: usize,
    pub revoked_peers_count: usize,
    pub topic_count: usize,
    pub total_outbox: usize,
    pub total_inbox: usize,
    pub total_dropped: u64,
    pub total_expired: u64,
    pub total_dedup: u64,
    pub topics: Vec<SyncTopicStatus>,
}
