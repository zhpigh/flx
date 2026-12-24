//! Atomic zero-loss silent subscription refresh runner.
//!
//! Reuses `crate::sub_fetch::fetch_subscription_body` (full SSRF + DNS pinning + 3-hop redirect
//! protection) and `crate::sub_parse::parse_subscription_body_with_opts`, and NEVER holds locks
//! across `.await` or mutates existing nodes on error/empty/SSRF responses.

use std::time::{SystemTime, UNIX_EPOCH};

use flx_core::{
    Actor, GuardrailError, PlaneContext, SubscriptionMeta, is_reserved_outbound_name,
    save_subscriptions_atomic, upsert_subscription_meta,
};

use crate::handlers_sub_upsert::persist_sub_sync_error;
use crate::runtime::DaemonRuntime;
use crate::sub_fetch_opts::{SubFetchOptions, fetch_subscription_body_with_opts};
use crate::sub_parse::parse_subscription_body_with_opts;
use crate::sub_scheduler::{
    SubScheduleView, SubTickItemOutcome, SubTickItemResult, SubTickReport,
    map_guardrail_error_code, unix_now_ms,
};

const SILENT_REFRESH_TIMEOUT_SECS: u64 = 15;

fn unix_now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Execute scheduled silent refreshes for either a single `sub_id` or all scheduled subscriptions.
/// Never holds any lock across network I/O; preserves 100% of existing nodes on any error.
pub async fn run_scheduled_refresh_tick(
    rt: &DaemonRuntime,
    actor: &Actor,
    ctx: &PlaneContext,
    sub_id_filter: Option<&str>,
    now_ms: u64,
    force: bool,
) -> Result<SubTickReport, GuardrailError> {
    let candidates: Vec<SubScheduleView> = if let Some(sid) = sub_id_filter {
        let Some(view) = rt.sub_scheduler.get_schedule(sid) else {
            return Err(GuardrailError::not_found(sid));
        };
        vec![view]
    } else {
        rt.sub_scheduler.status_all().schedules
    };

    let mut results = Vec::with_capacity(candidates.len());
    let mut refreshed_count = 0usize;
    let mut preserved_on_error_count = 0usize;
    let mut skipped_count = 0usize;

    for sched in candidates {
        if !force {
            if !sched.enabled {
                skipped_count += 1;
                results.push(skipped_item(&sched, SubTickItemOutcome::SkippedDisabled));
                continue;
            }
            if sched.next_run_at_ms.is_none_or(|next| next > now_ms) {
                skipped_count += 1;
                results.push(skipped_item(&sched, SubTickItemOutcome::SkippedNotDue));
                continue;
            }
        }
        let Some(_inflight) = rt.sub_scheduler.try_acquire_in_flight(&sched.sub_id) else {
            skipped_count += 1;
            results.push(skipped_item(&sched, SubTickItemOutcome::SkippedInFlight));
            continue;
        };

        let item = execute_one_silent_refresh(rt, actor, ctx, &sched, now_ms).await;
        match item.outcome {
            SubTickItemOutcome::Refreshed => refreshed_count += 1,
            SubTickItemOutcome::PreservedOnError => preserved_on_error_count += 1,
            _ => skipped_count += 1,
        }
        results.push(item);
    }

    Ok(SubTickReport {
        now_ms,
        checked_count: results.len(),
        refreshed_count,
        preserved_on_error_count,
        skipped_count,
        results,
    })
}

/// Non-blocking background timer entry point spawned from `server.rs` when `has_due` is true.
pub async fn run_background_due_refreshes(rt: &DaemonRuntime) {
    let now_ms = unix_now_ms();
    if !rt.sub_scheduler.has_due(now_ms) {
        return;
    }
    let actor = Actor::Human("sub_scheduler".to_string());
    let ctx = PlaneContext::default();
    if let Ok(report) = run_scheduled_refresh_tick(rt, &actor, &ctx, None, now_ms, false).await
        && report.refreshed_count > 0
    {
        let _ = rt.reconcile_mixed_routing().await;
    }
}

fn skipped_item(sched: &SubScheduleView, outcome: SubTickItemOutcome) -> SubTickItemResult {
    SubTickItemResult {
        sub_id: sched.sub_id.clone(),
        outcome,
        preserved_existing_nodes: true,
        imported_count: 0,
        removed_count: 0,
        total_nodes: 0,
        error_code: sched.last_error_code.clone(),
        consecutive_failures: sched.consecutive_failures,
        backoff_secs: sched.backoff_secs,
        next_run_at_ms: sched.next_run_at_ms,
    }
}

async fn execute_one_silent_refresh(
    rt: &DaemonRuntime,
    actor: &Actor,
    ctx: &PlaneContext,
    sched: &SubScheduleView,
    now_ms: u64,
) -> SubTickItemResult {
    let sub_id = &sched.sub_id;

    // 1. Snapshot SubscriptionMeta briefly, then drop read lock BEFORE network I/O.
    let meta_opt = {
        let guard = rt.subscriptions.read().await;
        guard.iter().find(|s| s.group == *sub_id).cloned()
    };
    let Some(meta) = meta_opt else {
        return record_preserved_error(rt, actor, ctx, sub_id, now_ms, "ERR_SUB_NOT_FOUND").await;
    };

    // 2. Fetch + parse with full SSRF defense (NO locks held across .await).
    let allow_lb = rt.allow_loopback_sub_fetch();
    let proxy_addr = rt.mixed.read().await.as_ref().map(|h| h.listen_addr);
    let opts = SubFetchOptions {
        fetch_via: meta.fetch_via,
        user_agent: meta.user_agent.clone(),
        proxy_addr,
    };
    let fetched = match fetch_subscription_body_with_opts(
        meta.fetch_url(),
        SILENT_REFRESH_TIMEOUT_SECS,
        allow_lb,
        &opts,
    )
    .await
    {
        Ok(v) => v,
        Err(err) => {
            let code = map_guardrail_error_code(&err);
            let msg = err.diagnostic.clone().unwrap_or_else(|| code.to_string());
            persist_sub_sync_error(rt, sub_id, &msg).await;
            return record_preserved_error(rt, actor, ctx, sub_id, now_ms, code).await;
        }
    };

    let parsed = match parse_subscription_body_with_opts(&fetched.body, sub_id, false, allow_lb) {
        Ok(v) if v.nodes.iter().any(|n| !is_reserved_outbound_name(&n.name)) => v,
        Ok(_) => {
            return record_preserved_error(rt, actor, ctx, sub_id, now_ms, "ERR_SUB_EMPTY_PAYLOAD")
                .await;
        }
        Err(err) => {
            let code = map_guardrail_error_code(&err);
            return record_preserved_error(rt, actor, ctx, sub_id, now_ms, code).await;
        }
    };

    // 3. Atomic hot-swap: verify subscription still exists, persist subscriptions.json + profile,
    //    and roll back subscriptions.json if profile commit fails.
    let audit_reason = format!("sub.schedule_tick sub_id={sub_id}");
    let mut sub_guard = rt.subscriptions.write().await;
    let Some(live_meta) = sub_guard.iter().find(|s| s.group == *sub_id).cloned() else {
        drop(sub_guard);
        return record_preserved_error(rt, actor, ctx, sub_id, now_ms, "ERR_SUB_NOT_FOUND").await;
    };

    let next_entry = match SubscriptionMeta::new(
        sub_id,
        live_meta.fetch_url(),
        parsed.nodes.len(),
        fetched.userinfo,
        unix_now_secs(),
        sched.interval_secs,
    )
    .and_then(|m| m.with_fetch_options(live_meta.fetch_via, &live_meta.user_agent, None))
    {
        Ok(e) => e,
        Err(err) => {
            drop(sub_guard);
            let code = map_guardrail_error_code(&err);
            return record_preserved_error(rt, actor, ctx, sub_id, now_ms, code).await;
        }
    };
    let mut next_subs = sub_guard.clone();
    if let Err(err) = upsert_subscription_meta(&mut next_subs, next_entry) {
        drop(sub_guard);
        let code = map_guardrail_error_code(&err);
        return record_preserved_error(rt, actor, ctx, sub_id, now_ms, code).await;
    }

    let path_opt = rt.subscriptions_path.lock().ok().and_then(|g| g.clone());
    if let Some(ref path) = path_opt
        && save_subscriptions_atomic(path, &next_subs).is_err()
    {
        drop(sub_guard);
        return record_preserved_error(rt, actor, ctx, sub_id, now_ms, "ERR_SUB_PERSIST_FAILED")
            .await;
    }

    let (imported_count, removed_count, total_nodes) = match rt
        .cp
        .replace_group_nodes_with_context(actor, sub_id, parsed.nodes, &audit_reason, ctx)
        .await
    {
        Ok(counts) => counts,
        Err(err) => {
            if let Some(ref path) = path_opt {
                let _ = save_subscriptions_atomic(path, &sub_guard);
            }
            drop(sub_guard);
            let code = map_guardrail_error_code(&err);
            return record_preserved_error(rt, actor, ctx, sub_id, now_ms, code).await;
        }
    };

    *sub_guard = next_subs;
    drop(sub_guard);

    let updated = rt.sub_scheduler.record_success(sub_id, now_ms);
    let detail = format!(
        "sub_id={sub_id},imported={imported_count},removed={removed_count},total={total_nodes}"
    );
    let _ = rt
        .cp
        .record_audited_mutation(actor, "sub_schedule_refresh", &audit_reason, detail, ctx)
        .await;

    SubTickItemResult {
        sub_id: sub_id.clone(),
        outcome: SubTickItemOutcome::Refreshed,
        preserved_existing_nodes: false,
        imported_count,
        removed_count,
        total_nodes,
        error_code: None,
        consecutive_failures: updated.as_ref().map_or(0, |v| v.consecutive_failures),
        backoff_secs: updated.as_ref().map_or(0, |v| v.backoff_secs),
        next_run_at_ms: updated.and_then(|v| v.next_run_at_ms),
    }
}

async fn record_preserved_error(
    rt: &DaemonRuntime,
    actor: &Actor,
    ctx: &PlaneContext,
    sub_id: &str,
    now_ms: u64,
    error_code: &str,
) -> SubTickItemResult {
    let total_nodes = rt.cp.list_nodes().await.len();
    let updated = rt.sub_scheduler.record_failure(sub_id, now_ms, error_code);
    let consecutive_failures = updated.as_ref().map_or(1, |v| v.consecutive_failures);
    let backoff_secs = updated.as_ref().map_or(300, |v| v.backoff_secs);
    let next_run_at_ms = updated.and_then(|v| v.next_run_at_ms);

    let audit_reason = format!("sub.schedule_tick preserved sub_id={sub_id}");
    let detail = format!(
        "sub_id={sub_id},error_code={error_code},consecutive_failures={consecutive_failures},backoff_secs={backoff_secs},preserved=true"
    );
    let _ = rt
        .cp
        .record_audited_mutation(actor, "sub_schedule_preserved", &audit_reason, detail, ctx)
        .await;

    SubTickItemResult {
        sub_id: sub_id.to_string(),
        outcome: SubTickItemOutcome::PreservedOnError,
        preserved_existing_nodes: true,
        imported_count: 0,
        removed_count: 0,
        total_nodes,
        error_code: Some(error_code.to_string()),
        consecutive_failures,
        backoff_secs,
        next_run_at_ms,
    }
}
