//! Wave 12A sleep-wake / network-change hot recovery RPC (`network.recover` / `heal.network_changed`).
//!
//! Solves `tailscale#1134` / `tailscale#17747` (stale connection pools & poisoned DNS cache after
//! sleep/wake or interface switch) by evicting stale AnyTLS sessions, flushing `BootstrapResolver`
//! DNS caches, resetting tripped circuits to `HalfOpen`, and auditing the recovery event.

use std::net::IpAddr;

use flx_capture::{TunRoutePlannerInput, build_macos_utun_route_plan};
use flx_core::filter_routable_proxy_nodes;
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use flx_proto::BootstrapResolver;
use serde::Serialize;
use serde_json::{Value, json};

use crate::handlers::{err_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::handlers_util::ok_connected;
use crate::runtime::DaemonRuntime;

/// Read-only recovery statistics returned by `network.recover` (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NetworkRecoverReport {
    pub reason: String,
    pub cleared_sessions: usize,
    pub cleared_dns_entries: usize,
    pub reset_circuits: usize,
    pub cleared_failed_nodes: usize,
    pub tracked_nodes: usize,
}

pub(crate) async fn handle_network_recover(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "network.recover", err),
    };
    let reason = crate::handlers_util::param_str(p, "reason")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("network_changed");

    if ctx.trust.is_untrusted() {
        return crate::handlers_util::reject_untrusted_env(
            rt,
            catalog,
            locale_pref,
            &actor,
            ("network.recover", reason),
            "untrusted_external cannot trigger network pool/DNS recovery",
            &ctx,
        )
        .await;
    }

    let cleared_sessions = {
        let guard = rt.mixed.read().await;
        match guard.as_ref() {
            Some(handle) => handle.clear_outbound_session_pools().await,
            None => 0,
        }
    };
    let cleared_bootstrap_dns = BootstrapResolver::global().clear_cache();
    let cleared_unified_dns = rt.dns.flush_cache();
    rt.dns.watchdog().notify_network_changed();
    let cleared_dns_entries = cleared_bootstrap_dns + cleared_unified_dns;
    let reset_circuits = rt.adaptive_scorer.reset_for_network_recovery();
    let cleared_failed_nodes = {
        let mut failed = rt.failed_nodes.write().await;
        let count = failed.len();
        failed.clear();
        count
    };
    let _ = rt.reconcile_mixed_routing().await;

    // Recompute dry-run anti-loop utun egress route plan after wake / NIC switch (never mutates host OS).
    let nodes = rt.cp.list_nodes().await;
    let resolver = BootstrapResolver::global();
    let mut proxy_ips: Vec<IpAddr> = Vec::new();
    for node in filter_routable_proxy_nodes(&nodes) {
        if let Ok(ip) = node.server.parse::<IpAddr>() {
            proxy_ips.push(ip);
        } else if let Some(ip) = resolver.preferred_ip(&node.server) {
            proxy_ips.push(ip);
        }
    }
    let tun_route_plan = build_macos_utun_route_plan(
        &TunRoutePlannerInput {
            proxy_server_ips: proxy_ips,
            ..TunRoutePlannerInput::default()
        },
        rt.cp.status().await.state_version,
    );

    let report = NetworkRecoverReport {
        reason: reason.to_string(),
        cleared_sessions,
        cleared_dns_entries,
        reset_circuits,
        cleared_failed_nodes,
        tracked_nodes: rt.adaptive_scorer.tracked_count(),
    };
    let detail = format!(
        "reason={},cleared_sessions={},cleared_dns_entries={},reset_circuits={},cleared_failed_nodes={}",
        report.reason,
        report.cleared_sessions,
        report.cleared_dns_entries,
        report.reset_circuits,
        report.cleared_failed_nodes
    );
    match rt
        .cp
        .record_audited_mutation(&actor, "network_recover", reason, detail, &ctx)
        .await
    {
        Ok(state_version) => ok_connected(
            catalog,
            locale_pref,
            "network.recover",
            state_version,
            json!({
                "state_version": state_version,
                "reason": report.reason,
                "cleared_sessions": report.cleared_sessions,
                "cleared_dns_entries": report.cleared_dns_entries,
                "cleared_unified_dns_cache": cleared_unified_dns,
                "reset_circuits": report.reset_circuits,
                "cleared_failed_nodes": report.cleared_failed_nodes,
                "tracked_nodes": report.tracked_nodes,
                "node_health": rt.adaptive_scorer.snapshot_all(),
                "tun_route_plan": tun_route_plan,
            }),
        ),
        Err(err) => err_env(catalog, locale_pref, "network.recover", err),
    }
}
