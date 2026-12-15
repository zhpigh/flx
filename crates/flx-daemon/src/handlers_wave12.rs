//! Wave 12A sleep-wake / network-change hot recovery RPC (`network.recover` / `heal.network_changed`).
//!
//! Solves `tailscale#1134` / `tailscale#17747` (stale connection pools & poisoned DNS cache after
//! sleep/wake or interface switch) by evicting stale AnyTLS sessions, flushing `BootstrapResolver`
//! DNS caches, resetting tripped circuits to `HalfOpen`, and auditing the recovery event.

use flx_i18n::{LocaleCatalog, MessageKey, ResponseEnvelope, params};
use flx_proto::BootstrapResolver;
use serde::Serialize;
use serde_json::{Value, json};

use crate::handlers::{err_env, ok_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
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
    let reason = p
        .get("reason")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("network_changed");

    if ctx.trust.is_untrusted() {
        let err = rt
            .cp
            .reject_untrusted_action(
                &actor,
                "network.recover",
                reason,
                "untrusted_external cannot trigger network pool/DNS recovery",
                &ctx,
            )
            .await;
        return err_env(catalog, locale_pref, "network.recover", err);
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
    let cleared_dns_entries = cleared_bootstrap_dns + cleared_unified_dns;
    let reset_circuits = rt.adaptive_scorer.reset_for_network_recovery();
    let cleared_failed_nodes = {
        let mut failed = rt.failed_nodes.write().await;
        let count = failed.len();
        failed.clear();
        count
    };
    let _ = rt.reconcile_mixed_routing().await;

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
        Ok(state_version) => ok_env(
            catalog,
            locale_pref,
            "network.recover",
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
            }),
            MessageKey::StatusConnected,
            params(&[("version", &state_version.to_string())]),
        ),
        Err(err) => err_env(catalog, locale_pref, "network.recover", err),
    }
}
