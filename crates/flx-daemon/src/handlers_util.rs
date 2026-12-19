use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

use flx_core::cjson as json;
use flx_core::{
    Actor, ChangeOutcome, ClientPlane, GuardrailError, PlaneContext, ProbeLatency, QosClass,
    TrustLevel,
};
use flx_i18n::{EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, params};
use serde_json::Value;

use crate::runtime::DaemonRuntime;

pub(crate) const RPC_META_KEYS: &[&str] = &[
    "actor_kind",
    "actor_id",
    "client_plane",
    "qos_class",
    "trust",
    "locale",
];

#[inline(never)]
pub(crate) fn outcome_to_envelope(
    catalog: &LocaleCatalog,
    locale_pref: &str,
    step_id: &str,
    outcome: ChangeOutcome,
    target_label: &str,
) -> ResponseEnvelope {
    match outcome {
        ChangeOutcome::Committed {
            state_version,
            snapshot_id,
            preempted_leases,
        } => ok_env(
            catalog,
            locale_pref,
            step_id,
            json!({
                "state_version": state_version,
                "snapshot_id": snapshot_id,
                "preempted_leases": preempted_leases,
                "committed": true,
            }),
            if step_id == "node.select" {
                MessageKey::AuditNodeSelected
            } else {
                MessageKey::AuditModeSwitchConfirmed
            },
            if step_id == "node.select" {
                params(&[("outbound", target_label)])
            } else {
                params(&[("tx_id", "human_direct"), ("mode", target_label)])
            },
        ),
        ChangeOutcome::PendingConfirm { state_version, tx } => ResponseEnvelope::build(
            catalog,
            locale_pref,
            EnvelopeInput {
                ok: true,
                code: ResponseCode::ApprovalRequired,
                step_id: Some(step_id.to_string()),
                retryable: false,
                facts: json!({
                    "state_version": state_version,
                    "committed": false,
                    "pending_tx": tx,
                }),
                message_key: MessageKey::ErrApprovalRequired,
                params: params(&[
                    ("tx_id", &tx.tx_id),
                    ("deadline_ms", &tx.deadline_ms.to_string()),
                ]),
                next_action_key: Some(MessageKey::NextConfirmOrWaitRollback),
                next_action_params: params(&[("tx_id", &tx.tx_id)]),
                diagnostic: None,
            },
        ),
    }
}

#[inline(never)]
pub(crate) fn parse_actor(p: &Value) -> Actor {
    let kind = param_str(p, "actor_kind").unwrap_or("human");
    let id = param_str(p, "actor_id").unwrap_or("default").to_string();
    if kind.eq_ignore_ascii_case("ai") {
        Actor::Ai(id)
    } else {
        Actor::Human(id)
    }
}

fn parse_plane_field<T>(
    p: &Value,
    key: &'static str,
    default: T,
    parse: fn(&str) -> Option<T>,
) -> Result<T, GuardrailError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::String(raw)) => {
            parse(raw).ok_or_else(|| GuardrailError::invalid_argument(key, raw))
        }
        Some(_) => Err(GuardrailError::invalid_argument(
            key,
            &format!("{key} must be a string"),
        )),
    }
}

/// Fail-closed parser for optional five-plane metadata (`client_plane`, `qos_class`, `trust`).
/// Any non-string type (number/bool/object/array) or unknown variant is strictly rejected with
/// `InvalidArgument` — NEVER silently downgraded to `TrustedUser`.
#[inline(never)]
pub(crate) fn parse_plane_context(p: &Value) -> Result<PlaneContext, GuardrailError> {
    let client_plane = parse_plane_field(p, "client_plane", ClientPlane::User, ClientPlane::parse)?;
    let qos_class = parse_plane_field(p, "qos_class", None, |s| QosClass::parse(s).map(Some))?;
    let trust = parse_plane_field(p, "trust", TrustLevel::TrustedUser, TrustLevel::parse)?;
    Ok(PlaneContext::new(client_plane, qos_class, trust))
}

#[inline(never)]
pub(crate) fn ok_env(
    catalog: &LocaleCatalog,
    locale_pref: &str,
    step_id: &str,
    facts: Value,
    message_key: MessageKey,
    msg_params: BTreeMap<String, String>,
) -> ResponseEnvelope {
    ResponseEnvelope::build(
        catalog,
        locale_pref,
        EnvelopeInput {
            ok: true,
            code: ResponseCode::Ok,
            step_id: Some(step_id.to_string()),
            retryable: false,
            facts,
            message_key,
            params: msg_params,
            next_action_key: None,
            next_action_params: BTreeMap::new(),
            diagnostic: None,
        },
    )
}

#[inline(never)]
pub(crate) fn merge_facts(
    sv: u64,
    schema: Option<&str>,
    base: Value,
    extra: &[(&str, Value)],
    null_defaults: &[&str],
) -> Value {
    let mut map = match base {
        Value::Object(m) => m,
        _ => serde_json::Map::new(),
    };
    map.insert("state_version".into(), Value::from(sv));
    if let Some(s) = schema {
        map.insert("schema_version".into(), Value::String(s.into()));
    }
    for (k, v) in extra {
        map.insert((*k).into(), v.clone());
    }
    for k in null_defaults {
        map.entry((*k).to_string()).or_insert(Value::Null);
    }
    Value::Object(map)
}

#[inline(never)]
pub(crate) fn ok_connected(
    cat: &LocaleCatalog,
    loc: &str,
    step: &str,
    sv: u64,
    facts: Value,
) -> ResponseEnvelope {
    let vs = sv.to_string();
    ok_env(
        cat,
        loc,
        step,
        facts,
        MessageKey::StatusConnected,
        params(&[("version", &vs)]),
    )
}

#[cold]
#[inline(never)]
pub(crate) fn err_env(
    catalog: &LocaleCatalog,
    locale_pref: &str,
    step_id: &str,
    err: GuardrailError,
) -> ResponseEnvelope {
    ResponseEnvelope::build(
        catalog,
        locale_pref,
        EnvelopeInput {
            ok: false,
            code: err.code,
            step_id: Some(step_id.to_string()),
            retryable: err.retryable,
            facts: json!({}),
            message_key: err.message_key,
            params: err.params,
            next_action_key: err.next_action_key,
            next_action_params: BTreeMap::new(),
            diagnostic: err.diagnostic,
        },
    )
}

#[cold]
#[inline(never)]
pub(crate) fn invalid_arg_env(
    catalog: &LocaleCatalog,
    locale_pref: &str,
    step_id: &str,
    field: &str,
    detail: &str,
) -> ResponseEnvelope {
    err_env(
        catalog,
        locale_pref,
        step_id,
        GuardrailError::invalid_argument(field, detail),
    )
}

pub(crate) type BoxEnvFut<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;
pub(crate) type BoxCtxFut<'a> =
    Pin<Box<dyn Future<Output = Result<(Actor, PlaneContext), ResponseEnvelope>> + Send + 'a>>;

#[cold]
#[inline(never)]
pub(crate) fn reject_untrusted_env<'a>(
    rt: &'a DaemonRuntime,
    catalog: &'a LocaleCatalog,
    locale_pref: &'a str,
    actor: &'a Actor,
    step_and_reason: (&'a str, &'a str),
    detail: &'a str,
    ctx: &'a PlaneContext,
) -> BoxEnvFut<'a> {
    Box::pin(async move {
        let (step_id, reason) = step_and_reason;
        let err = rt
            .cp
            .reject_untrusted_action(actor, step_id, reason, detail, ctx)
            .await;
        err_env(catalog, locale_pref, step_id, err)
    })
}

#[inline(never)]
pub(crate) fn parse_trusted_ctx<'a>(
    rt: &'a DaemonRuntime,
    catalog: &'a LocaleCatalog,
    locale_pref: &'a str,
    p: &'a Value,
    step_and_reason: (&'a str, &'a str),
    deny_detail: &'a str,
) -> BoxCtxFut<'a> {
    Box::pin(async move {
        let actor = parse_actor(p);
        let ctx = match parse_plane_context(p) {
            Ok(c) => c,
            Err(err) => return Err(err_env(catalog, locale_pref, step_and_reason.0, err)),
        };
        if ctx.trust.is_untrusted() {
            return Err(reject_untrusted_env(
                rt,
                catalog,
                locale_pref,
                &actor,
                step_and_reason,
                deny_detail,
                &ctx,
            )
            .await);
        }
        Ok((actor, ctx))
    })
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(crate) fn parse_strict_human_ctx<'a>(
    rt: &'a DaemonRuntime,
    catalog: &'a LocaleCatalog,
    locale_pref: &'a str,
    p: &'a Value,
    step_and_reason: (&'a str, &'a str),
    deny_untrusted: &'a str,
    deny_non_human: &'a str,
) -> BoxCtxFut<'a> {
    Box::pin(async move {
        let (actor, ctx) =
            parse_trusted_ctx(rt, catalog, locale_pref, p, step_and_reason, deny_untrusted).await?;
        let explicit_non_human = p
            .get("actor_kind")
            .is_some_and(|v| v.as_str().is_none_or(|s| !s.eq_ignore_ascii_case("human")));
        if !actor.is_human() || explicit_non_human {
            return Err(err_env(
                catalog,
                locale_pref,
                step_and_reason.0,
                GuardrailError::unauthorized(step_and_reason.0, deny_non_human),
            ));
        }
        Ok((actor, ctx))
    })
}

#[inline(never)]
pub(crate) fn param_str<'a>(p: &'a Value, key: &str) -> Option<&'a str> {
    p.get(key).and_then(Value::as_str)
}

/// Extract a non-empty string parameter rejecting pure-whitespace or leading/trailing whitespace.
#[inline(never)]
pub(crate) fn param_str_strict<'a>(p: &'a Value, key: &str) -> Option<&'a str> {
    param_str(p, key).filter(|s| !s.is_empty() && s.trim() == *s)
}

/// Optional strict string param: `None`/`Null` -> `default`; non-string/blank/padded -> `Err`.
#[inline(never)]
pub(crate) fn param_opt_str_strict<'a>(
    p: &'a Value,
    key: &str,
    default: &'a str,
) -> Result<&'a str, &'static str> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::String(s)) if !s.is_empty() && s.trim() == s => Ok(s.as_str()),
        Some(_) => Err("must be a non-empty string without surrounding whitespace"),
    }
}

pub(crate) async fn handle_simple_list(
    op: u8,
    rt: &DaemonRuntime,
    cat: &LocaleCatalog,
    loc: &str,
    sv: u64,
) -> ResponseEnvelope {
    let (step, facts) = match op {
        0 => {
            let mut nodes = rt.list_nodes().await;
            let cache = rt.latency_cache.read().await;
            let probe_cache = rt.probe_status_cache.read().await;
            let mut redacted = Vec::with_capacity(nodes.len());
            for node in &mut nodes {
                node.last_rtt_ms = cache.get(&node.name).copied().filter(|&ms| ms >= 1);
                let mut view = flx_core::jval(&node.to_redacted_view());
                if let Some(obj) = view.as_object_mut() {
                    let st = probe_cache
                        .get(&node.name)
                        .copied()
                        .unwrap_or(ProbeLatency::Untested);
                    obj.insert("probe_latency".into(), flx_core::jval(&st));
                }
                redacted.push(view);
            }
            (
                "nodes.list",
                json!({ "state_version": sv, "nodes": redacted }),
            )
        }
        1 => {
            let v = rt.cp.list_leases().await;
            ("lease.list", json!({ "state_version": sv, "leases": v }))
        }
        2 => {
            let v = rt.cp.list_isolated_proxies().await;
            (
                "isolated_proxy.list",
                json!({ "state_version": sv, "proxies": v }),
            )
        }
        _ => {
            let v = rt.cp.audit_log().await;
            ("audit.list", json!({ "state_version": sv, "entries": v }))
        }
    };
    ok_connected(cat, loc, step, sv, facts)
}
