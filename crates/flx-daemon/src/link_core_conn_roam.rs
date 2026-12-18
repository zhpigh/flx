//! `flx-link-core` runtime facade methods and free functions for Wave 60 live connection
//! diagnostics (`conn.*`) and multi-circle/proxy roaming recovery (`network.roam*`).

use flx_core::cjson as json;
use flx_i18n::ResponseEnvelope;
use serde_json::Value;

use super::LinkCoreClient;

/// Typed filter parameters for `conn.list` via [`LinkCoreClient`].
#[derive(Debug, Clone, Default)]
pub struct ConnListParams {
    pub state: Option<String>,
    pub outbound: Option<String>,
    pub circle_id: Option<String>,
    pub rule_type: Option<String>,
    pub query: Option<String>,
    pub limit: Option<usize>,
}

/// Typed filter parameters for `conn.close_all` via [`LinkCoreClient`].
#[derive(Debug, Clone, Default)]
pub struct ConnCloseAllParams {
    pub outbound: Option<String>,
    pub circle_id: Option<String>,
    pub rule_type: Option<String>,
    pub reason: Option<String>,
}

/// Typed trigger parameters for `network.roam` via [`LinkCoreClient`].
#[derive(Debug, Clone, Default)]
pub struct NetworkRoamParams {
    pub reason: Option<String>,
    pub circle_id: Option<String>,
    pub close_stale_conns: Option<bool>,
    pub probe_timeout_ms: Option<u64>,
}

impl LinkCoreClient {
    /// List live and/or historical connections (`conn.list`).
    pub async fn conn_list(&self, req: &ConnListParams) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> = Vec::new();
        if let Some(ref s) = req.state {
            pairs.push(("state", Value::String(s.clone())));
        }
        if let Some(ref o) = req.outbound {
            pairs.push(("outbound", Value::String(o.clone())));
        }
        if let Some(ref c) = req.circle_id {
            pairs.push(("circle_id", Value::String(c.clone())));
        }
        if let Some(ref r) = req.rule_type {
            pairs.push(("rule_type", Value::String(r.clone())));
        }
        if let Some(ref q) = req.query {
            pairs.push(("query", Value::String(q.clone())));
        }
        if let Some(lim) = req.limit {
            pairs.push(("limit", Value::from(lim as u64)));
        }
        let params = if pairs.is_empty() {
            flx_core::json_empty_obj()
        } else {
            flx_core::json_obj(&mut pairs)
        };
        self.call("conn.list", params).await
    }

    /// Close a single active connection by ID (`conn.close`).
    pub async fn conn_close(&self, id: &str) -> ResponseEnvelope {
        self.call("conn.close", json!({ "id": id })).await
    }

    /// Close all active connections matching optional filters (`conn.close_all`).
    pub async fn conn_close_all(&self, req: &ConnCloseAllParams) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> = Vec::new();
        if let Some(ref o) = req.outbound {
            pairs.push(("outbound", Value::String(o.clone())));
        }
        if let Some(ref c) = req.circle_id {
            pairs.push(("circle_id", Value::String(c.clone())));
        }
        if let Some(ref r) = req.rule_type {
            pairs.push(("rule_type", Value::String(r.clone())));
        }
        if let Some(ref reason) = req.reason {
            pairs.push(("reason", Value::String(reason.clone())));
        }
        let params = if pairs.is_empty() {
            flx_core::json_empty_obj()
        } else {
            flx_core::json_obj(&mut pairs)
        };
        self.call("conn.close_all", params).await
    }

    /// Inspect aggregate live/closed connection counts and per-outbound stats (`conn.stats`).
    pub async fn conn_stats(&self) -> ResponseEnvelope {
        self.call("conn.stats", json!({})).await
    }

    /// Trigger seamless network-switch / wake roaming recovery (`network.roam`).
    pub async fn network_roam(&self, req: &NetworkRoamParams) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> = Vec::new();
        if let Some(ref r) = req.reason {
            pairs.push(("reason", Value::String(r.clone())));
        }
        if let Some(ref c) = req.circle_id {
            pairs.push(("circle_id", Value::String(c.clone())));
        }
        if let Some(close) = req.close_stale_conns {
            pairs.push(("close_stale_conns", Value::Bool(close)));
        }
        if let Some(ms) = req.probe_timeout_ms {
            pairs.push(("probe_timeout_ms", Value::from(ms)));
        }
        let params = if pairs.is_empty() {
            flx_core::json_empty_obj()
        } else {
            flx_core::json_obj(&mut pairs)
        };
        self.call("network.roam", params).await
    }

    /// Read roaming epoch, counters, and last recovery telemetry (`network.roam_status`).
    pub async fn network_roam_status(&self) -> ResponseEnvelope {
        self.call("network.roam_status", json!({})).await
    }
}

pub async fn conn_list(client: &LinkCoreClient, req: &ConnListParams) -> ResponseEnvelope {
    client.conn_list(req).await
}

pub async fn conn_close(client: &LinkCoreClient, id: &str) -> ResponseEnvelope {
    client.conn_close(id).await
}

pub async fn conn_close_all(client: &LinkCoreClient, req: &ConnCloseAllParams) -> ResponseEnvelope {
    client.conn_close_all(req).await
}

pub async fn conn_stats(client: &LinkCoreClient) -> ResponseEnvelope {
    client.conn_stats().await
}

pub async fn network_roam(client: &LinkCoreClient, req: &NetworkRoamParams) -> ResponseEnvelope {
    client.network_roam(req).await
}

pub async fn network_roam_status(client: &LinkCoreClient) -> ResponseEnvelope {
    client.network_roam_status().await
}
