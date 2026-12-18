//! `flx-link-core` runtime facade methods and free functions for the Wave 65
//! `sovereign.stream.v1` 4-lane low-latency real-time stream pipe
//! (`stream.open`, `stream.send`, `stream.recv`, `stream.close`, `stream.status`).

use std::fmt;

use flx_i18n::ResponseEnvelope;
use serde_json::Value;

use super::LinkCoreClient;

/// Typed parameters for `stream.open` via [`LinkCoreClient`].
#[derive(Debug, Clone, Default)]
pub struct StreamOpenParams {
    pub peer_id: String,
    pub circle_id: Option<String>,
    pub stream_id: Option<String>,
    pub owner_app: Option<String>,
    pub ttl_secs: Option<u64>,
    pub expires_at_ms: Option<u64>,
    pub require_online: Option<bool>,
    pub transport_mode: Option<String>,
    pub fec_enabled: Option<bool>,
}

/// Typed parameters for `stream.feedback` via [`LinkCoreClient`].
#[derive(Debug, Clone, Default)]
pub struct StreamFeedbackParams {
    pub stream_id: String,
    pub rtt_ms: u32,
    pub jitter_ms: Option<u32>,
    pub loss_rate_bps: u16,
    pub acked_bytes: Option<u64>,
    pub window_ms: Option<u32>,
    pub probed_path: Option<String>,
    pub lan_available: Option<bool>,
    pub p2p_available: Option<bool>,
}

/// Typed parameters for `stream.send` via [`LinkCoreClient`] (redacted `Debug`).
#[derive(Clone, Default)]
pub struct StreamSendParams {
    pub stream_id: String,
    pub lane: String,
    pub seq: u64,
    pub payload_b64: String,
    pub circle_mac: Option<String>,
    pub sender_peer_id: Option<String>,
    pub max_age_ms: Option<u64>,
    pub expires_at_ms: Option<u64>,
    pub direction: Option<String>,
}

impl fmt::Debug for StreamSendParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamSendParams")
            .field("stream_id", &self.stream_id)
            .field("lane", &self.lane)
            .field("seq", &self.seq)
            .field("payload_b64", &"[REDACTED]")
            .field("has_circle_mac", &self.circle_mac.is_some())
            .field("sender_peer_id", &self.sender_peer_id)
            .field("max_age_ms", &self.max_age_ms)
            .field("expires_at_ms", &self.expires_at_ms)
            .field("direction", &self.direction)
            .finish()
    }
}

/// Typed parameters for `stream.recv` via [`LinkCoreClient`].
#[derive(Debug, Clone, Default)]
pub struct StreamRecvParams {
    pub stream_id: String,
    pub lane: Option<String>,
    pub limit: Option<usize>,
}

/// Typed parameters for `stream.status` via [`LinkCoreClient`].
#[derive(Debug, Clone, Default)]
pub struct StreamStatusParams {
    pub stream_id: Option<String>,
    pub circle_id: Option<String>,
    pub limit: Option<usize>,
}

impl LinkCoreClient {
    /// Open a 4-lane real-time `sovereign.stream.v1` session (`stream.open`).
    pub async fn stream_open(&self, req: &StreamOpenParams) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> = vec![("peer_id", Value::String(req.peer_id.clone()))];
        if let Some(ref cid) = req.circle_id {
            pairs.push(("circle_id", Value::String(cid.clone())));
        }
        if let Some(ref sid) = req.stream_id {
            pairs.push(("stream_id", Value::String(sid.clone())));
        }
        if let Some(ref app) = req.owner_app {
            pairs.push(("owner_app", Value::String(app.clone())));
        }
        if let Some(ttl) = req.ttl_secs {
            pairs.push(("ttl_secs", Value::from(ttl)));
        }
        if let Some(exp) = req.expires_at_ms {
            pairs.push(("expires_at_ms", Value::from(exp)));
        }
        if let Some(req_on) = req.require_online {
            pairs.push(("require_online", Value::Bool(req_on)));
        }
        if let Some(ref mode) = req.transport_mode {
            pairs.push(("transport_mode", Value::String(mode.clone())));
        }
        if let Some(fec) = req.fec_enabled {
            pairs.push(("fec_enabled", Value::Bool(fec)));
        }
        self.call("stream.open", flx_core::json_obj(&mut pairs))
            .await
    }

    /// Submit link quality probe metrics to update integer ABR & active path (`stream.feedback`).
    pub async fn stream_feedback(&self, req: &StreamFeedbackParams) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> = vec![
            ("stream_id", Value::String(req.stream_id.clone())),
            ("rtt_ms", Value::from(req.rtt_ms)),
            ("loss_rate_bps", Value::from(req.loss_rate_bps)),
        ];
        if let Some(jit) = req.jitter_ms {
            pairs.push(("jitter_ms", Value::from(jit)));
        }
        if let Some(acked) = req.acked_bytes {
            pairs.push(("acked_bytes", Value::from(acked)));
        }
        if let Some(win) = req.window_ms {
            pairs.push(("window_ms", Value::from(win)));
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
        self.call("stream.feedback", flx_core::json_obj(&mut pairs))
            .await
    }

    /// Submit one opaque byte frame onto a stream lane (`stream.send`).
    pub async fn stream_send(&self, req: &StreamSendParams) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> = vec![
            ("stream_id", Value::String(req.stream_id.clone())),
            ("lane", Value::String(req.lane.clone())),
            ("seq", Value::from(req.seq)),
            ("payload_b64", Value::String(req.payload_b64.clone())),
        ];
        if let Some(ref mac) = req.circle_mac {
            pairs.push(("circle_mac", Value::String(mac.clone())));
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
        if let Some(ref dir) = req.direction {
            pairs.push(("direction", Value::String(dir.clone())));
        }
        self.call("stream.send", flx_core::json_obj(&mut pairs))
            .await
    }

    /// Dequeue non-expired frames in 4-lane priority/WFQ order (`stream.recv`).
    pub async fn stream_recv(&self, req: &StreamRecvParams) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> =
            vec![("stream_id", Value::String(req.stream_id.clone()))];
        if let Some(ref lane) = req.lane {
            pairs.push(("lane", Value::String(lane.clone())));
        }
        if let Some(lim) = req.limit {
            pairs.push(("limit", Value::from(lim as u64)));
        }
        self.call("stream.recv", flx_core::json_obj(&mut pairs))
            .await
    }

    /// Idempotently close a stream and clear all 4 lane buffers (`stream.close`).
    pub async fn stream_close(&self, stream_id: &str, reason: Option<&str>) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> =
            vec![("stream_id", Value::String(stream_id.to_string()))];
        if let Some(r) = reason {
            pairs.push(("reason", Value::String(r.to_string())));
        }
        self.call("stream.close", flx_core::json_obj(&mut pairs))
            .await
    }

    /// Inspect single-stream or global 4-lane telemetry (`stream.status`).
    pub async fn stream_status(&self, req: &StreamStatusParams) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> = Vec::new();
        if let Some(ref sid) = req.stream_id {
            pairs.push(("stream_id", Value::String(sid.clone())));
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
        self.call("stream.status", params).await
    }
}

/// Open a 4-lane real-time stream session via a live `LinkCoreClient`.
pub async fn stream_open(client: &LinkCoreClient, req: &StreamOpenParams) -> ResponseEnvelope {
    client.stream_open(req).await
}

/// Submit one opaque byte frame onto a stream lane via a live `LinkCoreClient`.
pub async fn stream_send(client: &LinkCoreClient, req: &StreamSendParams) -> ResponseEnvelope {
    client.stream_send(req).await
}

/// Dequeue frames in 4-lane priority/WFQ order via a live `LinkCoreClient`.
pub async fn stream_recv(client: &LinkCoreClient, req: &StreamRecvParams) -> ResponseEnvelope {
    client.stream_recv(req).await
}

/// Idempotently close a stream session via a live `LinkCoreClient`.
pub async fn stream_close(
    client: &LinkCoreClient,
    stream_id: &str,
    reason: Option<&str>,
) -> ResponseEnvelope {
    client.stream_close(stream_id, reason).await
}

/// Query single-stream or global 4-lane telemetry via a live `LinkCoreClient`.
pub async fn stream_status(client: &LinkCoreClient, req: &StreamStatusParams) -> ResponseEnvelope {
    client.stream_status(req).await
}

/// Report link probe telemetry for ABR & path switching via a live `LinkCoreClient`.
pub async fn stream_feedback(
    client: &LinkCoreClient,
    req: &StreamFeedbackParams,
) -> ResponseEnvelope {
    client.stream_feedback(req).await
}
