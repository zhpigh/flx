use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

use flx_core::cjson as json;
use flx_core::{
    Actor, ChangeOutcome, ClientPlane, ControlPlane, GuardrailError, PlaneContext, QosClass,
    TrustLevel,
};
use flx_i18n::{EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, params};
use serde_json::Value;

use crate::runtime::DaemonRuntime;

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

/// Fail-closed parser for optional five-plane metadata (`client_plane`, `qos_class`, `trust`).
/// Any non-string type (number/bool/object/array) or unknown variant is strictly rejected with
/// `InvalidArgument` — NEVER silently downgraded to `TrustedUser`.
#[inline(never)]
pub(crate) fn parse_plane_context(p: &Value) -> Result<PlaneContext, GuardrailError> {
    let client_plane = match p.get("client_plane") {
        None | Some(Value::Null) => ClientPlane::User,
        Some(Value::String(raw)) => ClientPlane::parse(raw)
            .ok_or_else(|| GuardrailError::invalid_argument("client_plane", raw))?,
        Some(_) => {
            return Err(GuardrailError::invalid_argument(
                "client_plane",
                "client_plane must be a string",
            ));
        }
    };
    let qos_class = match p.get("qos_class") {
        None | Some(Value::Null) => None,
        Some(Value::String(raw)) => Some(
            QosClass::parse(raw)
                .ok_or_else(|| GuardrailError::invalid_argument("qos_class", raw))?,
        ),
        Some(_) => {
            return Err(GuardrailError::invalid_argument(
                "qos_class",
                "qos_class must be a string",
            ));
        }
    };
    let trust = match p.get("trust") {
        None | Some(Value::Null) => TrustLevel::TrustedUser,
        Some(Value::String(raw)) => {
            TrustLevel::parse(raw).ok_or_else(|| GuardrailError::invalid_argument("trust", raw))?
        }
        Some(_) => {
            return Err(GuardrailError::invalid_argument(
                "trust",
                "trust must be a string",
            ));
        }
    };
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
pub(crate) fn ok_connected(
    catalog: &LocaleCatalog,
    locale_pref: &str,
    step_id: &str,
    state_version: u64,
    facts: Value,
) -> ResponseEnvelope {
    ok_env(
        catalog,
        locale_pref,
        step_id,
        facts,
        MessageKey::StatusConnected,
        params(&[("version", &state_version.to_string())]),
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

pub(crate) async fn handle_nodes_list(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    state_version: u64,
) -> ResponseEnvelope {
    let mut nodes = rt.cp.list_nodes().await;
    let cache = rt.latency_cache.read().await;
    for node in &mut nodes {
        node.last_rtt_ms = cache.get(&node.name).copied();
    }
    // P1-3: Never emit plaintext proxy credentials (password/uuid/token/key) over RPC or MCP.
    let redacted: Vec<_> = nodes.iter().map(|n| n.to_redacted_view()).collect();
    ok_connected(
        catalog,
        locale_pref,
        "nodes.list",
        state_version,
        json!({ "state_version": state_version, "nodes": redacted }),
    )
}

pub(crate) async fn handle_lease_list(
    cp: &ControlPlane,
    cat: &LocaleCatalog,
    loc: &str,
    sv: u64,
) -> ResponseEnvelope {
    let leases = cp.list_leases().await;
    ok_connected(
        cat,
        loc,
        "lease.list",
        sv,
        json!({ "state_version": sv, "leases": leases }),
    )
}

pub(crate) async fn handle_isolated_proxy_list(
    cp: &ControlPlane,
    cat: &LocaleCatalog,
    loc: &str,
    sv: u64,
) -> ResponseEnvelope {
    let proxies = cp.list_isolated_proxies().await;
    ok_connected(
        cat,
        loc,
        "isolated_proxy.list",
        sv,
        json!({ "state_version": sv, "proxies": proxies }),
    )
}

pub(crate) async fn handle_audit_list(
    cp: &ControlPlane,
    cat: &LocaleCatalog,
    loc: &str,
    sv: u64,
) -> ResponseEnvelope {
    let audit = cp.audit_log().await;
    ok_connected(
        cat,
        loc,
        "audit.list",
        sv,
        json!({ "state_version": sv, "entries": audit }),
    )
}
