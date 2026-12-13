use std::collections::BTreeMap;

use flx_core::{Actor, ChangeOutcome, GuardrailError};
use flx_i18n::{EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, params};
use serde_json::{Value, json};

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
