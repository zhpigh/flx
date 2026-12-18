//! Wave 74 EWMA dead-node auto-failover RPC handlers:
//! `health.failover_status` and `health.evaluate_failover`.

#[path = "handlers_wave74_failover_util.rs"]
mod util;

use std::time::Instant;

use flx_core::cjson as json;
use flx_core::{DEFAULT_FAILOVER_GROUP, FailoverEvalInput, GuardrailError, JsonObj, jval};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::ok_connected;
use crate::handlers_wave74_ops::{
    RPC_META_KEYS, approval_required_env, guard_trusted, validate_group_label,
};
use crate::runtime::DaemonRuntime;
use util::{collect_failover_metrics, parse_eval_params, resolve_failover_pool};

const FAILOVER_STATUS_KEYS: &[&str] = &["group"];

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

    let preview = rt.failover.preview_evaluate(&FailoverEvalInput {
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
    let outcome = if preview.switched {
        let reason = format!(
            "health.evaluate_failover group={} from={} to={}",
            preview.group, preview.previous_outbound, preview.selected_outbound
        );
        let apply_global = eff_group == DEFAULT_FAILOVER_GROUP
            || status.selected_outbound == preview.previous_outbound;
        if apply_global {
            match rt
                .cp
                .propose_select_node_with_context(&actor, &preview.selected_outbound, &reason, &ctx)
                .await
            {
                Ok(flx_core::ChangeOutcome::Committed { state_version, .. }) => {
                    sv = state_version;
                    rt.failover.commit_evaluation(&preview)
                }
                Ok(flx_core::ChangeOutcome::PendingConfirm { state_version, tx }) => {
                    let snap = rt.failover.status_snapshot(Some(&preview.group));
                    let cur_last = snap.groups.first().and_then(|g| g.last_switch.clone());
                    return approval_required_env(
                        cat,
                        loc,
                        step,
                        &tx,
                        json!({
                            "state_version": state_version,
                            "committed": false,
                            "pending_tx": jval(&tx),
                            "group": preview.group,
                            "switched": false,
                            "previous_outbound": preview.previous_outbound,
                            "selected_outbound": preview.previous_outbound,
                            "proposed_outbound": preview.selected_outbound,
                            "suppressed_by_cooldown": false,
                            "strict_hold_preserved": preview.strict_hold_preserved,
                            "pool_exhausted": false,
                            "reason": "approval_required",
                            "selected_ewma_ms": preview.selected_ewma_ms,
                            "total_switches": snap.total_switches,
                            "suppressed_flaps": snap.suppressed_flaps,
                            "failure_threshold": preview.failure_threshold,
                            "cooldown_ms": preview.cooldown_ms,
                            "last_switch": jval(&cur_last),
                        }),
                    );
                }
                Err(err) => return err_env(cat, loc, step, err),
            }
        } else {
            if !actor.is_human() {
                return err_env(
                    cat,
                    loc,
                    step,
                    GuardrailError::unauthorized(
                        step,
                        "AI non-global group failover requires human approval",
                    ),
                );
            }
            let detail = format!(
                "group={},from={},to={},strict_hold={}",
                preview.group, preview.previous_outbound, preview.selected_outbound, strict_hold
            );
            match rt
                .cp
                .record_audited_mutation(&actor, "health_failover", &reason, detail, &ctx)
                .await
            {
                Ok(next_sv) => {
                    sv = next_sv;
                    rt.failover.commit_evaluation(&preview)
                }
                Err(err) => return err_env(cat, loc, step, err),
            }
        }
    } else if actor.is_human() {
        rt.failover.commit_evaluation(&preview)
    } else {
        preview
    };

    ok_connected(
        cat,
        loc,
        step,
        sv,
        json!({
            "state_version": sv,
            "committed": true,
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
