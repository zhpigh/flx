//! Wave 8A Daemon UDS JSON-RPC 2.0 handlers for Liquid Mesh:
//! - `liquid.status`: read-only trust-circle & egress status snapshot
//! - `liquid.route`: fail-closed per-destination QoS-aware path solver (honors AntiSelfLockoutPins)
//! - `liquid.policy`: atomic, taint-guarded, human-sovereign, audited egress & pin policy

use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

use flx_core::{GuardrailError, OutboundProtocol, QosClass, extract_canonical_host};
use flx_i18n::{LocaleCatalog, MessageKey, ResponseEnvelope, params};
use flx_mesh::{EgressTruth, LinkMetrics, LiquidMedium, ShareEgressPolicy, UpstreamProxyCandidate};
use serde_json::{Value, json};

use crate::handlers::{err_env, ok_env, parse_actor};
use crate::handlers_ops::parse_plane_context;
use crate::runtime::DaemonRuntime;

const MAX_POLICY_TTL_SECS: u64 = 86_400;

pub(crate) fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub(crate) async fn handle_liquid_status(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
) -> ResponseEnvelope {
    let st = rt.cp.status().await;
    let snap = rt.mesh.write().await.liquid.status_snapshot(now_unix_ms());
    ok_env(
        catalog,
        locale_pref,
        "liquid.status",
        json!({
            "state_version": st.state_version,
            "liquid": snap,
        }),
        MessageKey::StatusConnected,
        params(&[("version", &st.state_version.to_string())]),
    )
}

pub(crate) async fn handle_liquid_route(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let Some(target) = p.get("target").and_then(Value::as_str) else {
        return err_env(
            catalog,
            locale_pref,
            "liquid.route",
            GuardrailError::invalid_argument("target", "missing target string"),
        );
    };
    if let Err(err) = extract_canonical_host(target) {
        return err_env(catalog, locale_pref, "liquid.route", err);
    }
    let qos_class = match p.get("qos_class") {
        None | Some(Value::Null) => QosClass::ControlTunnel,
        Some(Value::String(raw)) => match QosClass::parse(raw) {
            Some(q) => q,
            None => {
                return err_env(
                    catalog,
                    locale_pref,
                    "liquid.route",
                    GuardrailError::invalid_argument("qos_class", raw),
                );
            }
        },
        Some(_) => {
            return err_env(
                catalog,
                locale_pref,
                "liquid.route",
                GuardrailError::invalid_argument("qos_class", "qos_class must be a string"),
            );
        }
    };

    let now_ms = now_unix_ms();
    let nodes = rt.cp.list_nodes().await;
    let pins = rt.cp.pins().await;
    let decision = {
        let mut mesh = rt.mesh.write().await;
        // P2-4: Synchronize upstreams and purge any stale nodes removed from ControlPlane.
        let mut active_names = HashSet::new();
        for node in nodes {
            if matches!(
                node.protocol,
                OutboundProtocol::Direct | OutboundProtocol::Reject
            ) {
                continue;
            }
            active_names.insert(node.name.clone());
            mesh.liquid.upsert_upstream(UpstreamProxyCandidate {
                name: node.name,
                region_tags: Vec::new(),
                metrics: LinkMetrics::new(85, 12, 0, 50_000, LiquidMedium::P2pUdp, now_ms),
                truth: EgressTruth::Degraded,
                target_metrics: Vec::new(),
            });
        }
        mesh.liquid.retain_upstreams(&active_names);
        match mesh
            .liquid
            .route_target_with_pins(target, qos_class, now_ms, &pins)
        {
            Ok(d) => d,
            Err(err) => return err_env(catalog, locale_pref, "liquid.route", err),
        }
    };

    let st = rt.cp.status().await;
    ok_env(
        catalog,
        locale_pref,
        "liquid.route",
        json!({
            "state_version": st.state_version,
            "decision": decision,
        }),
        MessageKey::StatusConnected,
        params(&[("version", &st.state_version.to_string())]),
    )
}

pub(crate) async fn handle_liquid_policy(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "liquid.policy", err),
    };
    let reason = p
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("liquid policy update");

    if ctx.trust.is_untrusted() {
        let err = rt
            .cp
            .reject_untrusted_action(
                &actor,
                "liquid.policy",
                reason,
                "untrusted_external cannot mutate liquid mesh policy",
                &ctx,
            )
            .await;
        return err_env(catalog, locale_pref, "liquid.policy", err);
    }

    let share_egress = match parse_share_egress(p) {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "liquid.policy", err),
    };
    let pin_target = match parse_opt_string(p, "pin_target") {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "liquid.policy", err),
    };
    let pin_peer_id = match parse_opt_nonempty_peer(p, "pin_peer_id") {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "liquid.policy", err),
    };
    let clear_pin_target = match parse_opt_string(p, "clear_pin_target") {
        Ok(v) => v,
        Err(err) => return err_env(catalog, locale_pref, "liquid.policy", err),
    };
    let ttl_secs = match p.get("ttl_secs") {
        None | Some(Value::Null) => None,
        Some(v) => match v.as_u64() {
            Some(t) if (1..=MAX_POLICY_TTL_SECS).contains(&t) => Some(t),
            _ => {
                return err_env(
                    catalog,
                    locale_pref,
                    "liquid.policy",
                    GuardrailError::invalid_argument("ttl_secs", "ttl_secs must be 1..=86400"),
                );
            }
        },
    };
    if share_egress.is_none() && pin_target.is_none() && clear_pin_target.is_none() {
        return err_env(
            catalog,
            locale_pref,
            "liquid.policy",
            GuardrailError::invalid_argument(
                "policy",
                "at least one of share_egress, pin_target, or clear_pin_target is required",
            ),
        );
    }

    // P1-3(c) / Guardrail #3: Permanent egress-sharing sovereignty is strictly Human-only.
    if share_egress.is_some() && actor.is_ai() {
        let err = rt
            .cp
            .reject_untrusted_action(
                &actor,
                "liquid.policy",
                reason,
                "AI actor cannot mutate permanent share_egress sovereignty policy",
                &ctx,
            )
            .await;
        return err_env(catalog, locale_pref, "liquid.policy", err);
    }

    let actor_is_human = !actor.is_ai();
    let now_ms = now_unix_ms();
    let pins = rt.cp.pins().await;
    let mut detail_parts: Vec<String> = Vec::new();
    let snap = {
        let mut mesh = rt.mesh.write().await;
        // P1-3(b): Validate EVERY sub-operation before mutating ANY state (strict atomicity).
        if let Some(t) = pin_target {
            let host = match extract_canonical_host(t) {
                Ok(h) => h.to_ascii_lowercase(),
                Err(err) => return err_env(catalog, locale_pref, "liquid.policy", err),
            };
            if !actor_is_human && pins.is_pinned_host(&host) {
                return err_env(
                    catalog,
                    locale_pref,
                    "liquid.policy",
                    GuardrailError::pinned(&host),
                );
            }
            if !actor_is_human && mesh.liquid.has_human_pin(t, now_ms).unwrap_or(false) {
                return err_env(
                    catalog,
                    locale_pref,
                    "liquid.policy",
                    GuardrailError::tainted(
                        "liquid.policy",
                        "AI actor cannot override an active Human destination pin",
                    ),
                );
            }
        }
        if let Some(t) = clear_pin_target {
            if let Err(err) = extract_canonical_host(t) {
                return err_env(catalog, locale_pref, "liquid.policy", err);
            }
            if !actor_is_human && mesh.liquid.has_human_pin(t, now_ms).unwrap_or(false) {
                return err_env(
                    catalog,
                    locale_pref,
                    "liquid.policy",
                    GuardrailError::tainted(
                        "liquid.policy",
                        "AI actor cannot clear an active Human destination pin",
                    ),
                );
            }
        }

        // All checks passed: apply mutations atomically.
        if let Some(pol) = share_egress {
            mesh.liquid.set_share_egress(pol);
            detail_parts.push(format!("share_egress={}", pol.as_str()));
        }
        if let Some(target_raw) = pin_target {
            let eff_ttl_ms = if actor_is_human {
                ttl_secs.map(|s| s.saturating_mul(1_000))
            } else {
                Some(ttl_secs.unwrap_or(300).saturating_mul(1_000))
            };
            match mesh.liquid.set_pin_with_pins(
                target_raw,
                pin_peer_id.clone(),
                actor_is_human,
                eff_ttl_ms,
                now_ms,
                &pins,
            ) {
                Ok(pin) => detail_parts.push(format!("pin={}", pin.target_host)),
                Err(err) => return err_env(catalog, locale_pref, "liquid.policy", err),
            }
        }
        if let Some(clear_raw) = clear_pin_target {
            match mesh.liquid.clear_pin(clear_raw, actor_is_human, now_ms) {
                Ok(removed) => detail_parts.push(format!("clear_pin={removed}")),
                Err(err) => return err_env(catalog, locale_pref, "liquid.policy", err),
            }
        }
        mesh.liquid.status_snapshot(now_ms)
    };

    match rt
        .cp
        .record_audited_mutation(
            &actor,
            "liquid_policy",
            reason,
            detail_parts.join(","),
            &ctx,
        )
        .await
    {
        Ok(state_version) => ok_env(
            catalog,
            locale_pref,
            "liquid.policy",
            json!({
                "state_version": state_version,
                "liquid": snap,
            }),
            MessageKey::StatusConnected,
            params(&[("version", &state_version.to_string())]),
        ),
        Err(err) => err_env(catalog, locale_pref, "liquid.policy", err),
    }
}

fn parse_share_egress(p: &Value) -> Result<Option<ShareEgressPolicy>, GuardrailError> {
    match p.get("share_egress") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(raw)) => ShareEgressPolicy::parse(raw)
            .map(Some)
            .ok_or_else(|| GuardrailError::invalid_argument("share_egress", raw)),
        Some(_) => Err(GuardrailError::invalid_argument(
            "share_egress",
            "share_egress must be a string",
        )),
    }
}

fn parse_opt_string<'a>(p: &'a Value, field: &str) -> Result<Option<&'a str>, GuardrailError> {
    match p.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(raw)) => Ok(Some(raw.as_str())),
        Some(_) => Err(GuardrailError::invalid_argument(field, "must be a string")),
    }
}

fn parse_opt_nonempty_peer(p: &Value, field: &str) -> Result<Option<String>, GuardrailError> {
    match p.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(raw))
            if !raw.trim().is_empty() && !raw.chars().any(char::is_control) =>
        {
            Ok(Some(raw.trim().to_string()))
        }
        Some(_) => Err(GuardrailError::invalid_argument(
            field,
            "must be a non-empty string without control characters",
        )),
    }
}
