use std::collections::BTreeMap;

use flx_core::{
    Actor, ChangeOutcome, ClientPlane, ControlPlane, GuardrailError, PlaneContext, QosClass,
    TrustLevel,
};
use flx_i18n::{EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, params};
use serde_json::{Value, json};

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
    let kind = p
        .get("actor_kind")
        .and_then(Value::as_str)
        .unwrap_or("human");
    let id = p
        .get("actor_id")
        .and_then(Value::as_str)
        .unwrap_or("default");
    if kind.eq_ignore_ascii_case("ai") {
        Actor::Ai(id.to_string())
    } else {
        Actor::Human(id.to_string())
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

#[cold]
#[inline(never)]
pub(crate) async fn reject_untrusted_env(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    actor: &Actor,
    step_and_reason: (&str, &str),
    detail: &str,
    ctx: &PlaneContext,
) -> ResponseEnvelope {
    let (step_id, reason) = step_and_reason;
    let err = rt
        .cp
        .reject_untrusted_action(actor, step_id, reason, detail, ctx)
        .await;
    err_env(catalog, locale_pref, step_id, err)
}

#[inline(never)]
pub(crate) fn param_str<'a>(p: &'a Value, key: &str) -> Option<&'a str> {
    p.get(key).and_then(Value::as_str)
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
    catalog: &LocaleCatalog,
    locale_pref: &str,
    state_version: u64,
) -> ResponseEnvelope {
    let leases = cp.list_leases().await;
    ok_connected(
        catalog,
        locale_pref,
        "lease.list",
        state_version,
        json!({ "state_version": state_version, "leases": leases }),
    )
}

pub(crate) async fn handle_isolated_proxy_list(
    cp: &ControlPlane,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    state_version: u64,
) -> ResponseEnvelope {
    let proxies = cp.list_isolated_proxies().await;
    ok_connected(
        catalog,
        locale_pref,
        "isolated_proxy.list",
        state_version,
        json!({ "state_version": state_version, "proxies": proxies }),
    )
}

pub(crate) async fn handle_audit_list(
    cp: &ControlPlane,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    state_version: u64,
) -> ResponseEnvelope {
    let audit = cp.audit_log().await;
    ok_connected(
        catalog,
        locale_pref,
        "audit.list",
        state_version,
        json!({ "state_version": state_version, "entries": audit }),
    )
}
