//! Wave 60 RPC handlers:
//! - Live connection & rule-hit diagnostics: `conn.list`, `conn.close`, `conn.close_all`, `conn.stats`
//! - Multi-circle & proxy seamless roaming: `network.roam` (alias `mesh.roam`), `network.roam_status`
//!
//! Enforces strict `deny_unknown`, `trim`, whitelist validation, `untrusted_external`
//! fail-closed rejection, and audit logging on every mutating RPC.

use std::future::Future;
use std::pin::Pin;

use flx_core::cjson as json;
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::conn_tracker::rpc_parse::{
    parse_conn_close, parse_conn_close_all, parse_conn_list, parse_empty_params, parse_network_roam,
};
use crate::handlers::err_env;
use crate::handlers_util::ok_connected;
use crate::runtime::DaemonRuntime;

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

/// Dispatch Wave 60 `conn.*` and `network.roam*` RPC methods.
pub(crate) fn try_route_wave60_rpc<'a>(
    rt: &'a DaemonRuntime,
    cat: &'a LocaleCatalog,
    loc: &'a str,
    method: &str,
    p: &'a Value,
) -> Option<BoxRpcFuture<'a>> {
    match method {
        "conn.list" => Some(Box::pin(handle_wave60_sync(rt, cat, loc, 0, p))),
        "conn.close" => Some(Box::pin(handle_wave60_sync(rt, cat, loc, 1, p))),
        "conn.close_all" => Some(Box::pin(handle_wave60_sync(rt, cat, loc, 2, p))),
        "conn.stats" => Some(Box::pin(handle_wave60_sync(rt, cat, loc, 3, p))),
        "network.roam_status" => Some(Box::pin(handle_wave60_sync(rt, cat, loc, 4, p))),
        "network.roam" | "mesh.roam" => Some(Box::pin(handle_network_roam(rt, cat, loc, p))),
        _ => crate::handlers_wave90_diag::try_route_wave90_diag_rpc(rt, cat, loc, method, p),
    }
}

fn guard_trusted_call<'a>(
    rt: &'a DaemonRuntime,
    cat: &'a LocaleCatalog,
    loc: &'a str,
    step: &'static str,
    p: &'a Value,
    deny_detail: &'static str,
) -> crate::runtime_helpers::BoxGuardFut<'a> {
    rt.guard_trusted(cat, loc, step, p, deny_detail)
}

async fn handle_wave60_sync(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    op: u8,
    p: &Value,
) -> ResponseEnvelope {
    let (step, deny) = match op {
        0 => (
            "conn.list",
            "untrusted_external cannot inspect live connections",
        ),
        1 => (
            "conn.close",
            "untrusted_external cannot close active connections",
        ),
        2 => (
            "conn.close_all",
            "untrusted_external cannot bulk-close active connections",
        ),
        3 => (
            "conn.stats",
            "untrusted_external cannot inspect connection stats",
        ),
        _ => (
            "network.roam_status",
            "untrusted_external cannot inspect network roam status",
        ),
    };
    let (actor, ctx) = match guard_trusted_call(rt, cat, loc, step, p, deny).await {
        Ok(v) => v,
        Err(env) => return *env,
    };
    match op {
        0 | 3 | 4 => {
            let sv = rt.state_version().await;
            let res = match op {
                0 => eval_conn_list(rt, sv, p),
                3 => eval_conn_stats(rt, sv, p),
                _ => eval_roam_status(rt, sv, p),
            };
            match res {
                Ok(facts) => ok_connected(cat, loc, step, sv, facts),
                Err(err) => err_env(cat, loc, step, err),
            }
        }
        1 => {
            let (id, reason) = match parse_conn_close(p) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let closed = rt.conn_tracker.close(&id);
            let detail = format!("id={id},closed={closed}");
            match rt
                .audit_mutation(&actor, "conn_close", &reason, detail, &ctx)
                .await
            {
                Ok(sv) => ok_connected(
                    cat,
                    loc,
                    step,
                    sv,
                    json!({ "state_version": sv, "id": id, "closed": closed, "cancelled": closed }),
                ),
                Err(err) => err_env(cat, loc, step, err),
            }
        }
        _ => {
            let input = match parse_conn_close_all(p) {
                Ok(v) => v,
                Err(err) => return err_env(cat, loc, step, err),
            };
            let closed_ids = rt.conn_tracker.close_matching(
                input.outbound.as_deref(),
                input.circle_id.as_deref(),
                input.rule_type.as_deref(),
            );
            let closed_count = closed_ids.len();
            let remaining_active = rt.conn_tracker.stats().active_count;
            let detail = format!(
                "closed_count={closed_count},outbound={},circle_id={},rule_type={}",
                input.outbound.as_deref().unwrap_or("*"),
                input.circle_id.as_deref().unwrap_or("*"),
                input.rule_type.as_deref().unwrap_or("*"),
            );
            match rt
                .audit_mutation(&actor, "conn_close_all", &input.reason, detail, &ctx)
                .await
            {
                Ok(sv) => ok_connected(
                    cat,
                    loc,
                    step,
                    sv,
                    json!({
                        "state_version": sv, "closed_count": closed_count,
                        "closed_ids": closed_ids, "remaining_active": remaining_active,
                        "outbound": input.outbound, "circle_id": input.circle_id,
                        "rule_type": input.rule_type,
                    }),
                ),
                Err(err) => err_env(cat, loc, step, err),
            }
        }
    }
}

#[inline(never)]
fn eval_conn_list(
    rt: &DaemonRuntime,
    sv: u64,
    p: &Value,
) -> Result<Value, flx_core::GuardrailError> {
    let filter = parse_conn_list(p)?;
    let page = rt.conn_tracker.list(&filter);
    Ok(json!({
        "state_version": sv, "state": page.state.as_str(), "count": page.connections.len(),
        "total_matched": page.total_matched, "active_count": page.active_count,
        "closed_history_count": page.closed_history_count, "connections": &page.connections,
    }))
}

#[inline(never)]
fn eval_conn_stats(
    rt: &DaemonRuntime,
    sv: u64,
    p: &Value,
) -> Result<Value, flx_core::GuardrailError> {
    parse_empty_params(p)?;
    let stats = rt.conn_tracker.stats();
    Ok(json!({
        "state_version": sv, "active_count": stats.active_count,
        "closed_history_count": stats.closed_history_count,
        "max_active_conns": stats.max_active_conns,
        "max_history_conns": stats.max_history_conns,
        "total_opened": stats.total_opened, "total_closed": stats.total_closed,
        "total_upload_bytes": stats.total_upload_bytes,
        "total_download_bytes": stats.total_download_bytes,
        "by_outbound": &stats.by_outbound,
    }))
}

#[inline(never)]
fn eval_roam_status(
    rt: &DaemonRuntime,
    sv: u64,
    p: &Value,
) -> Result<Value, flx_core::GuardrailError> {
    parse_empty_params(p)?;
    let status = rt.roam.status();
    Ok(json!({
        "state_version": sv, "roam_epoch": status.roam_epoch, "roam_count": status.roam_count,
        "suppressed_debounces": status.suppressed_debounces, "in_flight": status.in_flight,
        "last_roam_at_ms": status.last_roam_at_ms, "last_reason": status.last_reason,
        "last_circle_id": status.last_circle_id, "closed_conns": status.closed_conns,
        "closed_tunnels": status.closed_tunnels, "refreshed_circles": status.refreshed_circles,
        "refreshed_peers": status.refreshed_peers,
        "skipped_revoked_peers": status.skipped_revoked_peers,
        "ladder_reset": status.ladder_reset,
        "ladder_scopes_refreshed": status.ladder_scopes_refreshed,
        "circle_probe_timestamps_ms": &status.circle_probe_timestamps_ms,
    }))
}

async fn handle_network_roam(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "network.roam";
    let (actor, ctx) = match guard_trusted_call(
        rt,
        cat,
        loc,
        step,
        p,
        "untrusted_external cannot trigger network roaming recovery",
    )
    .await
    {
        Ok(v) => v,
        Err(env) => return *env,
    };
    let req = match parse_network_roam(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let report = match rt.roam.execute(rt, req).await {
        Ok(r) => r,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let detail = format!(
        "reason={},circle={},debounced={},epoch={},closed_conns={},closed_tunnels={},refreshed_circles={},ladder_reset={}",
        report.reason.as_str(),
        report.circle_id.as_deref().unwrap_or("*"),
        report.debounced,
        report.roam_epoch,
        report.closed_conns,
        report.closed_tunnels,
        report.refreshed_circles.len(),
        report.ladder_reset
    );
    let sv = match rt
        .audit_mutation(&actor, "network_roam", report.reason.as_str(), detail, &ctx)
        .await
    {
        Ok(sv) => sv,
        Err(err) => return err_env(cat, loc, step, err),
    };
    ok_connected(
        cat,
        loc,
        step,
        sv,
        json!({
            "state_version": sv,
            "debounced": report.debounced,
            "roam_epoch": report.roam_epoch,
            "roam_count": report.roam_count,
            "reason": report.reason,
            "circle_id": report.circle_id,
            "close_stale_conns": report.close_stale_conns,
            "probe_timeout_ms": report.probe_timeout_ms,
            "closed_conns": report.closed_conns,
            "closed_tunnels": report.closed_tunnels,
            "refreshed_circles": report.refreshed_circles,
            "refreshed_peers": report.refreshed_peers,
            "skipped_revoked_peers": report.skipped_revoked_peers,
            "ladder_reset": report.ladder_reset,
            "ladder_scopes_refreshed": report.ladder_scopes_refreshed,
            "cleared_sessions": report.cleared_sessions,
            "cleared_dns_entries": report.cleared_dns_entries,
            "utun_lease_generation": report.utun_lease_generation,
            "utun_dns_lease_epoch": report.utun_dns_lease_epoch,
            "recovery_us": report.recovery_us,
            "last_roam_at_ms": report.last_roam_at_ms,
        }),
    )
}
