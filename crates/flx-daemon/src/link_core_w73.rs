//! `flx-link-core` runtime facade methods and free functions for Wave 73:
//! - `stream.fec_encode`, `stream.fec_recover`, `stream.probe`
//! - `dns.cache_stats`, `dns.flush_cache`, `dns.explain_split`

use std::fmt;

use flx_core::cjson as json;
use flx_i18n::ResponseEnvelope;
use serde_json::Value;

use super::LinkCoreClient;

/// Typed parameters for `stream.fec_encode` via [`LinkCoreClient`] (redacted `Debug`).
#[derive(Clone, Default)]
pub struct StreamFecEncodeParams {
    pub stream_id: String,
    pub frames_b64: Vec<String>,
    pub block_id: Option<u64>,
    pub parity_shards: Option<u8>,
    pub redundancy_bps: Option<u16>,
    pub sender_peer_id: Option<String>,
    pub max_age_ms: Option<u64>,
    pub expires_at_ms: Option<u64>,
}

impl fmt::Debug for StreamFecEncodeParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamFecEncodeParams")
            .field("stream_id", &self.stream_id)
            .field("frame_count", &self.frames_b64.len())
            .field("block_id", &self.block_id)
            .field("parity_shards", &self.parity_shards)
            .field("redundancy_bps", &self.redundancy_bps)
            .finish()
    }
}

/// One authenticated shard passed to `stream.fec_recover` (redacted `Debug`).
#[derive(Clone, Default)]
pub struct StreamFecRecoverShard {
    pub shard_index: usize,
    pub payload_b64: String,
    pub circle_mac: String,
}

impl fmt::Debug for StreamFecRecoverShard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamFecRecoverShard")
            .field("shard_index", &self.shard_index)
            .field("payload_b64", &"[REDACTED]")
            .finish()
    }
}

/// Typed parameters for `stream.fec_recover` via [`LinkCoreClient`].
#[derive(Debug, Clone, Default)]
pub struct StreamFecRecoverParams {
    pub stream_id: String,
    pub block_id: u64,
    pub data_shards: usize,
    pub parity_shards: usize,
    pub shards: Vec<StreamFecRecoverShard>,
    pub sender_peer_id: Option<String>,
    pub direction: Option<String>,
    pub expires_at_ms: Option<u64>,
    pub max_age_ms: Option<u64>,
}

/// Typed parameters for `stream.probe` via [`LinkCoreClient`].
#[derive(Debug, Clone, Default)]
pub struct StreamProbeParams {
    pub stream_id: String,
    pub target: String,
    pub count: Option<usize>,
    pub timeout_ms: Option<u64>,
    pub acked_bytes: Option<u64>,
    pub window_ms: Option<u32>,
    pub probed_path: Option<String>,
    pub lan_available: Option<bool>,
    pub p2p_available: Option<bool>,
}

/// Typed parameters for `dns.flush_cache` via [`LinkCoreClient`].
#[derive(Debug, Clone, Default)]
pub struct DnsFlushCacheParams {
    pub domain: Option<String>,
    pub circle_id: Option<String>,
}

/// Typed parameters for `dns.explain_split` via [`LinkCoreClient`].
#[derive(Debug, Clone, Default)]
pub struct DnsExplainSplitParams {
    pub domain: String,
    pub circle_id: Option<String>,
    pub answer_ips: Vec<String>,
}

impl LinkCoreClient {
    /// Encode `1..=16` opaque frames into FEC data + parity shards (`stream.fec_encode`).
    pub async fn stream_fec_encode(&self, req: &StreamFecEncodeParams) -> ResponseEnvelope {
        let frames: Vec<Value> = req
            .frames_b64
            .iter()
            .map(|s| Value::String(s.clone()))
            .collect();
        let mut pairs: Vec<(&str, Value)> = vec![
            ("stream_id", Value::String(req.stream_id.clone())),
            ("frames_b64", Value::Array(frames)),
        ];
        if let Some(bid) = req.block_id {
            pairs.push(("block_id", Value::from(bid)));
        }
        if let Some(m) = req.parity_shards {
            pairs.push(("parity_shards", Value::from(m)));
        }
        if let Some(bps) = req.redundancy_bps {
            pairs.push(("redundancy_bps", Value::from(bps)));
        }
        if let Some(ref sp) = req.sender_peer_id {
            pairs.push(("sender_peer_id", Value::String(sp.clone())));
        }
        if let Some(age) = req.max_age_ms {
            pairs.push(("max_age_ms", Value::from(age)));
        }
        if let Some(exp) = req.expires_at_ms {
            pairs.push(("expires_at_ms", Value::from(exp)));
        }
        self.call("stream.fec_encode", flx_core::json_obj(&mut pairs))
            .await
    }

    /// Recover lost frames from authenticated FEC shards (`stream.fec_recover`).
    pub async fn stream_fec_recover(&self, req: &StreamFecRecoverParams) -> ResponseEnvelope {
        let shards: Vec<Value> = req
            .shards
            .iter()
            .map(|s| {
                json!({
                    "shard_index": s.shard_index,
                    "payload_b64": s.payload_b64,
                    "circle_mac": s.circle_mac,
                })
            })
            .collect();
        let mut pairs: Vec<(&str, Value)> = vec![
            ("stream_id", Value::String(req.stream_id.clone())),
            ("block_id", Value::from(req.block_id)),
            ("data_shards", Value::from(req.data_shards as u64)),
            ("parity_shards", Value::from(req.parity_shards as u64)),
            ("shards", Value::Array(shards)),
        ];
        if let Some(ref sp) = req.sender_peer_id {
            pairs.push(("sender_peer_id", Value::String(sp.clone())));
        }
        if let Some(ref dir) = req.direction {
            pairs.push(("direction", Value::String(dir.clone())));
        }
        if let Some(exp) = req.expires_at_ms {
            pairs.push(("expires_at_ms", Value::from(exp)));
        }
        if let Some(age) = req.max_age_ms {
            pairs.push(("max_age_ms", Value::from(age)));
        }
        self.call("stream.fec_recover", flx_core::json_obj(&mut pairs))
            .await
    }

    /// Execute a real UDP RTT probe and feed measured metrics into ABR (`stream.probe`).
    pub async fn stream_probe(&self, req: &StreamProbeParams) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> = vec![
            ("stream_id", Value::String(req.stream_id.clone())),
            ("target", Value::String(req.target.clone())),
        ];
        if let Some(c) = req.count {
            pairs.push(("count", Value::from(c as u64)));
        }
        if let Some(t) = req.timeout_ms {
            pairs.push(("timeout_ms", Value::from(t)));
        }
        if let Some(ab) = req.acked_bytes {
            pairs.push(("acked_bytes", Value::from(ab)));
        }
        if let Some(w) = req.window_ms {
            pairs.push(("window_ms", Value::from(w)));
        }
        if let Some(ref path) = req.probed_path {
            pairs.push(("probed_path", Value::String(path.clone())));
        }
        if let Some(lan) = req.lan_available {
            pairs.push(("lan_available", Value::Bool(lan)));
        }
        if let Some(p2p) = req.p2p_available {
            pairs.push(("p2p_available", Value::Bool(p2p)));
        }
        self.call("stream.probe", flx_core::json_obj(&mut pairs))
            .await
    }

    /// Read bounded split-DNS cache & MagicDNS circle stats (`dns.cache_stats`).
    pub async fn dns_cache_stats(&self) -> ResponseEnvelope {
        self.call("dns.cache_stats", json!({})).await
    }

    /// Flush all, single-domain, or circle-scoped DNS response cache (`dns.flush_cache`).
    pub async fn dns_flush_cache(&self, req: &DnsFlushCacheParams) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> = Vec::new();
        if let Some(ref dom) = req.domain {
            pairs.push(("domain", Value::String(dom.clone())));
        }
        if let Some(ref cid) = req.circle_id {
            pairs.push(("circle_id", Value::String(cid.clone())));
        }
        let params = if pairs.is_empty() {
            flx_core::json_empty_obj()
        } else {
            flx_core::json_obj(&mut pairs)
        };
        self.call("dns.flush_cache", params).await
    }

    /// Explain split-DNS routing and anti-poisoning answer validation (`dns.explain_split`).
    pub async fn dns_explain_split(&self, req: &DnsExplainSplitParams) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> = vec![("domain", Value::String(req.domain.clone()))];
        if let Some(ref cid) = req.circle_id {
            pairs.push(("circle_id", Value::String(cid.clone())));
        }
        if !req.answer_ips.is_empty() {
            let ips = req
                .answer_ips
                .iter()
                .map(|s| Value::String(s.clone()))
                .collect();
            pairs.push(("answer_ips", Value::Array(ips)));
        }
        self.call("dns.explain_split", flx_core::json_obj(&mut pairs))
            .await
    }
}

pub async fn stream_fec_encode(
    client: &LinkCoreClient,
    req: &StreamFecEncodeParams,
) -> ResponseEnvelope {
    client.stream_fec_encode(req).await
}

pub async fn stream_fec_recover(
    client: &LinkCoreClient,
    req: &StreamFecRecoverParams,
) -> ResponseEnvelope {
    client.stream_fec_recover(req).await
}

pub async fn stream_probe(client: &LinkCoreClient, req: &StreamProbeParams) -> ResponseEnvelope {
    client.stream_probe(req).await
}

pub async fn dns_cache_stats(client: &LinkCoreClient) -> ResponseEnvelope {
    client.dns_cache_stats().await
}

pub async fn dns_flush_cache(
    client: &LinkCoreClient,
    req: &DnsFlushCacheParams,
) -> ResponseEnvelope {
    client.dns_flush_cache(req).await
}

pub async fn dns_explain_split(
    client: &LinkCoreClient,
    req: &DnsExplainSplitParams,
) -> ResponseEnvelope {
    client.dns_explain_split(req).await
}
