//! `flx-link-core` runtime facade methods and free functions for Wave 74:
//! - `sub.schedule_set`, `sub.schedule_status`, `sub.schedule_tick`
//! - `health.failover_status`, `health.evaluate_failover`

use flx_core::cjson as json;
use flx_i18n::ResponseEnvelope;
use serde_json::Value;

use super::LinkCoreClient;

/// Typed parameters for `sub.schedule_set` via [`LinkCoreClient`].
#[derive(Debug, Clone, Default)]
pub struct SubScheduleSetParams {
    pub sub_id: String,
    pub enabled: Option<bool>,
    pub interval_secs: Option<u64>,
}

/// Typed parameters for `sub.schedule_tick` via [`LinkCoreClient`].
#[derive(Debug, Clone, Default)]
pub struct SubScheduleTickParams {
    pub sub_id: Option<String>,
    pub now_ms: Option<u64>,
    pub force: Option<bool>,
}

/// Typed parameters for `health.evaluate_failover` via [`LinkCoreClient`].
#[derive(Debug, Clone, Default)]
pub struct FailoverEvaluateParams {
    pub group: Option<String>,
    pub consecutive_failures: Option<u32>,
    pub now_ms: Option<u64>,
    pub strict_hold: Option<bool>,
    pub failure_threshold: Option<u32>,
    pub cooldown_ms: Option<u64>,
}

impl LinkCoreClient {
    /// Configure or toggle a silent subscription auto-refresh schedule (`sub.schedule_set`).
    pub async fn sub_schedule_set(&self, req: &SubScheduleSetParams) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> = vec![("sub_id", Value::String(req.sub_id.clone()))];
        if let Some(en) = req.enabled {
            pairs.push(("enabled", Value::Bool(en)));
        }
        if let Some(iv) = req.interval_secs {
            pairs.push(("interval_secs", Value::from(iv)));
        }
        self.call("sub.schedule_set", flx_core::json_obj(&mut pairs))
            .await
    }

    /// Inspect global or per-subscription auto-refresh scheduler status (`sub.schedule_status`).
    pub async fn sub_schedule_status(&self, sub_id: Option<&str>) -> ResponseEnvelope {
        let params = match sub_id {
            Some(id) => json!({ "sub_id": id }),
            None => flx_core::json_empty_obj(),
        };
        self.call("sub.schedule_status", params).await
    }

    /// Manually or deterministically tick due silent subscription refreshes (`sub.schedule_tick`).
    pub async fn sub_schedule_tick(&self, req: &SubScheduleTickParams) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> = Vec::new();
        if let Some(ref sid) = req.sub_id {
            pairs.push(("sub_id", Value::String(sid.clone())));
        }
        if let Some(now) = req.now_ms {
            pairs.push(("now_ms", Value::from(now)));
        }
        if let Some(f) = req.force {
            pairs.push(("force", Value::Bool(f)));
        }
        let params = if pairs.is_empty() {
            flx_core::json_empty_obj()
        } else {
            flx_core::json_obj(&mut pairs)
        };
        self.call("sub.schedule_tick", params).await
    }

    /// Inspect EWMA auto-failover configuration & group switch history (`health.failover_status`).
    pub async fn health_failover_status(&self, group: Option<&str>) -> ResponseEnvelope {
        let params = match group {
            Some(g) => json!({ "group": g }),
            None => flx_core::json_empty_obj(),
        };
        self.call("health.failover_status", params).await
    }

    /// Evaluate and safely execute EWMA dead-node failover (`health.evaluate_failover`).
    pub async fn health_evaluate_failover(&self, req: &FailoverEvaluateParams) -> ResponseEnvelope {
        let mut pairs: Vec<(&str, Value)> = Vec::new();
        if let Some(ref g) = req.group {
            pairs.push(("group", Value::String(g.clone())));
        }
        if let Some(cf) = req.consecutive_failures {
            pairs.push(("consecutive_failures", Value::from(cf)));
        }
        if let Some(now) = req.now_ms {
            pairs.push(("now_ms", Value::from(now)));
        }
        if let Some(sh) = req.strict_hold {
            pairs.push(("strict_hold", Value::Bool(sh)));
        }
        if let Some(ft) = req.failure_threshold {
            pairs.push(("failure_threshold", Value::from(ft)));
        }
        if let Some(cd) = req.cooldown_ms {
            pairs.push(("cooldown_ms", Value::from(cd)));
        }
        let params = if pairs.is_empty() {
            flx_core::json_empty_obj()
        } else {
            flx_core::json_obj(&mut pairs)
        };
        self.call("health.evaluate_failover", params).await
    }
}

pub async fn sub_schedule_set(
    client: &LinkCoreClient,
    req: &SubScheduleSetParams,
) -> ResponseEnvelope {
    client.sub_schedule_set(req).await
}

pub async fn sub_schedule_status(
    client: &LinkCoreClient,
    sub_id: Option<&str>,
) -> ResponseEnvelope {
    client.sub_schedule_status(sub_id).await
}

pub async fn sub_schedule_tick(
    client: &LinkCoreClient,
    req: &SubScheduleTickParams,
) -> ResponseEnvelope {
    client.sub_schedule_tick(req).await
}

pub async fn health_failover_status(
    client: &LinkCoreClient,
    group: Option<&str>,
) -> ResponseEnvelope {
    client.health_failover_status(group).await
}

pub async fn health_evaluate_failover(
    client: &LinkCoreClient,
    req: &FailoverEvaluateParams,
) -> ResponseEnvelope {
    client.health_evaluate_failover(req).await
}
