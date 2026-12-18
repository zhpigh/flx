//! Wave 60 RPC handlers:
//! - Live connection & rule-hit diagnostics: `conn.list`, `conn.close`, `conn.close_all`, `conn.stats`
//! - Multi-circle & proxy seamless roaming: `network.roam` (alias `mesh.roam`), `network.roam_status`
//!
//! Enforces strict `deny_unknown`, `trim`, whitelist validation, `untrusted_external`
//! fail-closed rejection, and audit logging on every mutating RPC.

use std::future::Future;
use std::pin::Pin;

use flx_core::cjson as json;
use flx_core::jval;
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::conn_tracker::rpc_parse::{
    parse_conn_close, parse_conn_close_all, parse_conn_list, parse_empty_params,
    parse_network_roam, validate_actor_kind,
};
use crate::handlers::err_env;
use crate::handlers_util::{ok_connected, parse_trusted_ctx};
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
        "conn.list" => Some(Box::pin(handle_conn_list(rt, cat, loc, p))),
        "conn.close" => Some(Box::pin(handle_conn_close(rt, cat, loc, p))),
        "conn.close_all" => Some(Box::pin(handle_conn_close_all(rt, cat, loc, p))),
        "conn.stats" => Some(Box::pin(handle_conn_stats(rt, cat, loc, p))),
        "network.roam" | "mesh.roam" => Some(Box::pin(handle_network_roam(rt, cat, loc, p))),
        "network.roam_status" => Some(Box::pin(handle_network_roam_status(rt, cat, loc, p))),
        _ => None,
    }
}

async fn guard_trusted_call(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    step: &'static str,
    p: &Value,
    deny_detail: &'static str,
) -> Result<(flx_core::Actor, flx_core::PlaneContext), Box<ResponseEnvelope>> {
    if let Err(err) = validate_actor_kind(p) {
        return Err(Box::new(err_env(cat, loc, step, err)));
    }
    parse_trusted_ctx(rt, cat, loc, p, (step, step), deny_detail)
        .await
        .map_err(Box::new)
}

async fn handle_conn_list(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "conn.list";
    if let Err(env) = guard_trusted_call(
        rt,
        cat,
        loc,
        step,
        p,
        "untrusted_external cannot inspect live connections",
    )
    .await
    {
        return *env;
    }
    let filter = match parse_conn_list(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let page = rt.conn_tracker.list(&filter);
    let sv = rt.cp.status().await.state_version;
    ok_connected(
        cat,
        loc,
        step,
        sv,
        json!({
            "state_version": sv,
            "state": page.state.as_str(),
            "count": page.connections.len(),
            "total_matched": page.total_matched,
            "active_count": page.active_count,
            "closed_history_count": page.closed_history_count,
            "connections": jval(&page.connections),
        }),
    )
}

async fn handle_conn_close(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "conn.close";
    let (actor, ctx) = match guard_trusted_call(
        rt,
        cat,
        loc,
        step,
        p,
        "untrusted_external cannot close active connections",
    )
    .await
    {
        Ok(v) => v,
        Err(env) => return *env,
    };
    let (id, reason) = match parse_conn_close(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, step, err),
    };
    let closed = rt.conn_tracker.close(&id);
    let detail = format!("id={id},closed={closed}");
    let sv = match rt
        .cp
        .record_audited_mutation(&actor, "conn_close", &reason, detail, &ctx)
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
            "id": id,
            "closed": closed,
            "cancelled": closed,
        }),
    )
}

async fn handle_conn_close_all(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "conn.close_all";
    let (actor, ctx) = match guard_trusted_call(
        rt,
        cat,
        loc,
        step,
        p,
        "untrusted_external cannot bulk-close active connections",
    )
    .await
    {
        Ok(v) => v,
        Err(env) => return *env,
    };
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
    let sv = match rt
        .cp
        .record_audited_mutation(&actor, "conn_close_all", &input.reason, detail, &ctx)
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
            "closed_count": closed_count,
            "closed_ids": closed_ids,
            "remaining_active": remaining_active,
            "outbound": input.outbound,
            "circle_id": input.circle_id,
            "rule_type": input.rule_type,
        }),
    )
}

async fn handle_conn_stats(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "conn.stats";
    if let Err(env) = guard_trusted_call(
        rt,
        cat,
        loc,
        step,
        p,
        "untrusted_external cannot inspect connection stats",
    )
    .await
    {
        return *env;
    }
    if let Err(err) = parse_empty_params(p) {
        return err_env(cat, loc, step, err);
    }
    let stats = rt.conn_tracker.stats();
    let sv = rt.cp.status().await.state_version;
    ok_connected(
        cat,
        loc,
        step,
        sv,
        json!({
            "state_version": sv,
            "active_count": stats.active_count,
            "closed_history_count": stats.closed_history_count,
            "max_active_conns": stats.max_active_conns,
            "max_history_conns": stats.max_history_conns,
            "total_opened": stats.total_opened,
            "total_closed": stats.total_closed,
            "total_upload_bytes": stats.total_upload_bytes,
            "total_download_bytes": stats.total_download_bytes,
            "by_outbound": jval(&stats.by_outbound),
        }),
    )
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
        .cp
        .record_audited_mutation(&actor, "network_roam", report.reason.as_str(), detail, &ctx)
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
            "last_roam_at_ms": report.last_roam_at_ms,
        }),
    )
}

async fn handle_network_roam_status(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = "network.roam_status";
    if let Err(env) = guard_trusted_call(
        rt,
        cat,
        loc,
        step,
        p,
        "untrusted_external cannot inspect network roam status",
    )
    .await
    {
        return *env;
    }
    if let Err(err) = parse_empty_params(p) {
        return err_env(cat, loc, step, err);
    }
    let status = rt.roam.status();
    let sv = rt.cp.status().await.state_version;
    ok_connected(
        cat,
        loc,
        step,
        sv,
        json!({
            "state_version": sv,
            "roam_epoch": status.roam_epoch,
            "roam_count": status.roam_count,
            "suppressed_debounces": status.suppressed_debounces,
            "in_flight": status.in_flight,
            "last_roam_at_ms": status.last_roam_at_ms,
            "last_reason": status.last_reason,
            "last_circle_id": status.last_circle_id,
            "closed_conns": status.closed_conns,
            "closed_tunnels": status.closed_tunnels,
            "refreshed_circles": status.refreshed_circles,
            "refreshed_peers": status.refreshed_peers,
            "skipped_revoked_peers": status.skipped_revoked_peers,
            "ladder_reset": status.ladder_reset,
            "ladder_scopes_refreshed": status.ladder_scopes_refreshed,
            "circle_probe_timestamps_ms": jval(&status.circle_probe_timestamps_ms),
        }),
    )
}
