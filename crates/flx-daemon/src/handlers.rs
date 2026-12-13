use std::collections::BTreeMap;

use flx_core::{Actor, ChangeOutcome, ControlPlane, GuardrailError};
use flx_i18n::{EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, params};
use serde_json::{Value, json};

use crate::handlers_ops::{
    handle_diagnose, handle_isolated_proxy_create, handle_isolated_proxy_revoke, handle_lease_add,
    handle_lease_revoke, handle_mode_set, handle_node_select, handle_nodes_import,
};
use crate::handlers_wave2::{
    handle_ewma_probe, handle_ewma_status, handle_inbound_status, handle_killswitch_set,
    handle_killswitch_status, handle_protocols_list, handle_scene_evaluate, handle_scene_status,
};
use crate::protocol::RpcRequest;
use crate::runtime::DaemonRuntime;

/// Dispatch a verified JSON-RPC 2.0 request to a standalone `ControlPlane`.
pub async fn dispatch_rpc(cp: &ControlPlane, req: &RpcRequest) -> ResponseEnvelope {
    let rt = DaemonRuntime::new(cp.clone());
    dispatch_rpc_with_runtime(&rt, req).await
}

/// Dispatch a verified JSON-RPC 2.0 request against a live `DaemonRuntime`.
pub async fn dispatch_rpc_with_runtime(rt: &DaemonRuntime, req: &RpcRequest) -> ResponseEnvelope {
    let cp = &rt.cp;
    let status_snapshot = cp.status().await;
    let locale_pref = req
        .locale
        .as_deref()
        .unwrap_or(&status_snapshot.locale)
        .to_string();
    let catalog = cp.catalog().await;

    let response = match req.method.as_str() {
        "status" => ok_env(
            &catalog,
            &locale_pref,
            "status",
            serde_json::to_value(&status_snapshot).unwrap_or(Value::Null),
            MessageKey::StatusRunning,
            params(&[
                ("mode", status_snapshot.mode.as_str()),
                ("outbound", &status_snapshot.selected_outbound),
            ]),
        ),
        "nodes.list" => {
            let nodes = cp.list_nodes().await;
            ok_env(
                &catalog,
                &locale_pref,
                "nodes.list",
                json!({ "state_version": status_snapshot.state_version, "nodes": nodes }),
                MessageKey::StatusConnected,
                params(&[("version", &status_snapshot.state_version.to_string())]),
            )
        }
        "nodes.import" => handle_nodes_import(cp, &catalog, &locale_pref, &req.params).await,
        "diagnose" => handle_diagnose(cp, &catalog, &locale_pref, &req.params).await,
        "mode.set" => handle_mode_set(cp, &catalog, &locale_pref, &req.params).await,
        "node.select" => handle_node_select(cp, &catalog, &locale_pref, &req.params).await,
        "tx.confirm" => handle_tx_confirm(cp, &catalog, &locale_pref, &req.params).await,
        "rollback" => handle_rollback(cp, &catalog, &locale_pref, &req.params).await,
        "lease.add" => handle_lease_add(cp, &catalog, &locale_pref, &req.params).await,
        "lease.list" => {
            let leases = cp.list_leases().await;
            ok_env(
                &catalog,
                &locale_pref,
                "lease.list",
                json!({ "state_version": status_snapshot.state_version, "leases": leases }),
                MessageKey::StatusConnected,
                params(&[("version", &status_snapshot.state_version.to_string())]),
            )
        }
        "lease.revoke" => handle_lease_revoke(cp, &catalog, &locale_pref, &req.params).await,
        "human.preempt" => handle_human_preempt(cp, &catalog, &locale_pref, &req.params).await,
        "isolated_proxy.create" => {
            handle_isolated_proxy_create(cp, &catalog, &locale_pref, &req.params).await
        }
        "isolated_proxy.list" => {
            let proxies = cp.list_isolated_proxies().await;
            ok_env(
                &catalog,
                &locale_pref,
                "isolated_proxy.list",
                json!({ "state_version": status_snapshot.state_version, "proxies": proxies }),
                MessageKey::StatusConnected,
                params(&[("version", &status_snapshot.state_version.to_string())]),
            )
        }
        "isolated_proxy.revoke" => {
            handle_isolated_proxy_revoke(cp, &catalog, &locale_pref, &req.params).await
        }
        "preferences.set" => handle_preferences_set(cp, &catalog, &locale_pref, &req.params).await,
        "audit.list" => {
            let audit = cp.audit_log().await;
            ok_env(
                &catalog,
                &locale_pref,
                "audit.list",
                json!({ "state_version": status_snapshot.state_version, "entries": audit }),
                MessageKey::StatusConnected,
                params(&[("version", &status_snapshot.state_version.to_string())]),
            )
        }
        "protocols.list" => handle_protocols_list(rt, &catalog, &locale_pref).await,
        "ewma.status" => handle_ewma_status(rt, &catalog, &locale_pref).await,
        "ewma.probe" => handle_ewma_probe(rt, &catalog, &locale_pref, &req.params).await,
        "inbound.status" => handle_inbound_status(rt, &catalog, &locale_pref).await,
        "killswitch.status" => handle_killswitch_status(rt, &catalog, &locale_pref).await,
        "killswitch.set" => handle_killswitch_set(rt, &catalog, &locale_pref, &req.params).await,
        "scene.status" => handle_scene_status(rt, &catalog, &locale_pref).await,
        "scene.evaluate" => handle_scene_evaluate(rt, &catalog, &locale_pref, &req.params).await,
        other => err_env(
            &catalog,
            &locale_pref,
            "rpc.dispatch",
            GuardrailError::not_found(other),
        ),
    };

    if matches!(
        req.method.as_str(),
        "mode.set"
            | "node.select"
            | "tx.confirm"
            | "rollback"
            | "lease.add"
            | "lease.revoke"
            | "human.preempt"
            | "nodes.import"
    ) {
        let _ = rt.reconcile_mixed_routing().await;
    }

    response
}

async fn handle_tx_confirm(
    cp: &ControlPlane,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let Some(tx_id) = p.get("tx_id").and_then(Value::as_str) else {
        return err_env(
            catalog,
            locale_pref,
            "tx.confirm",
            GuardrailError::invalid_argument("tx_id", "missing tx_id"),
        );
    };
    let actor = parse_actor(p);
    match cp.confirm_transaction(&actor, tx_id).await {
        Ok((state_version, mode, outbound)) => ok_env(
            catalog,
            locale_pref,
            "tx.confirm",
            json!({
                "state_version": state_version,
                "tx_id": tx_id,
                "mode": mode,
                "selected_outbound": outbound,
            }),
            MessageKey::AuditModeSwitchConfirmed,
            params(&[("tx_id", tx_id), ("mode", mode.as_str())]),
        ),
        Err(err) => err_env(catalog, locale_pref, "tx.confirm", err),
    }
}

async fn handle_rollback(
    cp: &ControlPlane,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let actor = parse_actor(p);
    let snap_id = p.get("snapshot_id").and_then(Value::as_str);
    let reason = p
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("rollback");
    match cp.rollback(&actor, snap_id, reason).await {
        Ok((state_version, snap)) => ResponseEnvelope::build(
            catalog,
            locale_pref,
            EnvelopeInput {
                ok: true,
                code: ResponseCode::RollbackTriggered,
                step_id: Some("rollback".to_string()),
                retryable: false,
                facts: json!({
                    "state_version": state_version,
                    "snapshot_id": snap.snapshot_id,
                    "mode": snap.mode,
                    "selected_outbound": snap.selected_outbound,
                }),
                message_key: MessageKey::AuditManualRollback,
                params: params(&[("snapshot_id", &snap.snapshot_id)]),
                next_action_key: None,
                next_action_params: BTreeMap::new(),
                diagnostic: None,
            },
        ),
        Err(err) => err_env(catalog, locale_pref, "rollback", err),
    }
}

async fn handle_human_preempt(
    cp: &ControlPlane,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let human_id = p.get("actor_id").and_then(Value::as_str).unwrap_or("owner");
    let reason = p
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("human preempt");
    let (state_version, count) = cp.human_preempt(human_id, reason).await;
    ok_env(
        catalog,
        locale_pref,
        "human.preempt",
        json!({ "state_version": state_version, "preempted": count }),
        MessageKey::AuditHumanPreemption,
        params(&[("count", &count.to_string())]),
    )
}

async fn handle_preferences_set(
    cp: &ControlPlane,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let theme = p.get("theme").and_then(Value::as_str);
    let locale = p.get("locale").and_then(Value::as_str);
    let actor = parse_actor(p);
    let reason = p
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("update preferences");
    match cp.set_preferences(&actor, theme, locale, reason).await {
        Ok(status) => ok_env(
            catalog,
            &status.active_locale,
            "preferences.set",
            serde_json::to_value(&status).unwrap_or(Value::Null),
            MessageKey::AuditPreferencesUpdated,
            params(&[("theme", status.theme.as_str()), ("locale", &status.locale)]),
        ),
        Err(err) => err_env(catalog, locale_pref, "preferences.set", err),
    }
}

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
