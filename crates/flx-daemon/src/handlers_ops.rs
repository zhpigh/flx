use std::time::Duration;

use flx_core::config::import::import_nodes;
use flx_core::{
    ClientPlane, ControlPlane, GuardrailError, PlaneContext, QosClass, RoutingMode, RuleExpr,
    TrustLevel,
};
use flx_i18n::{LocaleCatalog, MessageKey, ResponseEnvelope, params};
use serde_json::{Value, json};

use crate::handlers::{err_env, ok_env, outcome_to_envelope, parse_actor};

/// Parse optional backwards-compatible five-plane metadata (`client_plane`, `qos_class`, `trust`).
pub(crate) fn parse_plane_context(p: &Value) -> Result<PlaneContext, GuardrailError> {
    let client_plane = match p.get("client_plane").and_then(Value::as_str) {
        Some(raw) => ClientPlane::parse(raw)
            .ok_or_else(|| GuardrailError::invalid_argument("client_plane", raw))?,
        None => ClientPlane::User,
    };
    let qos_class = match p.get("qos_class").and_then(Value::as_str) {
        Some(raw) => Some(
            QosClass::parse(raw)
                .ok_or_else(|| GuardrailError::invalid_argument("qos_class", raw))?,
        ),
        None => None,
    };
    let trust = match p.get("trust").and_then(Value::as_str) {
        Some(raw) => {
            TrustLevel::parse(raw).ok_or_else(|| GuardrailError::invalid_argument("trust", raw))?
        }
        None => TrustLevel::TrustedUser,
    };
    Ok(PlaneContext::new(client_plane, qos_class, trust))
}

pub(crate) async fn handle_nodes_import(
    cp: &ControlPlane,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let Some(payload) = p.get("payload").and_then(Value::as_str) else {
        return err_env(
            catalog,
            locale_pref,
            "nodes.import",
            GuardrailError::invalid_argument("payload", "missing payload string"),
        );
    };
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "nodes.import", err),
    };
    let reason = p
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("rpc import");
    match import_nodes(payload) {
        Ok(nodes) => {
            let names: Vec<String> = nodes.iter().map(|n| n.name.clone()).collect();
            match cp
                .import_nodes_with_context(&actor, nodes, reason, &ctx)
                .await
            {
                Ok((state_version, imported)) => ok_env(
                    catalog,
                    locale_pref,
                    "nodes.import",
                    json!({ "state_version": state_version, "imported": imported, "names": names }),
                    MessageKey::AuditNodeImported,
                    params(&[("count", &imported.to_string())]),
                ),
                Err(err) => err_env(catalog, locale_pref, "nodes.import", err),
            }
        }
        Err(e) => err_env(
            catalog,
            locale_pref,
            "nodes.import",
            GuardrailError::invalid_argument("payload", &e.to_string()),
        ),
    }
}

pub(crate) async fn handle_diagnose(
    cp: &ControlPlane,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let Some(url) = p.get("url").and_then(Value::as_str) else {
        return err_env(
            catalog,
            locale_pref,
            "diagnose",
            GuardrailError::invalid_argument("url", "missing url"),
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
            serde_json::to_value(&report).unwrap_or(Value::Null),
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
    let Some(mode_raw) = p.get("mode").and_then(Value::as_str) else {
        return err_env(
            catalog,
            locale_pref,
            "mode.set",
            GuardrailError::invalid_argument("mode", "missing mode"),
        );
    };
    let Ok(mode) = RoutingMode::parse(mode_raw) else {
        return err_env(
            catalog,
            locale_pref,
            "mode.set",
            GuardrailError::invalid_argument("mode", mode_raw),
        );
    };
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "mode.set", err),
    };
    let reason = p
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("mode switch");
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
    let Some(node) = p.get("outbound").and_then(Value::as_str) else {
        return err_env(
            catalog,
            locale_pref,
            "node.select",
            GuardrailError::invalid_argument("outbound", "missing outbound"),
        );
    };
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "node.select", err),
    };
    let reason = p
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("node select");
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
    let Some(expr) = p
        .get("expr")
        .cloned()
        .and_then(|v| serde_json::from_value::<RuleExpr>(v).ok())
    else {
        return err_env(
            catalog,
            locale_pref,
            "lease.add",
            GuardrailError::invalid_argument("expr", "missing or invalid rule expr"),
        );
    };
    let outbound = p
        .get("outbound")
        .and_then(Value::as_str)
        .unwrap_or("direct")
        .to_string();
    let ttl_secs = p.get("ttl_secs").and_then(Value::as_u64).unwrap_or(60);
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "lease.add", err),
    };
    let reason = p
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("temp rule");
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
    let Some(lease_id) = p.get("lease_id").and_then(Value::as_str) else {
        return err_env(
            catalog,
            locale_pref,
            "lease.revoke",
            GuardrailError::invalid_argument("lease_id", "missing lease_id"),
        );
    };
    let actor = parse_actor(p);
    let reason = p
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("revoke lease");
    match cp.revoke_lease(&actor, lease_id, reason).await {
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
    let outbound = p
        .get("outbound")
        .and_then(Value::as_str)
        .unwrap_or("direct");
    let ttl_secs = p.get("ttl_secs").and_then(Value::as_u64).unwrap_or(120);
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "isolated_proxy.create", err),
    };
    let reason = p
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("isolated proxy");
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
    let Some(proxy_id) = p.get("proxy_id").and_then(Value::as_str) else {
        return err_env(
            catalog,
            locale_pref,
            "isolated_proxy.revoke",
            GuardrailError::invalid_argument("proxy_id", "missing proxy_id"),
        );
    };
    let actor = parse_actor(p);
    let reason = p
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("revoke proxy");
    match cp.revoke_isolated_proxy(&actor, proxy_id, reason).await {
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
