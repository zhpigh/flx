//! Routing mode switch handler (`mode.set`) with Wave 79A/79C selective connection invalidation.

use flx_core::{ChangeOutcome, RoutingMode};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::{err_env, outcome_to_envelope, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::runtime::{DaemonRuntime, SelectiveDisconnectReport};

/// Attach selective connection invalidation statistics to a successful RPC envelope's `facts`.
pub(crate) fn attach_selective_disconnect_facts(
    env: &mut ResponseEnvelope,
    report: &SelectiveDisconnectReport,
) {
    if let Some(obj) = env.facts.as_object_mut() {
        obj.insert(
            "closed_affected_conns".to_string(),
            Value::from(report.closed_affected_conns),
        );
        obj.insert(
            "preserved_conns".to_string(),
            Value::from(report.preserved_conns),
        );
        obj.insert(
            "closed_conn_ids".to_string(),
            flx_core::jval(&report.closed_conn_ids),
        );
    }
}

pub(crate) async fn handle_mode_set(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let Some(mode_raw) = crate::handlers_util::param_str(p, "mode") else {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "mode.set",
            "mode",
            "missing mode",
        );
    };
    let Ok(mode) = RoutingMode::parse(mode_raw) else {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "mode.set",
            "mode",
            mode_raw,
        );
    };
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "mode.set", err),
    };
    let reason = crate::handlers_util::param_str(p, "reason").unwrap_or("mode switch");
    let old_ruleset = rt.current_ruleset().await;
    match rt
        .cp
        .propose_mode_switch_with_context(&actor, mode, reason, &ctx)
        .await
    {
        Ok(outcome) => {
            let committed = matches!(outcome, ChangeOutcome::Committed { .. });
            let mut env =
                outcome_to_envelope(catalog, locale_pref, "mode.set", outcome, mode.as_str());
            if committed {
                let report = rt.reconcile_selective_disconnect(&old_ruleset).await;
                attach_selective_disconnect_facts(&mut env, &report);
            } else {
                let preserved = rt.conn_tracker.stats().active_count;
                attach_selective_disconnect_facts(
                    &mut env,
                    &SelectiveDisconnectReport {
                        closed_affected_conns: 0,
                        preserved_conns: preserved,
                        closed_conn_ids: Vec::new(),
                    },
                );
            }
            env
        }
        Err(err) => err_env(catalog, locale_pref, "mode.set", err),
    }
}
