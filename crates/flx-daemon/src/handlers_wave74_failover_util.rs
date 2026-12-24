//! Parameter parsing, exit-pool resolution, and EWMA metric collection helpers
//! for Wave 74 `health.evaluate_failover`.

use std::collections::HashMap;

use flx_core::{
    CircuitStateKind, DEFAULT_FAILOVER_GROUP, EPHEMERAL_POOL_GROUP_ID, FailoverConfig,
    FailoverNodeMetric, GuardrailError, JsonObj, OutagePolicy, OutboundNode,
};
use serde_json::Value;

use crate::handlers_wave74_ops::{RPC_META_KEYS, validate_group_label};
use crate::runtime::DaemonRuntime;
use crate::sub_scheduler::unix_now_ms;

const FAILOVER_EVAL_KEYS: &[&str] = &[
    "group",
    "consecutive_failures",
    "now_ms",
    "strict_hold",
    "failure_threshold",
    "cooldown_ms",
];

pub(super) struct ParsedEvalParams {
    pub(super) group: Option<String>,
    pub(super) consecutive_failures: Option<u32>,
    pub(super) now_ms: u64,
    pub(super) strict_hold: Option<bool>,
    pub(super) config_override: Option<FailoverConfig>,
}

pub(super) fn parse_eval_params(
    p: &Value,
    current_cfg: FailoverConfig,
) -> Result<ParsedEvalParams, GuardrailError> {
    let obj = JsonObj::from_value(p, true)?;
    obj.deny_unknown(FAILOVER_EVAL_KEYS, RPC_META_KEYS)?;
    let group = obj
        .opt_str("group")?
        .map(|raw| validate_group_label(&raw))
        .transpose()?;
    let consecutive_failures = match obj.opt_u64("consecutive_failures")? {
        Some(v) if v > 1_000 => {
            return Err(GuardrailError::invalid_argument(
                "consecutive_failures",
                "consecutive_failures must be <= 1000",
            ));
        }
        Some(v) => Some(v as u32),
        None => None,
    };
    let now_ms = obj.opt_u64("now_ms")?.unwrap_or_else(unix_now_ms);
    let strict_hold = obj.opt_bool("strict_hold")?;
    let ft = obj
        .opt_u64("failure_threshold")?
        .map(|v| {
            u32::try_from(v)
                .map_err(|_| GuardrailError::invalid_argument("failure_threshold", "1..=10"))
        })
        .transpose()?;
    let cd = obj.opt_u64("cooldown_ms")?;
    let config_override = if ft.is_some() || cd.is_some() {
        Some(FailoverConfig::validate(
            ft.unwrap_or(current_cfg.failure_threshold),
            cd.unwrap_or(current_cfg.cooldown_ms),
        )?)
    } else {
        None
    };
    Ok(ParsedEvalParams {
        group,
        consecutive_failures,
        now_ms,
        strict_hold,
        config_override,
    })
}

fn sub_group_pool(nodes: &[OutboundNode], group: &str) -> Vec<String> {
    nodes
        .iter()
        .filter(|n| n.group.as_deref() == Some(group))
        .map(|n| n.name.clone())
        .collect()
}

pub(super) async fn resolve_failover_pool(
    rt: &DaemonRuntime,
    group_opt: Option<&str>,
    selected_outbound: &str,
    nodes: &[OutboundNode],
    req_strict_hold: Option<bool>,
) -> Result<(String, Vec<String>, bool), GuardrailError> {
    let groups_snap = rt.wave31.groups.read().await.list_groups();
    if let Some(g) = group_opt.filter(|s| *s != DEFAULT_FAILOVER_GROUP) {
        if let Some(og) = groups_snap.iter().find(|og| og.group_id == g) {
            let strict =
                og.outage_policy == OutagePolicy::StrictHold || req_strict_hold.unwrap_or(false);
            return Ok((g.to_string(), og.node_ids.clone(), strict));
        }
        let sub_pool = sub_group_pool(nodes, g);
        if !sub_pool.is_empty() {
            return Ok((g.to_string(), sub_pool, req_strict_hold.unwrap_or(false)));
        }
        return Err(GuardrailError::not_found(g));
    }
    if let Some(ep) = groups_snap
        .iter()
        .find(|og| og.group_id == EPHEMERAL_POOL_GROUP_ID && og.enabled)
    {
        let strict =
            ep.outage_policy == OutagePolicy::StrictHold || req_strict_hold.unwrap_or(false);
        return Ok((ep.group_id.clone(), ep.node_ids.clone(), strict));
    }
    if req_strict_hold == Some(true)
        && let Some(sub_g) = nodes
            .iter()
            .find(|n| n.name == selected_outbound)
            .and_then(|n| n.group.as_deref())
    {
        let sub_pool = sub_group_pool(nodes, sub_g);
        if !sub_pool.is_empty() {
            return Ok((DEFAULT_FAILOVER_GROUP.to_string(), sub_pool, true));
        }
    }
    let all_ids = nodes.iter().map(|n| n.name.clone()).collect();
    Ok((
        DEFAULT_FAILOVER_GROUP.to_string(),
        all_ids,
        req_strict_hold.unwrap_or(false),
    ))
}

pub(super) async fn collect_failover_metrics(
    rt: &DaemonRuntime,
) -> HashMap<String, FailoverNodeMetric> {
    let mut metrics: HashMap<String, FailoverNodeMetric> = rt
        .adaptive_scorer
        .snapshot_all()
        .into_iter()
        .map(|s| {
            (
                s.name,
                FailoverNodeMetric {
                    ewma_rtt_ms: s.ema_rtt_ms,
                    consecutive_failures: s.consecutive_failures,
                    healthy: s.circuit_state != CircuitStateKind::Open,
                },
            )
        })
        .collect();
    for q in rt.ewma.read().await.snapshot().nodes {
        let entry = metrics.entry(q.node).or_default();
        if entry.ewma_rtt_ms.is_none()
            && q.sample_count > 0
            && q.ewma_ttfb_ms.is_finite()
            && q.ewma_ttfb_ms >= 0.0
        {
            entry.ewma_rtt_ms = Some(q.ewma_ttfb_ms.round() as u64);
        }
        entry.consecutive_failures = entry.consecutive_failures.max(q.consecutive_failures);
        entry.healthy &= q.healthy;
    }
    for (name, rtt_ms) in rt.latency_cache.read().await.iter() {
        metrics
            .entry(name.clone())
            .or_default()
            .ewma_rtt_ms
            .get_or_insert(*rtt_ms);
    }
    for name in rt.failed_nodes.read().await.iter() {
        metrics.entry(name.clone()).or_default().healthy = false;
    }
    metrics
}
