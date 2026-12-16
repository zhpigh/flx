use std::collections::BTreeMap;
use std::time::Duration;

use flx_core::cjson as json;
use flx_core::config::import::import_with_report;
use flx_core::{ControlPlane, RoutingMode, RuleExpr, format_legacy_warning_diagnostic};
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

pub(crate) async fn handle_diagnose(
    cp: &ControlPlane,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let Some(url) = crate::handlers_util::param_str_strict(p, "url") else {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "diagnose",
            "url",
            "missing url",
        );
    };
    let timeout_ms = p.get("timeout_ms").and_then(Value::as_u64).unwrap_or(2000);
    match cp
        .diagnose(url, Some(locale_pref), Duration::from_millis(timeout_ms))
        .await
    {
        Ok(report) => ok_env(
            catalog,
            locale_pref,
            "diagnose",
            flx_core::jval(&report),
            report.advice.key,
            report.advice.params,
        ),
        Err(err) => err_env(catalog, locale_pref, "diagnose", err),
    }
}

pub(crate) async fn handle_mode_set(
    cp: &ControlPlane,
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
    match cp
        .propose_mode_switch_with_context(&actor, mode, reason, &ctx)
        .await
    {
        Ok(outcome) => {
            outcome_to_envelope(catalog, locale_pref, "mode.set", outcome, mode.as_str())
        }
        Err(err) => err_env(catalog, locale_pref, "mode.set", err),
    }
}

pub(crate) async fn handle_node_select(
    cp: &ControlPlane,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let Some(node) = crate::handlers_util::param_str_strict(p, "outbound") else {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "node.select",
            "outbound",
            "missing outbound",
        );
    };
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "node.select", err),
    };
    let reason = crate::handlers_util::param_str(p, "reason").unwrap_or("node select");
    match cp
        .propose_select_node_with_context(&actor, node, reason, &ctx)
        .await
    {
        Ok(outcome) => outcome_to_envelope(catalog, locale_pref, "node.select", outcome, node),
        Err(err) => err_env(catalog, locale_pref, "node.select", err),
    }
}

pub(crate) async fn handle_lease_add(
    cp: &ControlPlane,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let Some(expr) = p.get("expr").and_then(RuleExpr::from_json_value) else {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "lease.add",
            "expr",
            "missing or invalid rule expr",
        );
    };
    let outbound = match crate::handlers_util::param_opt_str_strict(p, "outbound", "direct") {
        Ok(s) => s.to_string(),
        Err(msg) => {
            return crate::handlers_util::invalid_arg_env(
                catalog,
                locale_pref,
                "lease.add",
                "outbound",
                msg,
            );
        }
    };
    let ttl_secs = p.get("ttl_secs").and_then(Value::as_u64).unwrap_or(60);
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "lease.add", err),
    };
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
        Ok((state_version, lease)) => ok_env(
            catalog,
            locale_pref,
            "lease.add",
            json!({ "state_version": state_version, "lease": lease }),
            MessageKey::AuditTempRuleAdded,
            params(&[
                ("rule", &lease.lease_id),
                ("ttl_secs", &ttl_secs.to_string()),
            ]),
        ),
        Err(err) => err_env(catalog, locale_pref, "lease.add", err),
    }
}

pub(crate) async fn handle_lease_revoke(
    cp: &ControlPlane,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "lease.revoke", err),
    };
    let reason = crate::handlers_util::param_str(p, "reason").unwrap_or("revoke lease");
    if ctx.trust.is_untrusted() {
        let err = cp
            .reject_untrusted_action(
                &actor,
                "lease.revoke",
                reason,
                "untrusted_external cannot revoke rule leases",
                &ctx,
            )
            .await;
        return err_env(catalog, locale_pref, "lease.revoke", err);
    }
    let Some(lease_id) = crate::handlers_util::param_str(p, "lease_id")
        .filter(|s| flx_core::is_valid_identifier_slug(s))
    else {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "lease.revoke",
            "lease_id",
            "missing or invalid lease_id slug",
        );
    };
    match cp
        .revoke_lease_with_context(&actor, lease_id, reason, &ctx)
        .await
    {
        Ok(state_version) => ok_env(
            catalog,
            locale_pref,
            "lease.revoke",
            json!({ "state_version": state_version, "lease_id": lease_id }),
            MessageKey::AuditLeaseRevoked,
            params(&[("lease_id", lease_id)]),
        ),
        Err(err) => err_env(catalog, locale_pref, "lease.revoke", err),
    }
}

pub(crate) async fn handle_isolated_proxy_create(
    cp: &ControlPlane,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let outbound = match crate::handlers_util::param_opt_str_strict(p, "outbound", "direct") {
        Ok(s) => s,
        Err(msg) => {
            return crate::handlers_util::invalid_arg_env(
                catalog,
                locale_pref,
                "isolated_proxy.create",
                "outbound",
                msg,
            );
        }
    };
    let ttl_secs = p.get("ttl_secs").and_then(Value::as_u64).unwrap_or(120);
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "isolated_proxy.create", err),
    };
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
        Ok((state_version, info)) => ok_env(
            catalog,
            locale_pref,
            "isolated_proxy.create",
            json!({ "state_version": state_version, "proxy": info }),
            MessageKey::AuditIsolatedProxyCreated,
            params(&[
                ("proxy_id", &info.proxy_id),
                ("listen_addr", &info.listen_addr),
                ("outbound", &info.outbound),
            ]),
        ),
        Err(err) => err_env(catalog, locale_pref, "isolated_proxy.create", err),
    }
}

pub(crate) async fn handle_isolated_proxy_revoke(
    cp: &ControlPlane,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "isolated_proxy.revoke", err),
    };
    let reason = crate::handlers_util::param_str(p, "reason").unwrap_or("revoke proxy");
    if ctx.trust.is_untrusted() {
        let err = cp
            .reject_untrusted_action(
                &actor,
                "isolated_proxy.revoke",
                reason,
                "untrusted_external cannot revoke isolated proxies",
                &ctx,
            )
            .await;
        return err_env(catalog, locale_pref, "isolated_proxy.revoke", err);
    }
    let Some(proxy_id) = crate::handlers_util::param_str(p, "proxy_id")
        .filter(|s| flx_core::is_valid_identifier_slug(s))
    else {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "isolated_proxy.revoke",
            "proxy_id",
            "missing or invalid proxy_id slug",
        );
    };
    match cp
        .revoke_isolated_proxy_with_context(&actor, proxy_id, reason, &ctx)
        .await
    {
        Ok(state_version) => ok_env(
            catalog,
            locale_pref,
            "isolated_proxy.revoke",
            json!({ "state_version": state_version, "proxy_id": proxy_id }),
            MessageKey::AuditIsolatedProxyRevoked,
            params(&[("proxy_id", proxy_id)]),
        ),
        Err(err) => err_env(catalog, locale_pref, "isolated_proxy.revoke", err),
    }
}
