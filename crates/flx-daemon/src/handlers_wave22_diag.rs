//! Wave 22 read-only proxy rule & subscription conflict self-diagnostics RPC handler
//! (`diagnostics.conflicts`).

use flx_core::cjson as json;
use flx_core::{RuleAndSubDiagnostics, RuleAndSubDiagnosticsReport};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_ops::parse_plane_context;
use crate::handlers_util::ok_connected;
use crate::runtime::DaemonRuntime;

/// Compute the live read-only rule & subscription conflict report from `DaemonRuntime`.
pub(crate) async fn compute_conflict_report(rt: &DaemonRuntime) -> RuleAndSubDiagnosticsReport {
    let rules = rt.cp.list_user_rules().await;
    let nodes = rt.cp.list_nodes().await;
    let subs = rt.subscriptions.read().await.clone();
    let failed_nodes = rt.failed_nodes.read().await.clone();
    RuleAndSubDiagnostics::analyze(
        &rules,
        &nodes,
        &subs,
        &failed_nodes,
        Some(&rt.adaptive_scorer),
    )
}

/// Handle `diagnostics.conflicts` JSON-RPC 2.0 request (read-only, zero token leakage).
pub(crate) async fn handle_diagnostics_conflicts(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    if let Err(err) = parse_plane_context(p) {
        return err_env(catalog, locale_pref, "diagnostics.conflicts", err);
    }
    let st = rt.cp.status().await;
    let report = compute_conflict_report(rt).await;
    ok_connected(
        catalog,
        locale_pref,
        "diagnostics.conflicts",
        st.state_version,
        json!({
            "state_version": st.state_version,
            "summary": report.summary,
            "rule_conflicts": report.rule_conflicts,
            "subscription_conflicts": report.subscription_conflicts,
        }),
    )
}
