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

/// Typed extended parameters for `tunnel.open` via [`LinkCoreClient`] (Wave 71 QoS/keepalive/hops).
#[derive(Debug, Clone, Default)]
pub struct TunnelOpenParams {
    pub target_host: String,
    pub target_port: u16,
    pub via: Option<String>,
    pub ttl_secs: Option<u64>,
    pub owner_app: Option<String>,
    pub qos_class: Option<String>,
    pub keepalive_secs: Option<u64>,
    pub max_idle_secs: Option<u64>,
    pub reuse_key: Option<String>,
    pub via_hops: Vec<String>,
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

    /// Open a local `127.0.0.1:0` transparent TCP forwarding tunnel (`tunnel.open`).
    pub async fn open_tunnel(
        &self,
        target_host: &str,
        target_port: u16,
        via: Option<&str>,
        ttl_secs: Option<u64>,
        owner_app: Option<&str>,
    ) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> = vec![
            ("target_host", Value::String(target_host.to_string())),
            ("target_port", Value::from(target_port)),
        ];
        if let Some(v) = via {
            pairs.push(("via", Value::String(v.to_string())));
        }
        if let Some(ttl) = ttl_secs {
            pairs.push(("ttl_secs", Value::from(ttl)));
        }
        if let Some(app) = owner_app {
            pairs.push(("owner_app", Value::String(app.to_string())));
        }
        self.call("tunnel.open", flx_core::json_obj(&mut pairs))
            .await
    }

    /// Open (or reuse via `reuse_key`) a transparent TCP tunnel with QoS/keepalive/multi-hop options.
    pub async fn open_tunnel_with(&self, req: &TunnelOpenParams) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> = vec![
            ("target_host", Value::String(req.target_host.clone())),
            ("target_port", Value::from(req.target_port)),
        ];
        if let Some(ref v) = req.via {
            pairs.push(("via", Value::String(v.clone())));
        }
        if let Some(ttl) = req.ttl_secs {
            pairs.push(("ttl_secs", Value::from(ttl)));
        }
        if let Some(ref app) = req.owner_app {
            pairs.push(("owner_app", Value::String(app.clone())));
        }
        if let Some(ref qos) = req.qos_class {
            pairs.push(("qos_class", Value::String(qos.clone())));
        }
        if let Some(ka) = req.keepalive_secs {
            pairs.push(("keepalive_secs", Value::from(ka)));
        }
        if let Some(idle) = req.max_idle_secs {
            pairs.push(("max_idle_secs", Value::from(idle)));
        }
        if let Some(ref rk) = req.reuse_key {
            pairs.push(("reuse_key", Value::String(rk.clone())));
        }
        if !req.via_hops.is_empty() {
            let hops: Vec<Value> = req.via_hops.iter().cloned().map(Value::String).collect();
            pairs.push(("via_hops", Value::Array(hops)));
        }
        self.call("tunnel.open", flx_core::json_obj(&mut pairs))
            .await
    }

    /// Close an active transparent TCP forwarding tunnel (`tunnel.close`).
    pub async fn close_tunnel(&self, tunnel_id: &str) -> ResponseEnvelope {
        self.call("tunnel.close", json!({ "tunnel_id": tunnel_id }))
            .await
    }

    /// List active transparent TCP forwarding tunnels (`tunnel.list`).
    pub async fn list_tunnels(&self) -> ResponseEnvelope {
        self.call("tunnel.list", json!({})).await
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

/// Open a transparent TCP forwarding tunnel via a live `LinkCoreClient` (`mgo` / `sen` / `jvs`).
pub async fn open_tunnel(
    client: &LinkCoreClient,
    target_host: &str,
    target_port: u16,
    via: Option<&str>,
    ttl_secs: Option<u64>,
    owner_app: Option<&str>,
) -> ResponseEnvelope {
    client
        .open_tunnel(target_host, target_port, via, ttl_secs, owner_app)
        .await
}

/// Open a transparent TCP tunnel with extended QoS/keepalive/multi-hop options.
pub async fn open_tunnel_with(client: &LinkCoreClient, req: &TunnelOpenParams) -> ResponseEnvelope {
    client.open_tunnel_with(req).await
}

/// Close an active transparent TCP forwarding tunnel via a live `LinkCoreClient`.
pub async fn close_tunnel(client: &LinkCoreClient, tunnel_id: &str) -> ResponseEnvelope {
    client.close_tunnel(tunnel_id).await
}

/// List active transparent TCP forwarding tunnels via a live `LinkCoreClient`.
pub async fn list_tunnels(client: &LinkCoreClient) -> ResponseEnvelope {
    client.list_tunnels().await
}
