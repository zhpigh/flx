//! Wave 74 pure L1 RPC handlers:
//! - Subscription silent auto-refresh scheduler: `sub.schedule_set`, `sub.schedule_status`, `sub.schedule_tick`
//! - EWMA dead-node auto-failover engine: `health.failover_status`, `health.evaluate_failover`
//!
//! Enforces `0600` UDS auth, `deny_unknown`, strict trim, `untrusted_external` fail-closed
//! rejection (`UNAUTHORIZED`), zero subscription URL/token leakage, and `StrictHold` boundaries.

#[path = "handlers_wave74_failover.rs"]
mod failover_rpc;

use std::future::Future;
use std::pin::Pin;

use flx_core::cjson as json;
use flx_core::{Actor, GuardrailError, JsonObj, PendingTransaction, PlaneContext, jval};
use flx_i18n::{EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, params};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_sub::is_strict_human;
use crate::handlers_util::{ok_connected, parse_trusted_ctx};
use crate::runtime::DaemonRuntime;
use crate::sub_scheduler::runner::run_scheduled_refresh_tick;
use crate::sub_scheduler::{unix_now_ms, validate_interval_secs, validate_sub_id};
use crate::sync_pipe::rpc_parse::validate_actor_kind;
use crate::tunnel::guard::contains_control_or_invisible;

pub(crate) fn validate_group_label(raw: &str) -> Result<String, GuardrailError> {
    if raw.is_empty()
        || raw.trim() != raw
        || raw.len() > flx_core::MAX_SUBSCRIPTION_GROUP_LEN
        || contains_control_or_invisible(raw)
    {
        return Err(GuardrailError::invalid_argument(
            "group",
            "group must be 1..=128 trimmed printable bytes without control/invisible chars",
        ));
    }
    Ok(raw.to_string())
}

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

pub(crate) const RPC_META_KEYS: &[&str] = &[
    "actor_kind",
    "actor_id",
    "client_plane",
    "qos_class",
    "trust",
    "locale",
];
const SUB_SCHED_SET_KEYS: &[&str] = &["sub_id", "enabled", "interval_secs"];
const SUB_SCHED_STATUS_KEYS: &[&str] = &["sub_id"];
const SUB_SCHED_TICK_KEYS: &[&str] = &["sub_id", "now_ms", "force"];

/// Dispatch Wave 74 `sub.schedule_*` and `health.*failover*` RPC methods.
pub(crate) fn try_route_wave74_ops_rpc<'a>(
    rt: &'a DaemonRuntime,
    cat: &'a LocaleCatalog,
    loc: &'a str,
    method: &str,
    p: &'a Value,
) -> Option<BoxRpcFuture<'a>> {
    match method {
        "sub.schedule_set" => Some(Box::pin(handle_sub_schedule_set(rt, cat, loc, p))),
        "sub.schedule_status" => Some(Box::pin(handle_sub_schedule_status(rt, cat, loc, p))),
        "sub.schedule_tick" => Some(Box::pin(handle_sub_schedule_tick(rt, cat, loc, p))),
        "health.failover_status" => Some(Box::pin(failover_rpc::handle_failover_status(
            rt, cat, loc, p,
        ))),
        "health.evaluate_failover" => Some(Box::pin(failover_rpc::handle_evaluate_failover(
            rt, cat, loc, p,
        ))),
        _ => crate::handlers_wave73_stream::try_route_wave73_stream_rpc(rt, cat, loc, method, p),
    }
}

pub(crate) fn approval_required_env(
    cat: &LocaleCatalog,
    loc: &str,
    step: &'static str,
    tx: &PendingTransaction,
    facts: Value,
) -> ResponseEnvelope {
    ResponseEnvelope::build(
        cat,
        loc,
        EnvelopeInput {
            ok: true,
            code: ResponseCode::ApprovalRequired,
            step_id: Some(step.to_string()),
            retryable: false,
            facts,
            message_key: MessageKey::ErrApprovalRequired,
            params: params(&[
                ("tx_id", &tx.tx_id),
                ("deadline_ms", &tx.deadline_ms.to_string()),
            ]),
            next_action_key: Some(MessageKey::NextConfirmOrWaitRollback),
            next_action_params: params(&[("tx_id", &tx.tx_id)]),
            diagnostic: None,
        },
    )
}

pub(crate) async fn guard_trusted(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    step: &'static str,
    deny: &'static str,
    p: &Value,
) -> Result<(Actor, PlaneContext), Box<ResponseEnvelope>> {
    if let Err(err) = validate_actor_kind(p) {
        return Err(Box::new(err_env(cat, loc, step, err)));
    }
    parse_trusted_ctx(rt, cat, loc, p, (step, step), deny)
        .await
        .map_err(Box::new)
}

async fn handle_sub_schedule_set(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "sub.schedule_set";
    let (actor, ctx) = match guard_trusted(
        rt,
        cat,
        loc,
        step,
        "untrusted_external cannot configure subscription auto-refresh schedules",
        p,
    )
    .await
    {
        Ok(v) => v,
        Err(env) => return *env,
    };
    if !is_strict_human(&actor, p) {
        return err_env(
            cat,
            loc,
            step,
            GuardrailError::unauthorized(step, "subscription schedule mutation is human-only"),
        );
    }

    let (sub_id, enabled, interval_secs) = match (|| -> Result<_, GuardrailError> {
        let obj = JsonObj::from_value(p, false)?;
        obj.deny_unknown(SUB_SCHED_SET_KEYS, RPC_META_KEYS)?;
        let sid = validate_sub_id(&obj.req_str("sub_id")?)?;
        let en = obj.opt_bool("enabled")?;
        let iv = obj
            .opt_u64("interval_secs")?
            .map(validate_interval_secs)
            .transpose()?;
        Ok((sid, en, iv))
    })() {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };

    let exists = rt
        .subscriptions
        .read()
        .await
        .iter()
        .any(|s| s.group == sub_id);
    if !exists {
        return err_env(cat, loc, step, GuardrailError::not_found(&sub_id));
    }

    let view = match rt
        .sub_scheduler
        .set_schedule(&sub_id, enabled, interval_secs, unix_now_ms())
    {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let detail = format!(
        "sub_id={},enabled={},interval_secs={}",
        view.sub_id, view.enabled, view.interval_secs
    );
    match rt
        .cp
        .record_audited_mutation(&actor, "sub_schedule_set", step, detail, &ctx)
        .await
    {
        Ok(sv) => ok_connected(
            cat,
            loc,
            step,
            sv,
            json!({
                "state_version": sv,
                "sub_id": view.sub_id,
                "enabled": view.enabled,
                "interval_secs": view.interval_secs,
                "next_run_at_ms": view.next_run_at_ms,
                "consecutive_failures": view.consecutive_failures,
                "backoff_secs": view.backoff_secs,
                "schedule": jval(&view),
            }),
        ),
        Err(err) => err_env(cat, loc, step, err),
    }
}

async fn handle_sub_schedule_status(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "sub.schedule_status";
    if let Err(env) = guard_trusted(
        rt,
        cat,
        loc,
        step,
        "untrusted_external cannot inspect subscription scheduler status",
        p,
    )
    .await
    {
        return *env;
    }

    let sub_id = match (|| -> Result<_, GuardrailError> {
        let obj = JsonObj::from_value(p, true)?;
        obj.deny_unknown(SUB_SCHED_STATUS_KEYS, RPC_META_KEYS)?;
        obj.opt_str("sub_id")?
            .map(|raw| validate_sub_id(&raw))
            .transpose()
    })() {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };

    let sv = rt.cp.status().await.state_version;
    if let Some(sid) = sub_id {
        let Some(view) = rt.sub_scheduler.get_schedule(&sid) else {
            return err_env(cat, loc, step, GuardrailError::not_found(&sid));
        };
        return ok_connected(
            cat,
            loc,
            step,
            sv,
            json!({
                "state_version": sv,
                "sub_id": view.sub_id,
                "enabled": view.enabled,
                "interval_secs": view.interval_secs,
                "next_run_at_ms": view.next_run_at_ms,
                "last_attempt_at_ms": view.last_attempt_at_ms,
                "last_success_at_ms": view.last_success_at_ms,
                "last_error_code": view.last_error_code,
                "consecutive_failures": view.consecutive_failures,
                "backoff_secs": view.backoff_secs,
                "total_refreshes": view.total_refreshes,
                "total_preserved_on_error": view.total_preserved_on_error,
                "schedule": jval(&view),
            }),
        );
    }

    let all = rt.sub_scheduler.status_all();
    ok_connected(
        cat,
        loc,
        step,
        sv,
        json!({
            "state_version": sv,
            "max_scheduled_subs": all.max_scheduled_subs,
            "scheduled_count": all.scheduled_count,
            "enabled_count": all.enabled_count,
            "total_refreshes": all.total_refreshes,
            "total_preserved_on_error": all.total_preserved_on_error,
            "schedules": jval(&all.schedules),
        }),
    )
}

async fn handle_sub_schedule_tick(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "sub.schedule_tick";
    let (actor, ctx) = match guard_trusted(
        rt,
        cat,
        loc,
        step,
        "untrusted_external cannot trigger subscription refresh ticks",
        p,
    )
    .await
    {
        Ok(v) => v,
        Err(env) => return *env,
    };
    if !is_strict_human(&actor, p) {
        return err_env(
            cat,
            loc,
            step,
            GuardrailError::unauthorized(step, "subscription refresh tick is human-only"),
        );
    }

    let (sub_id, now_ms, force) = match (|| -> Result<_, GuardrailError> {
        let obj = JsonObj::from_value(p, true)?;
        obj.deny_unknown(SUB_SCHED_TICK_KEYS, RPC_META_KEYS)?;
        let sid = obj
            .opt_str("sub_id")?
            .map(|raw| validate_sub_id(&raw))
            .transpose()?;
        let now = obj.opt_u64("now_ms")?.unwrap_or_else(unix_now_ms);
        let frc = obj.opt_bool("force")?.unwrap_or(false);
        Ok((sid, now, frc))
    })() {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };

    let report = match run_scheduled_refresh_tick(
        rt,
        &actor,
        &ctx,
        sub_id.as_deref(),
        now_ms,
        force,
    )
    .await
    {
        Ok(r) => r,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let sv = rt.cp.status().await.state_version;
    ok_connected(
        cat,
        loc,
        step,
        sv,
        json!({
            "state_version": sv,
            "now_ms": report.now_ms,
            "checked_count": report.checked_count,
            "refreshed_count": report.refreshed_count,
            "preserved_on_error_count": report.preserved_on_error_count,
            "skipped_count": report.skipped_count,
            "results": jval(&report.results),
        }),
    )
}
