//! Internal bounded queue storage and remote envelope ingestion (`ingest_remote_envelope`)
//! for the Wave 59 `sovereign.sync.v1` encrypted sync payload pipe.

use flx_core::{VecMap, VecSet};
use std::collections::{HashMap, VecDeque};

use flx_core::GuardrailError;
use flx_mesh::{CircleManager, OriSyncChannel, OriSyncKey, ReplayWindow};
use zeroize::Zeroize;

use crate::handlers_wave8::now_unix_ms;

use super::codec::{
    DEFAULT_SYNC_TTL_SECS, EnvelopeMacFields, MAX_DEDUP_IDS_PER_TOPIC, MAX_PENDING_PER_TOPIC,
    MAX_SYNC_TTL_SECS, MAX_TOPICS, OpaqueCiphertext, compute_envelope_mac_input,
    validate_circle_id, validate_msg_id, validate_peer_id, validate_topic_slug, validate_ttl_sec,
};
use super::types::{RemoteSyncEnvelope, SyncEnvelopeView, SyncOutboxPacket, SyncSendReceipt};

pub(super) type TopicKey = (String, String);
pub(super) type ReplayKey = (String, String, String);

#[derive(Debug)]
pub(super) struct BoundedIdSet {
    order: VecDeque<String>,
    set: VecSet<String>,
    cap: usize,
}

impl BoundedIdSet {
    pub(super) fn new(cap: usize) -> Self {
        Self {
            order: VecDeque::new(),
            set: VecSet::new(),
            cap: cap.max(1),
        }
    }

    pub(super) fn contains(&self, id: &str) -> bool {
        self.set.contains(id)
    }

    pub(super) fn insert(&mut self, id: String) {
        if self.set.contains(&id) {
            return;
        }
        while self.order.len() >= self.cap {
            if let Some(oldest) = self.order.pop_front() {
                self.set.remove(&oldest);
            }
        }
        self.set.insert(id.clone());
        self.order.push_back(id);
    }
}

#[derive(Debug)]
pub(super) struct TopicBucket {
    pub(super) outbox: VecDeque<SyncOutboxPacket>,
    pub(super) inbox: VecDeque<SyncEnvelopeView>,
    pub(super) next_inbound_seq: u64,
    pub(super) next_outbox_wire_seq: u64,
    send_receipts_order: VecDeque<String>,
    pub(super) send_receipts: HashMap<String, SyncSendReceipt>,
    pub(super) seen_inbound_ids: BoundedIdSet,
    pub(super) dropped_count: u64,
    pub(super) expired_count: u64,
    pub(super) dedup_count: u64,
}

impl Default for TopicBucket {
    fn default() -> Self {
        Self {
            outbox: VecDeque::new(),
            inbox: VecDeque::new(),
            next_inbound_seq: 0,
            next_outbox_wire_seq: 0,
            send_receipts_order: VecDeque::new(),
            send_receipts: HashMap::new(),
            seen_inbound_ids: BoundedIdSet::new(MAX_DEDUP_IDS_PER_TOPIC),
            dropped_count: 0,
            expired_count: 0,
            dedup_count: 0,
        }
    }
}

impl TopicBucket {
    pub(super) fn purge_expired(&mut self, now_ms: u64) -> u64 {
        let mut removed: u64 = 0;
        let out_before = self.outbox.len();
        self.outbox.retain(|p| p.expires_at_ms > now_ms);
        removed = removed.saturating_add((out_before - self.outbox.len()) as u64);

        let in_before = self.inbox.len();
        self.inbox.retain(|e| e.expires_at_ms > now_ms);
        removed = removed.saturating_add((in_before - self.inbox.len()) as u64);

        self.expired_count = self.expired_count.saturating_add(removed);
        removed
    }

    pub(super) fn record_send_receipt(&mut self, receipt: SyncSendReceipt) {
        if let Some(slot) = self.send_receipts.get_mut(&receipt.msg_id) {
            *slot = receipt;
            return;
        }
        while self.send_receipts_order.len() >= MAX_DEDUP_IDS_PER_TOPIC {
            if let Some(old) = self.send_receipts_order.pop_front() {
                self.send_receipts.remove(&old);
            }
        }
        self.send_receipts_order.push_back(receipt.msg_id.clone());
        self.send_receipts.insert(receipt.msg_id.clone(), receipt);
    }
}

#[derive(Debug)]
pub(super) struct SyncPipeInner {
    pub(super) sync_epoch: u64,
    pub(super) ori_channel: OriSyncChannel,
    pub(super) revoked_peers: VecSet<String>,
    pub(super) topics: VecMap<TopicKey, TopicBucket>,
    pub(super) replay_windows: HashMap<ReplayKey, ReplayWindow>,
    pub(super) global_dropped: u64,
    pub(super) global_expired: u64,
    pub(super) global_dedup: u64,
}

impl SyncPipeInner {
    pub(super) fn new() -> Self {
        let mut master = [0u8; 32];
        if getrandom::fill(&mut master).is_err() {
            panic!("getrandom CSPRNG failed initializing SyncPipeManager");
        }
        let ori_key = OriSyncKey::from_master_secret(&master);
        master.zeroize();
        let ori_channel =
            OriSyncChannel::new("sovereign.sync.v1", ori_key, 1).expect("valid OriSyncChannel");
        Self {
            sync_epoch: 1,
            ori_channel,
            revoked_peers: VecSet::new(),
            topics: VecMap::new(),
            replay_windows: HashMap::new(),
            global_dropped: 0,
            global_expired: 0,
            global_dedup: 0,
        }
    }

    pub(super) fn ensure_bucket(
        &mut self,
        key: TopicKey,
    ) -> Result<&mut TopicBucket, GuardrailError> {
        if !self.topics.contains_key(&key) {
            if self.topics.len() >= MAX_TOPICS {
                self.global_dropped = self.global_dropped.saturating_add(1);
                return Err(GuardrailError::conflict(&format!(
                    "sync topic capacity limit ({MAX_TOPICS}) reached"
                )));
            }
            self.topics.insert(key.clone(), TopicBucket::default());
        }
        Ok(self.topics.get_mut(&key).expect("bucket just inserted"))
    }
}

fn record_drop(st: &mut SyncPipeInner, circle_id: &str, topic: &str) {
    if let Some(b) = st
        .topics
        .get_mut(&(circle_id.to_string(), topic.to_string()))
    {
        b.dropped_count = b.dropped_count.saturating_add(1);
    } else {
        st.global_dropped = st.global_dropped.saturating_add(1);
    }
}

fn record_dedup(st: &mut SyncPipeInner, circle_id: &str, topic: &str) {
    if let Some(b) = st
        .topics
        .get_mut(&(circle_id.to_string(), topic.to_string()))
    {
        b.dedup_count = b.dedup_count.saturating_add(1);
    } else {
        st.global_dedup = st.global_dedup.saturating_add(1);
    }
}

fn record_expired(st: &mut SyncPipeInner, circle_id: &str, topic: &str) {
    if let Some(b) = st
        .topics
        .get_mut(&(circle_id.to_string(), topic.to_string()))
    {
        b.expired_count = b.expired_count.saturating_add(1);
    } else {
        st.global_expired = st.global_expired.saturating_add(1);
    }
}

/// Core ingestion implementation shared by `SyncPipeManager::ingest_remote_envelope`.
pub(super) fn ingest_remote_envelope_inner(
    st: &mut SyncPipeInner,
    circles: &CircleManager,
    env: RemoteSyncEnvelope,
) -> Result<SyncEnvelopeView, GuardrailError> {
    let topic = validate_topic_slug(&env.topic)?;
    let circle_id = validate_circle_id(&env.circle_id)?;
    let sender_peer_id = validate_peer_id(&env.sender_peer_id, "sender_peer_id")?;
    let msg_id = validate_msg_id(&env.msg_id)?;
    let ciphertext = OpaqueCiphertext::new_verified(&env.ciphertext_b64)?;
    let ttl_sec = match env.ttl_sec {
        Some(t) => validate_ttl_sec(t)?,
        None => DEFAULT_SYNC_TTL_SECS,
    };

    let circle = circles
        .get_circle(&circle_id)
        .ok_or_else(|| GuardrailError::not_found(&circle_id))?;
    if !circle.enabled {
        return Err(GuardrailError::conflict(&format!(
            "circle '{circle_id}' is disabled"
        )));
    }

    let now_ms = now_unix_ms();
    let received_at_ms = env.received_at_ms.unwrap_or(now_ms);
    let raw_expires_at_ms = env
        .expires_at_ms
        .unwrap_or_else(|| received_at_ms.saturating_add(ttl_sec.saturating_mul(1000)));
    let max_expires_at_ms = now_ms.saturating_add(MAX_SYNC_TTL_SECS.saturating_mul(1000));
    let expires_at_ms = raw_expires_at_ms.min(max_expires_at_ms);

    if st.revoked_peers.contains(&sender_peer_id) {
        record_drop(st, &circle_id, &topic);
        return Err(GuardrailError::unauthorized(
            "sync.ingest",
            "sender peer is revoked",
        ));
    }
    if !circle.peers.iter().any(|p| p.peer_id == sender_peer_id) {
        record_drop(st, &circle_id, &topic);
        return Err(GuardrailError::unauthorized(
            "sync.ingest",
            "sender peer does not belong to target circle",
        ));
    }
    let Some(mac) = env.circle_mac else {
        record_drop(st, &circle_id, &topic);
        return Err(GuardrailError::unauthorized(
            "sync.ingest",
            "missing required circle MAC",
        ));
    };
    let mac_input = compute_envelope_mac_input(&EnvelopeMacFields {
        circle_id: &circle_id,
        topic: &topic,
        sender_peer_id: &sender_peer_id,
        msg_id: &msg_id,
        epoch: env.epoch,
        wire_seq: env.wire_seq,
        expires_at_ms: raw_expires_at_ms,
        ciphertext_b64: ciphertext.as_b64_str(),
    });
    if !circles.verify_circle_frame(&circle_id, &mac_input, &mac) {
        record_drop(st, &circle_id, &topic);
        return Err(GuardrailError::unauthorized(
            "sync.ingest",
            "circle MAC verification failed",
        ));
    }
    if env.epoch < st.sync_epoch {
        record_drop(st, &circle_id, &topic);
        return Err(GuardrailError::unauthorized(
            "sync.ingest",
            "stale sync epoch rejected",
        ));
    }
    if let Some(wseq) = env.wire_seq {
        let rkey = (circle_id.clone(), topic.clone(), sender_peer_id.clone());
        if let Some(win) = st.replay_windows.get(&rkey)
            && win.check(wseq).is_err()
        {
            record_dedup(st, &circle_id, &topic);
            return Err(GuardrailError::conflict("wire sequence replay detected"));
        } else if wseq == 0 {
            record_dedup(st, &circle_id, &topic);
            return Err(GuardrailError::conflict("wire sequence 0 is invalid"));
        }
    }
    if expires_at_ms <= now_ms {
        record_expired(st, &circle_id, &topic);
        return Err(GuardrailError::conflict("sync envelope already expired"));
    }

    let key = (circle_id.clone(), topic.clone());
    let bucket = st.ensure_bucket(key)?;
    bucket.purge_expired(now_ms);
    if bucket.seen_inbound_ids.contains(&msg_id) {
        bucket.dedup_count = bucket.dedup_count.saturating_add(1);
        return Err(GuardrailError::conflict("duplicate msg_id replay rejected"));
    }
    if bucket.inbox.len() >= MAX_PENDING_PER_TOPIC {
        bucket.dropped_count = bucket.dropped_count.saturating_add(1);
        return Err(GuardrailError::conflict(&format!(
            "inbox full for topic '{topic}' (cap {MAX_PENDING_PER_TOPIC})"
        )));
    }

    bucket.next_inbound_seq = bucket.next_inbound_seq.saturating_add(1);
    let seq = bucket.next_inbound_seq;
    bucket.seen_inbound_ids.insert(msg_id.clone());
    let view = SyncEnvelopeView {
        msg_id,
        seq,
        topic: topic.clone(),
        circle_id: circle_id.clone(),
        sender_peer_id: sender_peer_id.clone(),
        epoch: env.epoch,
        ciphertext_b64: ciphertext,
        received_at_ms,
        expires_at_ms,
    };
    bucket.inbox.push_back(view.clone());

    if let Some(wseq) = env.wire_seq {
        let rkey = (circle_id, topic, sender_peer_id);
        st.replay_windows.entry(rkey).or_default().commit(wseq);
    }

    Ok(view)
}
