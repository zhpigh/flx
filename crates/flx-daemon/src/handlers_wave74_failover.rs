//! Wave 74 EWMA dead-node auto-failover RPC handlers:
//! `health.failover_status` and `health.evaluate_failover`.

use std::collections::HashMap;
use std::time::Instant;

use flx_core::cjson as json;
use flx_core::{
    CircuitStateKind, DEFAULT_FAILOVER_GROUP, EPHEMERAL_POOL_GROUP_ID, FailoverConfig,
    FailoverEvalInput, FailoverNodeMetric, GuardrailError, JsonObj, OutagePolicy, OutboundNode,
    jval,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::ok_connected;
use crate::handlers_wave74_ops::{RPC_META_KEYS, guard_trusted, validate_group_label};
use crate::runtime::DaemonRuntime;
use crate::sub_scheduler::unix_now_ms;

const FAILOVER_STATUS_KEYS: &[&str] = &["group"];
const FAILOVER_EVAL_KEYS: &[&str] = &[
    "group",
    "consecutive_failures",
    "now_ms",
    "strict_hold",
    "failure_threshold",
    "cooldown_ms",
];

pub(crate) async fn handle_failover_status(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "health.failover_status";
    if let Err(env) = guard_trusted(
        rt,
        cat,
        loc,
        step,
        "untrusted_external cannot inspect failover status",
        p,
    )
    .await
    {
        return *env;
    }

    let group = match (|| -> Result<_, GuardrailError> {
        let obj = JsonObj::from_value(p, true)?;
        obj.deny_unknown(FAILOVER_STATUS_KEYS, RPC_META_KEYS)?;
        obj.opt_str("group")?
            .map(|raw| validate_group_label(&raw))
            .transpose()
    })() {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };

    if let Some(ref g) = group
        && g != DEFAULT_FAILOVER_GROUP
        && !rt.failover.has_group(g)
    {
        let in_og = rt.wave31.groups.read().await.get_group(g).is_some();
        let in_sub = rt
            .cp
            .list_nodes()
            .await
            .iter()
            .any(|n| n.group.as_deref() == Some(g.as_str()));
        if !in_og && !in_sub {
            return err_env(cat, loc, step, GuardrailError::not_found(g));
        }
    }

    let snap = rt.failover.status_snapshot(group.as_deref());
    let group_status = group.as_deref().and_then(|_| snap.groups.first().cloned());
    let sv = rt.cp.status().await.state_version;
    ok_connected(
        cat,
        loc,
        step,
        sv,
        json!({
            "state_version": sv,
            "config": jval(&snap.config),
            "total_switches": snap.total_switches,
            "suppressed_flaps": snap.suppressed_flaps,
            "pool_exhausted_count": snap.pool_exhausted_count,
            "groups": jval(&snap.groups),
            "group_status": jval(&group_status),
        }),
    )
}

pub(crate) async fn handle_evaluate_failover(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "health.evaluate_failover";
    let (actor, ctx) = match guard_trusted(
        rt,
        cat,
        loc,
        step,
        "untrusted_external cannot evaluate or trigger outbound failover",
        p,
    )
    .await
    {
        Ok(v) => v,
        Err(env) => return *env,
    };

    let parsed = match parse_eval_params(p, rt.failover.config()) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };

    let status = rt.cp.status().await;
    if !actor.is_human() && status.pending_tx.is_some() {
        return err_env(
            cat,
            loc,
            step,
            GuardrailError::conflict("pending 2PC transaction already active"),
        );
    }
    let nodes = rt.cp.list_nodes().await;
    let (eff_group, pool_ids, strict_hold) = match resolve_failover_pool(
        rt,
        parsed.group.as_deref(),
        &status.selected_outbound,
        &nodes,
        parsed.strict_hold,
    )
    .await
    {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };

    let metrics = collect_failover_metrics(rt).await;
    let current_outbound = if pool_ids.contains(&status.selected_outbound) {
        status.selected_outbound.clone()
    } else if let Some(tracked) = rt
        .failover
        .group_active_outbound(&eff_group)
        .filter(|n| pool_ids.contains(n))
    {
        tracked
    } else {
        pool_ids
            .first()
            .cloned()
            .unwrap_or_else(|| status.selected_outbound.clone())
    };

    let outcome = rt.failover.evaluate(&FailoverEvalInput {
        group: &eff_group,
        current_outbound: &current_outbound,
        pool_node_ids: &pool_ids,
        available_nodes: &nodes,
        metrics: &metrics,
        scorer: &rt.adaptive_scorer,
        consecutive_failures: parsed.consecutive_failures,
        strict_hold,
        now_ms: parsed.now_ms,
        now_instant: Instant::now(),
        config_override: parsed.config_override,
    });

    let mut sv = status.state_version;
    if outcome.switched {
        let reason = format!(
            "health.evaluate_failover group={} from={} to={}",
            outcome.group, outcome.previous_outbound, outcome.selected_outbound
        );
        let apply_global = eff_group == DEFAULT_FAILOVER_GROUP
            || status.selected_outbound == outcome.previous_outbound;
        if apply_global {
            match rt
                .cp
                .propose_select_node_with_context(&actor, &outcome.selected_outbound, &reason, &ctx)
                .await
            {
                Ok(flx_core::ChangeOutcome::Committed { state_version, .. })
                | Ok(flx_core::ChangeOutcome::PendingConfirm { state_version, .. }) => {
                    sv = state_version;
                }
                Err(err) => return err_env(cat, loc, step, err),
            }
        } else {
            let detail = format!(
                "group={},from={},to={},strict_hold={}",
                outcome.group, outcome.previous_outbound, outcome.selected_outbound, strict_hold
            );
            if let Ok(next_sv) = rt
                .cp
                .record_audited_mutation(&actor, "health_failover", &reason, detail, &ctx)
                .await
            {
                sv = next_sv;
            }
        }
    }

    ok_connected(
        cat,
        loc,
        step,
        sv,
        json!({
            "state_version": sv,
            "group": outcome.group,
            "switched": outcome.switched,
            "previous_outbound": outcome.previous_outbound,
            "selected_outbound": outcome.selected_outbound,
            "suppressed_by_cooldown": outcome.suppressed_by_cooldown,
            "strict_hold_preserved": outcome.strict_hold_preserved,
            "pool_exhausted": outcome.pool_exhausted,
            "reason": outcome.reason,
            "selected_ewma_ms": outcome.selected_ewma_ms,
            "total_switches": outcome.total_switches,
            "suppressed_flaps": outcome.suppressed_flaps,
            "failure_threshold": outcome.failure_threshold,
            "cooldown_ms": outcome.cooldown_ms,
            "last_switch": jval(&outcome.last_switch),
        }),
    )
}

struct ParsedEvalParams {
    group: Option<String>,
    consecutive_failures: Option<u32>,
    now_ms: u64,
    strict_hold: Option<bool>,
    config_override: Option<FailoverConfig>,
}

fn parse_eval_params(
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

async fn resolve_failover_pool(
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

async fn collect_failover_metrics(rt: &DaemonRuntime) -> HashMap<String, FailoverNodeMetric> {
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
