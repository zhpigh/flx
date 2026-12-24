//! Wave 90A Surge-grade live flow timeline, one-click diagnosis, and zero-YAML quick-rule
//! UDS JSON-RPC 2.0 handlers (`conn.timeline`, `conn.diagnose`, `conn.quick_rule`).

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;

use flx_core::cjson as json;
use flx_core::routing::flow_diag::{
    FlowDiagInput, QuickRuleAction, diagnose_flow, is_direct_outbound, non_zero_ms,
};
use flx_core::{
    CircuitStateKind, GuardrailError, ProbeLatency, RouteQuery, RoutingSnapshot,
    filter_routable_proxy_nodes, resolve_policy_target_adaptive, validate_rule_outbound_target,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use flx_mesh::PERSONAL_CIRCLE_ID;
use serde_json::Value;

use crate::conn_tracker::ConnRecord;
use crate::conn_tracker::rpc_parse::{
    parse_conn_diagnose, parse_conn_quick_rule, parse_conn_timeline,
};
use crate::conn_tracker::timeline::DiagnoseFacts;
use crate::handlers::err_env;
use crate::handlers_util::{ok_connected, parse_strict_human_ctx};
use crate::handlers_wave73_dns_eval::classify_split_route;
use crate::runtime::DaemonRuntime;

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

/// Dispatch Wave 90A `conn.timeline`, `conn.diagnose`, and `conn.quick_rule` RPC methods.
pub(crate) fn try_route_wave90_diag_rpc<'a>(
    rt: &'a DaemonRuntime,
    cat: &'a LocaleCatalog,
    loc: &'a str,
    method: &str,
    p: &'a Value,
) -> Option<BoxRpcFuture<'a>> {
    match method {
        "conn.timeline" => Some(Box::pin(handle_conn_timeline(rt, cat, loc, p))),
        "conn.diagnose" => Some(Box::pin(handle_conn_diagnose(rt, cat, loc, p))),
        "conn.quick_rule" => Some(Box::pin(handle_conn_quick_rule(rt, cat, loc, p))),
        other => crate::handlers_v1_router::try_route_v1_rpc(rt, cat, loc, other, p),
    }
}

async fn handle_conn_timeline(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "conn.timeline";
    if let Some(env) = rt.guard_trusted_read(cat, loc, STEP, p).await {
        return env;
    }
    let sv = rt.state_version().await;
    match parse_conn_timeline(p) {
        Ok((gb, flt, lim)) => {
            let mut facts = flx_core::jval(&rt.conn_tracker.timeline(gb, flt, lim));
            if let Some(m) = facts.as_object_mut() {
                m.insert("state_version".into(), json!(sv));
            }
            ok_connected(cat, loc, STEP, sv, facts)
        }
        Err(err) => err_env(cat, loc, STEP, err),
    }
}

async fn handle_conn_diagnose(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "conn.diagnose";
    if let Some(env) = rt.guard_trusted_read(cat, loc, STEP, p).await {
        return env;
    }
    let (id_opt, host_opt, proc_opt) = match parse_conn_diagnose(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let rec = match id_opt.as_deref() {
        Some(id) => match rt.conn_tracker.find_by_id(id) {
            Some(r) => Some(r),
            None => return err_env(cat, loc, STEP, GuardrailError::not_found(id)),
        },
        None => rt
            .conn_tracker
            .find_latest_matching(host_opt.as_deref(), proc_opt.as_deref()),
    };

    let host = host_opt
        .or_else(|| rec.as_ref().map(|r| r.host.clone()))
        .unwrap_or_default();
    let proc_name = proc_opt
        .clone()
        .or_else(|| rec.as_ref().and_then(|r| r.process_name.clone()));
    let app_name = rec.as_ref().and_then(|r| r.app_name.clone());
    let prefer_proc = proc_opt.is_some() && host.is_empty();

    let snap = rt.routing_snapshot().await;
    let latency = rt.latency_cache.read().await.clone();
    let probes = rt.probe_status_cache.read().await.clone();
    let failed = rt.failed_nodes.read().await.clone();
    let dns = if host.is_empty() {
        None
    } else {
        Some(classify_split_route(rt, &host, PERSONAL_CIRCLE_ID).await)
    };
    let facts = eval_diagnose(
        rt,
        &snap,
        (&latency, &probes, &failed),
        rec.as_ref(),
        (&host, proc_name, app_name, prefer_proc),
        (
            dns.as_ref().map_or("local_bypass", |d| d.route),
            dns.as_ref().is_some_and(|d| d.magic_dns_allowed),
        ),
    );
    ok_connected(cat, loc, STEP, snap.state_version, flx_core::jval(&facts))
}

#[inline(never)]
fn eval_diagnose(
    rt: &DaemonRuntime,
    snap: &RoutingSnapshot,
    health: (
        &HashMap<String, u64>,
        &HashMap<String, ProbeLatency>,
        &HashSet<String>,
    ),
    rec: Option<&ConnRecord>,
    target: (&str, Option<String>, Option<String>, bool),
    dns_info: (&str, bool),
) -> DiagnoseFacts {
    let (latency_cache, probe_cache, failed_nodes) = health;
    let (host, process_name, app_name, prefer_process_rule) = target;
    let (dns_split_route, magic_dns_allowed) = dns_info;

    let (domain, ip) = match host.parse::<IpAddr>() {
        Ok(a) => (None, Some(a)),
        Err(_) if !host.is_empty() => (Some(host.to_string()), None),
        Err(_) => (None, None),
    };
    let ancestors = match (&app_name, &process_name) {
        (Some(a), Some(p)) if !a.eq_ignore_ascii_case(p) => vec![a.clone()],
        _ => Vec::new(),
    };
    let query = RouteQuery::new(domain, ip)
        .with_app(process_name.clone().or_else(|| app_name.clone()), ancestors);
    let routable = filter_routable_proxy_nodes(&snap.nodes);
    let avail: Vec<String> = routable.iter().map(|n| n.name.clone()).collect();
    let evolve = rt.auto_evolve.resolve_with_human_priority(
        &snap.engine,
        snap.mode,
        &snap.selected_outbound,
        &query,
        &avail,
    );
    let policy_raw = if evolve.evolve_applied {
        evolve.outbound.as_str()
    } else {
        evolve.base_decision.outbound.as_str()
    };
    let sel = resolve_policy_target_adaptive(
        policy_raw,
        &snap.nodes,
        latency_cache,
        failed_nodes,
        &rt.adaptive_scorer,
    );
    let current_outbound = rec.map(|r| r.outbound.clone()).unwrap_or_else(|| {
        sel.resolved_outbound
            .clone()
            .unwrap_or_else(|| sel.target_policy.clone())
    });
    let matched_rule = rec
        .and_then(|r| {
            if !r.rule_payload.is_empty() {
                Some(format!("{}:{}", r.rule_type, r.rule_payload))
            } else {
                (!r.rule_type.is_empty()).then(|| r.rule_type.clone())
            }
        })
        .or_else(|| Some(evolve.base_decision.matched_rule.clone()));

    let is_unhealthy = |n: &str| {
        failed_nodes.contains(n)
            || matches!(
                probe_cache.get(n),
                Some(ProbeLatency::Timeout | ProbeLatency::Unreachable)
            )
            || rt.adaptive_scorer.circuit_state(n) == CircuitStateKind::Open
    };
    let node_failed_or_timeout = !is_direct_outbound(&current_outbound)
        && !current_outbound.eq_ignore_ascii_case("reject")
        && !current_outbound.eq_ignore_ascii_case("block")
        && is_unhealthy(&current_outbound);
    let auto_evolve_rst_or_dpi = !host.is_empty()
        && rt
            .auto_evolve
            .status_snapshot(64)
            .preferences
            .iter()
            .any(|p| {
                p.target.eq_ignore_ascii_case(host)
                    && p.best_exit == current_outbound
                    && (p.rst_count >= 2 || p.dpi_hits > 0)
            });

    type BestExit = Option<(String, Option<u64>)>;
    let mut best_proxy: BestExit = None;
    let mut best_alt: BestExit = None;
    for node in &routable {
        if is_unhealthy(&node.name) {
            continue;
        }
        let lat = non_zero_ms(latency_cache.get(&node.name).copied());
        let better = |cur: &BestExit| {
            cur.as_ref().is_none_or(|(_, cl)| {
                matches!((lat, *cl), (Some(a), Some(b)) if a < b) || (lat.is_some() && cl.is_none())
            })
        };
        if better(&best_proxy) {
            best_proxy = Some((node.name.clone(), lat));
        }
        if node.name != current_outbound && better(&best_alt) {
            best_alt = Some((node.name.clone(), lat));
        }
    }

    let timings = rec.map(|r| r.timings()).unwrap_or_default();
    let diag = diagnose_flow(&FlowDiagInput {
        host,
        process_name: process_name.as_deref(),
        app_name: app_name.as_deref(),
        prefer_process_rule,
        matched_rule: matched_rule.as_deref(),
        current_outbound: &current_outbound,
        flow_status: rec.map(|r| r.effective_status()),
        close_reason: rec.and_then(|r| r.close_reason.as_deref()),
        timings,
        node_latency_ms: non_zero_ms(latency_cache.get(&current_outbound).copied()),
        node_failed_or_timeout,
        fail_closed: sel.fail_closed,
        dns_split_route,
        magic_dns_allowed,
        auto_evolve_rst_or_dpi,
        best_alt_exit: best_alt.as_ref().map(|(n, _)| n.as_str()),
        best_alt_latency_ms: best_alt.as_ref().and_then(|(_, l)| *l),
        best_proxy_exit: best_proxy.as_ref().map(|(n, _)| n.as_str()),
    });

    DiagnoseFacts {
        state_version: snap.state_version,
        verdict: diag.verdict,
        reason: diag.reason,
        host: host.to_string(),
        process_name,
        matched_rule,
        current_outbound,
        dns_ms: timings.dns_ms,
        connect_ms: timings.connect_ms,
        tls_ms: timings.tls_ms,
        ttfb_ms: timings.ttfb_ms,
        latency_ms: diag.latency_ms,
        suggested_rule: diag.suggested_rule,
    }
}

#[inline(never)]
fn resolve_quick_outbound(
    action: QuickRuleAction,
    outbound_opt: Option<String>,
    snap: &RoutingSnapshot,
) -> Result<String, GuardrailError> {
    let chosen = match action {
        QuickRuleAction::Direct => "direct".to_string(),
        QuickRuleAction::Block => "reject".to_string(),
        QuickRuleAction::Exit => outbound_opt.ok_or_else(|| {
            GuardrailError::invalid_argument("outbound", "outbound is required for action 'exit'")
        })?,
        QuickRuleAction::Proxy => {
            if let Some(o) = outbound_opt {
                o
            } else if !is_direct_outbound(&snap.selected_outbound)
                && !snap.selected_outbound.eq_ignore_ascii_case("reject")
                && !snap.selected_outbound.eq_ignore_ascii_case("block")
            {
                snap.selected_outbound.clone()
            } else {
                filter_routable_proxy_nodes(&snap.nodes)
                    .first()
                    .map(|n| n.name.clone())
                    .unwrap_or_else(|| "auto:fastest".to_string())
            }
        }
    };
    validate_rule_outbound_target(&chosen)
}

async fn handle_conn_quick_rule(
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    p: &Value,
) -> ResponseEnvelope {
    const STEP: &str = "conn.quick_rule";
    let (actor, ctx) = match parse_strict_human_ctx(
        rt,
        cat,
        loc,
        p,
        (STEP, STEP),
        "untrusted_external cannot apply quick routing rules",
        "conn.quick_rule mutates persistent routing rules and is strictly human-only",
    )
    .await
    {
        Ok(v) => v,
        Err(env) => return env,
    };
    let inp = match parse_conn_quick_rule(p) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let snap = rt.routing_snapshot().await;
    let target_outbound = match resolve_quick_outbound(inp.action, inp.outbound_opt, &snap) {
        Ok(v) => v,
        Err(err) => return err_env(cat, loc, STEP, err),
    };
    let old_ruleset = rt.current_ruleset().await;
    match rt
        .cp
        .upsert_user_rule_with_context(
            &actor,
            None,
            inp.condition,
            &target_outbound,
            true,
            Some(inp.note),
            STEP,
            &ctx,
        )
        .await
    {
        Ok((mut sv, rule, _persisted)) => {
            if let Ok((sv2, _, _)) = rt
                .cp
                .reorder_user_rules_with_context(&actor, std::slice::from_ref(&rule.id), STEP, &ctx)
                .await
            {
                sv = sv2;
            }
            let report = rt.reconcile_selective_disconnect(&old_ruleset).await;
            let _ = rt.reconcile_mixed_routing().await;
            ok_connected(
                cat,
                loc,
                STEP,
                sv,
                json!({
                    "state_version": sv,
                    "applied": true,
                    "rule_id": rule.id,
                    "disconnected_count": report.closed_affected_conns as u32,
                    "preserved_conns": report.preserved_conns,
                    "closed_conn_ids": report.closed_conn_ids,
                }),
            )
        }
        Err(err) => err_env(cat, loc, STEP, err),
    }
}
