use std::collections::BTreeMap;
use std::time::Duration;

use flx_core::cjson as json;
use flx_core::config::import::import_with_report;
use flx_core::{ControlPlane, RuleExpr, format_legacy_warning_diagnostic};
use flx_i18n::{EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, params};
use serde_json::Value;

use crate::handlers::{err_env, ok_env, outcome_to_envelope, parse_actor};
pub(crate) use crate::handlers_util::parse_plane_context;

pub(crate) async fn handle_nodes_import(
    cp: &ControlPlane,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let Some(payload) = crate::handlers_util::param_str(p, "payload") else {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "nodes.import",
            "payload",
            "missing payload string",
        );
    };
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "nodes.import", err),
    };
    let reason = crate::handlers_util::param_str(p, "reason").unwrap_or("rpc import");
    match import_with_report(payload) {
        Ok(report) => {
            let names: Vec<String> = report.nodes.iter().map(|n| n.name.clone()).collect();
            let diag = format_legacy_warning_diagnostic(&report.legacy_warnings);
            let format = report.format.clone();
            let legacy_warnings = report.legacy_warnings;
            let skipped_count = report.skipped_nodes;
            let warnings: Vec<String> = report
                .import_warnings
                .iter()
                .map(|w| w.summary_line())
                .collect();
            let warning_count = warnings.len();
            let structured_warnings = report.import_warnings;
            let rules_imported = report.rules.len();
            let proxy_groups_imported = report.proxy_groups.len();
            match cp
                .import_nodes_with_context(&actor, report.nodes, reason, &ctx)
                .await
            {
                Ok((state_version, imported)) => ResponseEnvelope::build(
                    catalog,
                    locale_pref,
                    EnvelopeInput {
                        ok: true,
                        code: ResponseCode::Ok,
                        step_id: Some("nodes.import".to_string()),
                        retryable: false,
                        facts: json!({
                            "state_version": state_version,
                            "format": format,
                            "imported": imported,
                            "skipped_count": skipped_count,
                            "warning_count": warning_count,
                            "warnings": warnings,
                            "structured_warnings": structured_warnings,
                            "names": names,
                            "rules_imported": rules_imported,
                            "proxy_groups_imported": proxy_groups_imported,
                            "legacy_warnings": legacy_warnings,
                        }),
                        message_key: MessageKey::AuditNodeImported,
                        params: params(&[("count", &imported.to_string())]),
                        next_action_key: None,
                        next_action_params: BTreeMap::new(),
                        diagnostic: diag,
                    },
                ),
                Err(err) => err_env(catalog, locale_pref, "nodes.import", err),
            }
        }
        Err(e) => crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "nodes.import",
            "payload",
            &e.to_string(),
        ),
    }
}

pub(crate) async fn handle_ops_cp(
    op: u8,
    cp: &ControlPlane,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let step = match op {
        0 => "diagnose",
        1 => "node.select",
        2 => "lease.add",
        3 => "lease.revoke",
        4 => "isolated_proxy.create",
        _ => "isolated_proxy.revoke",
    };
    if op == 0 {
        let Some(url) = crate::handlers_util::param_str_strict(p, "url") else {
            return crate::handlers_util::invalid_arg_env(
                catalog,
                locale_pref,
                step,
                "url",
                "missing url",
            );
        };
        let timeout_ms = p.get("timeout_ms").and_then(Value::as_u64).unwrap_or(2000);
        return match cp
            .diagnose(url, Some(locale_pref), Duration::from_millis(timeout_ms))
            .await
        {
            Ok(report) => ok_env(
                catalog,
                locale_pref,
                step,
                flx_core::jval(&report),
                report.advice.key,
                report.advice.params,
            ),
            Err(err) => err_env(catalog, locale_pref, step, err),
        };
    }
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, step, err),
    };
    match op {
        1 => {
            let Some(node) = crate::handlers_util::param_str_strict(p, "outbound") else {
                return crate::handlers_util::invalid_arg_env(
                    catalog,
                    locale_pref,
                    step,
                    "outbound",
                    "missing outbound",
                );
            };
            let reason = crate::handlers_util::param_str(p, "reason").unwrap_or("node select");
            match cp
                .propose_select_node_with_context(&actor, node, reason, &ctx)
                .await
            {
                Ok(outcome) => outcome_to_envelope(catalog, locale_pref, step, outcome, node),
                Err(err) => err_env(catalog, locale_pref, step, err),
            }
        }
        2 => {
            let Some(expr) = p.get("expr").and_then(RuleExpr::from_json_value) else {
                return crate::handlers_util::invalid_arg_env(
                    catalog,
                    locale_pref,
                    step,
                    "expr",
                    "missing or invalid rule expr",
                );
            };
            let outbound = match crate::handlers_util::param_opt_str_strict(p, "outbound", "direct")
            {
                Ok(s) => s.to_string(),
                Err(msg) => {
                    return crate::handlers_util::invalid_arg_env(
                        catalog,
                        locale_pref,
                        step,
                        "outbound",
                        msg,
                    );
                }
            };
            let ttl_secs = p.get("ttl_secs").and_then(Value::as_u64).unwrap_or(60);
            let reason = crate::handlers_util::param_str(p, "reason").unwrap_or("temp rule");
            match cp
                .add_temp_rule_with_context(
                    &actor,
                    expr,
                    outbound,
                    Duration::from_secs(ttl_secs),
                    reason,
                    &ctx,
                )
                .await
            {
                Ok((sv, lease)) => ok_env(
                    catalog,
                    locale_pref,
                    step,
                    json!({ "state_version": sv, "lease": lease }),
                    MessageKey::AuditTempRuleAdded,
                    params(&[
                        ("rule", &lease.lease_id),
                        ("ttl_secs", &ttl_secs.to_string()),
                    ]),
                ),
                Err(err) => err_env(catalog, locale_pref, step, err),
            }
        }
        3 => {
            let reason = crate::handlers_util::param_str(p, "reason").unwrap_or("revoke lease");
            if ctx.trust.is_untrusted() {
                let err = cp
                    .reject_untrusted_action(
                        &actor,
                        step,
                        reason,
                        "untrusted_external cannot revoke rule leases",
                        &ctx,
                    )
                    .await;
                return err_env(catalog, locale_pref, step, err);
            }
            let Some(lease_id) = crate::handlers_util::param_str(p, "lease_id")
                .filter(|s| flx_core::is_valid_identifier_slug(s))
            else {
                return crate::handlers_util::invalid_arg_env(
                    catalog,
                    locale_pref,
                    step,
                    "lease_id",
                    "missing or invalid lease_id slug",
                );
            };
            match cp
                .revoke_lease_with_context(&actor, lease_id, reason, &ctx)
                .await
            {
                Ok(sv) => ok_env(
                    catalog,
                    locale_pref,
                    step,
                    json!({ "state_version": sv, "lease_id": lease_id }),
                    MessageKey::AuditLeaseRevoked,
                    params(&[("lease_id", lease_id)]),
                ),
                Err(err) => err_env(catalog, locale_pref, step, err),
            }
        }
        4 => {
            let outbound = match crate::handlers_util::param_opt_str_strict(p, "outbound", "direct")
            {
                Ok(s) => s,
                Err(msg) => {
                    return crate::handlers_util::invalid_arg_env(
                        catalog,
                        locale_pref,
                        step,
                        "outbound",
                        msg,
                    );
                }
            };
            let ttl_secs = p.get("ttl_secs").and_then(Value::as_u64).unwrap_or(120);
            let reason = crate::handlers_util::param_str(p, "reason").unwrap_or("isolated proxy");
            match cp
                .create_isolated_proxy_with_context(
                    &actor,
                    outbound,
                    Duration::from_secs(ttl_secs),
                    reason,
                    &ctx,
                )
                .await
            {
                Ok((sv, info)) => ok_env(
                    catalog,
                    locale_pref,
                    step,
                    json!({ "state_version": sv, "proxy": info }),
                    MessageKey::AuditIsolatedProxyCreated,
                    params(&[
                        ("proxy_id", &info.proxy_id),
                        ("listen_addr", &info.listen_addr),
                        ("outbound", &info.outbound),
                    ]),
                ),
                Err(err) => err_env(catalog, locale_pref, step, err),
            }
        }
        _ => {
            let reason = crate::handlers_util::param_str(p, "reason").unwrap_or("revoke proxy");
            if ctx.trust.is_untrusted() {
                let err = cp
                    .reject_untrusted_action(
                        &actor,
                        step,
                        reason,
                        "untrusted_external cannot revoke isolated proxies",
                        &ctx,
                    )
                    .await;
                return err_env(catalog, locale_pref, step, err);
            }
            let Some(proxy_id) = crate::handlers_util::param_str(p, "proxy_id")
                .filter(|s| flx_core::is_valid_identifier_slug(s))
            else {
                return crate::handlers_util::invalid_arg_env(
                    catalog,
                    locale_pref,
                    step,
                    "proxy_id",
                    "missing or invalid proxy_id slug",
                );
            };
            match cp
                .revoke_isolated_proxy_with_context(&actor, proxy_id, reason, &ctx)
                .await
            {
                Ok(sv) => ok_env(
                    catalog,
                    locale_pref,
                    step,
                    json!({ "state_version": sv, "proxy_id": proxy_id }),
                    MessageKey::AuditIsolatedProxyRevoked,
                    params(&[("proxy_id", proxy_id)]),
                ),
                Err(err) => err_env(catalog, locale_pref, step, err),
            }
        }
    }
}
