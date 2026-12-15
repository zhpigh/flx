//! Wave 5 AI Intent-Level Connectivity RPC (`intent.connect`):
//! Maps a goal-driven `IntentRoute` into an Anti-Self-Lockout-safe, TTL-bounded,
//! human-preemptible isolated local proxy or ephemeral overlay rule lease.

use std::net::IpAddr;
use std::time::Duration;

use flx_core::{
    AntiSelfLockoutPins, GuardrailError, IntentChannelStrategy, IntentRoute, KeyExchangeSuite,
    RuleExpr, TransportMedium, extract_canonical_host, is_info_placeholder_node, plan_intent_route,
};
use flx_i18n::{LocaleCatalog, MessageKey, ResponseEnvelope, params};
use serde_json::{Value, json};

use crate::handlers::{err_env, ok_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::handlers_util::ok_connected;
use crate::runtime::DaemonRuntime;

pub(crate) async fn handle_intent_connect(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "intent.connect", err),
    };
    let Some(target) = p
        .get("target")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    else {
        return err_env(
            catalog,
            locale_pref,
            "intent.connect",
            GuardrailError::invalid_argument("target", "missing intent target"),
        );
    };

    let ttl_secs = p.get("ttl_secs").and_then(Value::as_u64).unwrap_or(120);
    let reason = p
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("intent connect");
    let preferred_medium = match parse_optional_medium(p) {
        Ok(m) => m,
        Err(err) => return err_env(catalog, locale_pref, "intent.connect", err),
    };
    let preferred_kex = match parse_optional_kex(p) {
        Ok(k) => k,
        Err(err) => return err_env(catalog, locale_pref, "intent.connect", err),
    };

    let intent = IntentRoute {
        target: target.to_string(),
        capability: p
            .get("capability")
            .and_then(Value::as_str)
            .map(String::from),
        preferred_region: p
            .get("preferred_region")
            .and_then(Value::as_str)
            .map(String::from),
        qos_class: ctx.qos_class,
        max_latency_ms: p
            .get("max_latency_ms")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok()),
        ttl_secs,
        preferred_medium,
        preferred_kex,
        plane_context: ctx.clone(),
    };

    let available: Vec<String> = rt
        .cp
        .list_nodes()
        .await
        .into_iter()
        .filter(|n| !is_info_placeholder_node(n))
        .map(|n| n.name)
        .collect();
    let plan = match plan_intent_route(&intent, &available, &AntiSelfLockoutPins::default()) {
        Ok(pl) => pl,
        Err(err) => {
            if ctx.trust.is_untrusted() {
                let _ = rt
                    .cp
                    .reject_untrusted_action(
                        &actor,
                        "intent.connect",
                        reason,
                        "untrusted intent rejected by taint guardrail",
                        &ctx,
                    )
                    .await;
            }
            return err_env(catalog, locale_pref, "intent.connect", err);
        }
    };

    match plan.strategy {
        IntentChannelStrategy::DirectPinnedBypass => {
            let st = rt.cp.status().await;
            ok_connected(
                catalog,
                locale_pref,
                "intent.connect",
                st.state_version,
                json!({
                    "state_version": st.state_version,
                    "plan": plan,
                }),
            )
        }
        IntentChannelStrategy::IsolatedLocalProxy => {
            match rt
                .cp
                .create_isolated_proxy_with_context(
                    &actor,
                    &plan.selected_outbound,
                    Duration::from_secs(plan.ttl_secs),
                    reason,
                    &ctx,
                )
                .await
            {
                Ok((state_version, proxy)) => ok_env(
                    catalog,
                    locale_pref,
                    "intent.connect",
                    json!({
                        "state_version": state_version,
                        "plan": plan,
                        "isolated_proxy": proxy,
                    }),
                    MessageKey::AuditIsolatedProxyCreated,
                    params(&[
                        ("proxy_id", &proxy.proxy_id),
                        ("listen_addr", &proxy.listen_addr),
                        ("outbound", &proxy.outbound),
                    ]),
                ),
                Err(err) => err_env(catalog, locale_pref, "intent.connect", err),
            }
        }
        IntentChannelStrategy::EphemeralRuleLease => {
            let host = match extract_canonical_host(target) {
                Ok(h) => h,
                Err(err) => return err_env(catalog, locale_pref, "intent.connect", err),
            };
            let expr = match host.parse::<IpAddr>() {
                Ok(IpAddr::V4(v4)) => RuleExpr::IpCidr(format!("{v4}/32")),
                Ok(IpAddr::V6(v6)) => RuleExpr::IpCidr(format!("{v6}/128")),
                Err(_) => RuleExpr::DomainExact(host),
            };
            match rt
                .cp
                .add_temp_rule_with_context(
                    &actor,
                    expr,
                    plan.selected_outbound.clone(),
                    Duration::from_secs(plan.ttl_secs),
                    reason,
                    &ctx,
                )
                .await
            {
                Ok((state_version, lease)) => ok_env(
                    catalog,
                    locale_pref,
                    "intent.connect",
                    json!({
                        "state_version": state_version,
                        "plan": plan,
                        "lease": lease,
                    }),
                    MessageKey::AuditTempRuleAdded,
                    params(&[
                        ("rule", &lease.lease_id),
                        ("ttl_secs", &plan.ttl_secs.to_string()),
                    ]),
                ),
                Err(err) => err_env(catalog, locale_pref, "intent.connect", err),
            }
        }
    }
}

fn parse_optional_medium(p: &Value) -> Result<TransportMedium, GuardrailError> {
    match p.get("preferred_medium") {
        None | Some(Value::Null) => Ok(TransportMedium::IpInternet),
        Some(Value::String(s)) => TransportMedium::parse(s)
            .ok_or_else(|| GuardrailError::invalid_argument("preferred_medium", s)),
        Some(_) => Err(GuardrailError::invalid_argument(
            "preferred_medium",
            "must be a string",
        )),
    }
}

fn parse_optional_kex(p: &Value) -> Result<KeyExchangeSuite, GuardrailError> {
    match p.get("preferred_kex") {
        None | Some(Value::Null) => Ok(KeyExchangeSuite::HybridX25519MlKem768),
        Some(Value::String(s)) => KeyExchangeSuite::parse(s)
            .ok_or_else(|| GuardrailError::invalid_argument("preferred_kex", s)),
        Some(_) => Err(GuardrailError::invalid_argument(
            "preferred_kex",
            "must be a string",
        )),
    }
}
