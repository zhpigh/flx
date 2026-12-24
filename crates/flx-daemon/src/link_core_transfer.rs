//! `flx-link-core` runtime facade methods and free functions for the Wave 63
//! `sovereign.transfer.v1` resumable chunked byte-stream transfer pipe
//! (`transfer.offer`, `transfer.accept`, `transfer.chunk`, `transfer.status`,
//! `transfer.list`, `transfer.cancel`).

use std::fmt;

use flx_i18n::ResponseEnvelope;
use serde_json::Value;

use super::LinkCoreClient;

/// Typed parameters for `transfer.offer` (Wave 63 pipe mode) via [`LinkCoreClient`].
#[derive(Debug, Clone, Default)]
pub struct TransferOfferParams {
    pub transfer_id: Option<String>,
    pub circle_id: Option<String>,
    pub peer_id: String,
    pub sender_peer_id: Option<String>,
    pub source_path: Option<String>,
    pub file_name: Option<String>,
    pub total_bytes: Option<u64>,
    pub chunk_size: Option<u32>,
    pub file_sha256: Option<String>,
    pub ttl_secs: Option<u64>,
    pub expires_at_ms: Option<u64>,
    pub circle_mac: Option<String>,
    pub qos_class: Option<String>,
}

/// Typed parameters for `transfer.accept` via [`LinkCoreClient`].
#[derive(Debug, Clone, Default)]
pub struct TransferAcceptParams {
    pub transfer_id: String,
    pub dest_dir: String,
    pub overwrite: Option<bool>,
    pub circle_mac: Option<String>,
}

/// Typed parameters for `transfer.chunk` via [`LinkCoreClient`] (redacted `Debug`).
#[derive(Clone, Default)]
pub struct TransferChunkParams {
    pub transfer_id: String,
    pub chunk_index: u32,
    pub offset: u64,
    pub data_b64: String,
    pub chunk_sha256: String,
    pub circle_mac: String,
    pub sender_peer_id: Option<String>,
    pub expires_at_ms: Option<u64>,
}

impl fmt::Debug for TransferChunkParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TransferChunkParams")
            .field("transfer_id", &self.transfer_id)
            .field("chunk_index", &self.chunk_index)
            .field("offset", &self.offset)
            .field("data_b64", &"[REDACTED]")
            .field("chunk_sha256", &self.chunk_sha256)
            .field("sender_peer_id", &self.sender_peer_id)
            .field("expires_at_ms", &self.expires_at_ms)
            .finish()
    }
}

/// Typed parameters for `transfer.list` via [`LinkCoreClient`].
#[derive(Debug, Clone, Default)]
pub struct TransferListParams {
    pub state: Option<String>,
    pub circle_id: Option<String>,
    pub limit: Option<usize>,
}

impl LinkCoreClient {
    /// Initiate a signed `sovereign.transfer.v1` chunked transfer offer (`transfer.offer`).
    pub async fn transfer_offer(&self, req: &TransferOfferParams) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> = vec![("peer_id", Value::String(req.peer_id.clone()))];
        if let Some(ref tid) = req.transfer_id {
            pairs.push(("transfer_id", Value::String(tid.clone())));
        }
        if let Some(ref cid) = req.circle_id {
            pairs.push(("circle_id", Value::String(cid.clone())));
        }
        if let Some(ref sp) = req.sender_peer_id {
            pairs.push(("sender_peer_id", Value::String(sp.clone())));
        }
        if let Some(ref src) = req.source_path {
            pairs.push(("source_path", Value::String(src.clone())));
        }
        if let Some(ref name) = req.file_name {
            pairs.push(("file_name", Value::String(name.clone())));
        }
        if let Some(tb) = req.total_bytes {
            pairs.push(("total_bytes", Value::from(tb)));
        }
        if let Some(cs) = req.chunk_size {
            pairs.push(("chunk_size", Value::from(cs)));
        }
        if let Some(ref sha) = req.file_sha256 {
            pairs.push(("file_sha256", Value::String(sha.clone())));
        }
        if let Some(ttl) = req.ttl_secs {
            pairs.push(("ttl_secs", Value::from(ttl)));
        }
        if let Some(exp) = req.expires_at_ms {
            pairs.push(("expires_at_ms", Value::from(exp)));
        }
        if let Some(ref mac) = req.circle_mac {
            pairs.push(("circle_mac", Value::String(mac.clone())));
        }
        if let Some(ref qos) = req.qos_class {
            pairs.push(("qos_class", Value::String(qos.clone())));
        }
        self.call("transfer.offer", flx_core::json_obj(&mut pairs))
            .await
    }

    /// Accept a `sovereign.transfer.v1` offer and bind local `dest_dir` (`transfer.accept`).
    pub async fn transfer_accept(&self, req: &TransferAcceptParams) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> = vec![
            ("transfer_id", Value::String(req.transfer_id.clone())),
            ("dest_dir", Value::String(req.dest_dir.clone())),
        ];
        if let Some(ow) = req.overwrite {
            pairs.push(("overwrite", Value::Bool(ow)));
        }
        if let Some(ref mac) = req.circle_mac {
            pairs.push(("circle_mac", Value::String(mac.clone())));
        }
        self.call("transfer.accept", flx_core::json_obj(&mut pairs))
            .await
    }

    /// Submit one verified opaque chunk (`transfer.chunk`).
    pub async fn transfer_chunk(&self, req: &TransferChunkParams) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> = vec![
            ("transfer_id", Value::String(req.transfer_id.clone())),
            ("chunk_index", Value::from(req.chunk_index)),
            ("offset", Value::from(req.offset)),
            ("data_b64", Value::String(req.data_b64.clone())),
            ("chunk_sha256", Value::String(req.chunk_sha256.clone())),
            ("circle_mac", Value::String(req.circle_mac.clone())),
        ];
        if let Some(ref sp) = req.sender_peer_id {
            pairs.push(("sender_peer_id", Value::String(sp.clone())));
        }
        if let Some(exp) = req.expires_at_ms {
            pairs.push(("expires_at_ms", Value::from(exp)));
        }
        self.call("transfer.chunk", flx_core::json_obj(&mut pairs))
            .await
    }

    /// List bounded `sovereign.transfer.v1` pipe sessions (`transfer.list`).
    pub async fn transfer_list(&self, req: &TransferListParams) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> = Vec::new();
        if let Some(ref st) = req.state {
            pairs.push(("state", Value::String(st.clone())));
        }
        if let Some(ref cid) = req.circle_id {
            pairs.push(("circle_id", Value::String(cid.clone())));
        }
        if let Some(lim) = req.limit {
            pairs.push(("limit", Value::from(lim as u64)));
        }
        let params = if pairs.is_empty() {
            flx_core::json_empty_obj()
        } else {
            flx_core::json_obj(&mut pairs)
        };
        self.call("transfer.list", params).await
    }

    /// Cancel a `sovereign.transfer.v1` transfer and clean up `.flx-part.*` (`transfer.cancel`).
    pub async fn transfer_cancel(
        &self,
        transfer_id: &str,
        reason: Option<&str>,
    ) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> =
            vec![("transfer_id", Value::String(transfer_id.to_string()))];
        if let Some(r) = reason {
            pairs.push(("reason", Value::String(r.to_string())));
        }
        self.call("transfer.cancel", flx_core::json_obj(&mut pairs))
            .await
    }
}

/// Initiate a signed chunked transfer offer via a live `LinkCoreClient`.
pub async fn transfer_offer(
    client: &LinkCoreClient,
    req: &TransferOfferParams,
) -> ResponseEnvelope {
    client.transfer_offer(req).await
}

/// Accept a chunked transfer offer via a live `LinkCoreClient`.
pub async fn transfer_accept(
    client: &LinkCoreClient,
    req: &TransferAcceptParams,
) -> ResponseEnvelope {
    client.transfer_accept(req).await
}

/// Submit one verified opaque chunk via a live `LinkCoreClient`.
pub async fn transfer_chunk(
    client: &LinkCoreClient,
    req: &TransferChunkParams,
) -> ResponseEnvelope {
    client.transfer_chunk(req).await
}

/// Query single or summary transfer status via a live `LinkCoreClient`.
pub async fn transfer_status(
    client: &LinkCoreClient,
    transfer_id: Option<&str>,
) -> ResponseEnvelope {
    client.transfer_status(transfer_id).await
}

/// List bounded transfer sessions via a live `LinkCoreClient`.
pub async fn transfer_list(client: &LinkCoreClient, req: &TransferListParams) -> ResponseEnvelope {
    client.transfer_list(req).await
}

/// Cancel a transfer session and clean up `.flx-part.*` via a live `LinkCoreClient`.
pub async fn transfer_cancel(
    client: &LinkCoreClient,
    transfer_id: &str,
    reason: Option<&str>,
) -> ResponseEnvelope {
    client.transfer_cancel(transfer_id, reason).await
}
