//! `flx-link-core` runtime facade methods and free functions for the Wave 59 P2P opaque
//! encrypted sync payload pipe (`sync.send`, `sync.recv`, `sync.ack`, `sync.status`).

use std::fmt;

use flx_core::cjson as json;
use flx_i18n::ResponseEnvelope;
use serde_json::Value;

use super::LinkCoreClient;

/// Typed parameters for `sync.send` via [`LinkCoreClient`] (redacted `Debug`, zero payload leak).
#[derive(Clone, Default)]
pub struct SyncSendParams {
    pub topic: String,
    pub circle_id: Option<String>,
    pub target_peer_id: Option<String>,
    pub msg_id: String,
    pub ciphertext_b64: String,
    pub ttl_sec: Option<u64>,
    pub require_online: Option<bool>,
}

impl fmt::Debug for SyncSendParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SyncSendParams")
            .field("topic", &self.topic)
            .field("circle_id", &self.circle_id)
            .field("target_peer_id", &self.target_peer_id)
            .field("msg_id", &self.msg_id)
            .field("ciphertext_b64", &"[REDACTED]")
            .field("ttl_sec", &self.ttl_sec)
            .field("require_online", &self.require_online)
            .finish()
    }
}

/// Typed parameters for `sync.recv` via [`LinkCoreClient`].
#[derive(Debug, Clone, Default)]
pub struct SyncRecvParams {
    pub topic: String,
    pub circle_id: Option<String>,
    pub cursor: Option<u64>,
    pub limit: Option<usize>,
    pub peer_id: Option<String>,
}

/// Typed parameters for `sync.ack` via [`LinkCoreClient`].
#[derive(Debug, Clone, Default)]
pub struct SyncAckParams {
    pub topic: String,
    pub circle_id: Option<String>,
    pub up_to_seq: Option<u64>,
    pub msg_ids: Vec<String>,
}

impl LinkCoreClient {
    /// Send an opaque encrypted sync payload (`sync.send`).
    pub async fn sync_send(&self, req: &SyncSendParams) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> = vec![
            ("topic", Value::String(req.topic.clone())),
            ("msg_id", Value::String(req.msg_id.clone())),
            ("ciphertext_b64", Value::String(req.ciphertext_b64.clone())),
        ];
        if let Some(ref cid) = req.circle_id {
            pairs.push(("circle_id", Value::String(cid.clone())));
        }
        if let Some(ref peer) = req.target_peer_id {
            pairs.push(("target_peer_id", Value::String(peer.clone())));
        }
        if let Some(ttl) = req.ttl_sec {
            pairs.push(("ttl_sec", Value::from(ttl)));
        }
        if let Some(ro) = req.require_online {
            pairs.push(("require_online", Value::Bool(ro)));
        }
        self.call("sync.send", flx_core::json_obj(&mut pairs)).await
    }

    /// Receive unacknowledged opaque encrypted sync payloads (`sync.recv`).
    pub async fn sync_recv(&self, req: &SyncRecvParams) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> = vec![("topic", Value::String(req.topic.clone()))];
        if let Some(ref cid) = req.circle_id {
            pairs.push(("circle_id", Value::String(cid.clone())));
        }
        if let Some(cursor) = req.cursor {
            pairs.push(("cursor", Value::from(cursor)));
        }
        if let Some(limit) = req.limit {
            pairs.push(("limit", Value::from(limit as u64)));
        }
        if let Some(ref pid) = req.peer_id {
            pairs.push(("peer_id", Value::String(pid.clone())));
        }
        self.call("sync.recv", flx_core::json_obj(&mut pairs)).await
    }

    /// Idempotently acknowledge received sync payloads (`sync.ack`).
    pub async fn sync_ack(&self, req: &SyncAckParams) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> = vec![("topic", Value::String(req.topic.clone()))];
        if let Some(ref cid) = req.circle_id {
            pairs.push(("circle_id", Value::String(cid.clone())));
        }
        if let Some(seq) = req.up_to_seq {
            pairs.push(("up_to_seq", Value::from(seq)));
        }
        if !req.msg_ids.is_empty() {
            pairs.push((
                "msg_ids",
                Value::Array(req.msg_ids.iter().cloned().map(Value::String).collect()),
            ));
        }
        self.call("sync.ack", flx_core::json_obj(&mut pairs)).await
    }

    /// Inspect sync pipe queue depths, `sync_epoch`, active peers, and counters (`sync.status`).
    pub async fn sync_status(&self, topic: Option<&str>) -> ResponseEnvelope {
        let params = match topic {
            Some(t) => json!({ "topic": t }),
            None => json!({}),
        };
        self.call("sync.status", params).await
    }
}

/// Send an opaque encrypted sync payload via a live `LinkCoreClient` (`emo` / `ori`).
pub async fn sync_send(client: &LinkCoreClient, req: &SyncSendParams) -> ResponseEnvelope {
    client.sync_send(req).await
}

/// Receive unacknowledged opaque encrypted sync payloads via a live `LinkCoreClient`.
pub async fn sync_recv(client: &LinkCoreClient, req: &SyncRecvParams) -> ResponseEnvelope {
    client.sync_recv(req).await
}

/// Idempotently acknowledge received sync payloads via a live `LinkCoreClient`.
pub async fn sync_ack(client: &LinkCoreClient, req: &SyncAckParams) -> ResponseEnvelope {
    client.sync_ack(req).await
}

/// Inspect sync pipe status via a live `LinkCoreClient`.
pub async fn sync_status(client: &LinkCoreClient, topic: Option<&str>) -> ResponseEnvelope {
    client.sync_status(topic).await
}
