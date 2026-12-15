use std::collections::BTreeMap;

use flx_core::{ControlPlane, GuardrailError};
use flx_i18n::{EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, params};
use serde_json::{Value, json};

use crate::handlers_intent::handle_intent_connect;
use crate::handlers_ops::{
    handle_diagnose, handle_isolated_proxy_create, handle_isolated_proxy_revoke, handle_lease_add,
    handle_lease_revoke, handle_mode_set, handle_node_select, handle_nodes_import,
    parse_plane_context,
};
use crate::handlers_pair::{handle_pair_create, handle_pair_inspect};
use crate::handlers_sub::{handle_sub_fetch, handle_sub_list, handle_sub_refresh};
use crate::handlers_transfer::{
    handle_transfer_offer, handle_transfer_resume, handle_transfer_status,
};
pub(crate) use crate::handlers_util::{err_env, ok_env, outcome_to_envelope, parse_actor};
use crate::handlers_wave2::{
    handle_ewma_probe, handle_ewma_status, handle_inbound_status, handle_killswitch_set,
    handle_killswitch_status, handle_protocols_list, handle_scene_evaluate, handle_scene_status,
};
use crate::handlers_wave5::{
    handle_heal_run, handle_mesh_expose, handle_mesh_peers, handle_mesh_status,
};
use crate::handlers_wave6::{handle_status, handle_sysproxy_restore, handle_sysproxy_status};
use crate::handlers_wave8::{handle_liquid_policy, handle_liquid_route, handle_liquid_status};
use crate::handlers_wave10::{
    handle_connections_list, handle_nodes_remove, handle_nodes_test_latency, handle_sysproxy_apply,
    handle_traffic_stats,
};
use crate::handlers_wave11::{handle_rules_list, handle_rules_set, handle_rules_test};
use crate::handlers_wave12::handle_network_recover;
use crate::handlers_wave13::{handle_dns_resolve, handle_dns_stats, handle_privacy_posture};
use crate::handlers_web_share::handle_transfer_web_share;
use crate::handlers_wifi_guard::handle_wifi_guard;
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
        "status" => handle_status(rt, &catalog, &locale_pref).await,
        "nodes.list" => {
            let mut nodes = cp.list_nodes().await;
            let cache = rt.latency_cache.read().await;
            for node in &mut nodes {
                node.last_rtt_ms = cache.get(&node.name).copied();
            }
            // P1-3: Never emit plaintext proxy credentials (password/uuid/token/key) over RPC or MCP.
            let redacted: Vec<_> = nodes.iter().map(|n| n.to_redacted_view()).collect();
            ok_env(
                &catalog,
                &locale_pref,
                "nodes.list",
                json!({ "state_version": status_snapshot.state_version, "nodes": redacted }),
                MessageKey::StatusConnected,
                params(&[("version", &status_snapshot.state_version.to_string())]),
            )
        }
        "nodes.import" => handle_nodes_import(cp, &catalog, &locale_pref, &req.params).await,
        "nodes.remove" => handle_nodes_remove(rt, &catalog, &locale_pref, &req.params).await,
        "nodes.test_latency" => {
            handle_nodes_test_latency(rt, &catalog, &locale_pref, &req.params).await
        }
        "sub.fetch" => handle_sub_fetch(rt, &catalog, &locale_pref, &req.params).await,
        "sub.list" => handle_sub_list(rt, &catalog, &locale_pref, &req.params).await,
        "sub.refresh" => handle_sub_refresh(rt, &catalog, &locale_pref, &req.params).await,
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
        "human.preempt" => handle_human_preempt(rt, &catalog, &locale_pref, &req.params).await,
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
        "heal.run" => handle_heal_run(rt, &catalog, &locale_pref, &req.params).await,
        "mesh.status" => handle_mesh_status(rt, &catalog, &locale_pref).await,
        "mesh.peers" => handle_mesh_peers(rt, &catalog, &locale_pref).await,
        "mesh.expose" => handle_mesh_expose(rt, &catalog, &locale_pref, &req.params).await,
        "intent.connect" => handle_intent_connect(rt, &catalog, &locale_pref, &req.params).await,
        "sysproxy.status" => handle_sysproxy_status(rt, &catalog, &locale_pref).await,
        "sysproxy.apply" => handle_sysproxy_apply(rt, &catalog, &locale_pref, &req.params).await,
        "sysproxy.restore" => {
            handle_sysproxy_restore(rt, &catalog, &locale_pref, &req.params).await
        }
        "traffic.stats" => handle_traffic_stats(rt, &catalog, &locale_pref).await,
        "connections.list" => handle_connections_list(rt, &catalog, &locale_pref).await,
        "liquid.status" => handle_liquid_status(rt, &catalog, &locale_pref).await,
        "liquid.route" => handle_liquid_route(rt, &catalog, &locale_pref, &req.params).await,
        "liquid.policy" => handle_liquid_policy(rt, &catalog, &locale_pref, &req.params).await,
        "pair.create" => handle_pair_create(rt, &catalog, &locale_pref, &req.params).await,
        "pair.inspect" => handle_pair_inspect(rt, &catalog, &locale_pref, &req.params).await,
        "rules.list" => handle_rules_list(rt, &catalog, &locale_pref).await,
        "rules.set" => handle_rules_set(rt, &catalog, &locale_pref, &req.params).await,
        "rules.test" => handle_rules_test(rt, &catalog, &locale_pref, &req.params).await,
        "network.recover" | "heal.network_changed" => {
            handle_network_recover(rt, &catalog, &locale_pref, &req.params).await
        }
        "dns.resolve" => handle_dns_resolve(rt, &catalog, &locale_pref, &req.params).await,
        "dns.stats" => handle_dns_stats(rt, &catalog, &locale_pref, &req.params).await,
        "privacy.posture" => handle_privacy_posture(rt, &catalog, &locale_pref, &req.params).await,
        "wifi.guard" | "network.wifi_status" => {
            handle_wifi_guard(rt, &catalog, &locale_pref, &req.params).await
        }
        "transfer.offer" => handle_transfer_offer(rt, &catalog, &locale_pref, &req.params).await,
        "transfer.resume" => handle_transfer_resume(rt, &catalog, &locale_pref, &req.params).await,
        "transfer.web_share" => {
            handle_transfer_web_share(rt, &catalog, &locale_pref, &req.params).await
        }
        "transfer.status" => handle_transfer_status(rt, &catalog, &locale_pref, &req.params).await,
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
            | "nodes.remove"
            | "sub.fetch"
            | "sub.refresh"
            | "intent.connect"
            | "rules.set"
            | "wifi.guard"
            | "network.wifi_status"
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
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "tx.confirm", err),
    };
    match cp
        .confirm_transaction_with_context(&actor, tx_id, &ctx)
        .await
    {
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
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "rollback", err),
    };
    let snap_id = p.get("snapshot_id").and_then(Value::as_str);
    let reason = p
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("rollback");
    match cp
        .rollback_with_context(&actor, snap_id, reason, &ctx)
        .await
    {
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
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let human_id = p.get("actor_id").and_then(Value::as_str).unwrap_or("owner");
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "human.preempt", err),
    };
    let reason = p
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("human preempt");
    match rt
        .cp
        .human_preempt_with_context(human_id, reason, &ctx)
        .await
    {
        Ok((state_version, count)) => {
            let liquid_pins = rt.mesh.write().await.liquid.preempt_ai_pins();
            ok_env(
                catalog,
                locale_pref,
                "human.preempt",
                json!({
                    "state_version": state_version,
                    "preempted": count,
                    "preempted_liquid_pins": liquid_pins,
                }),
                MessageKey::AuditHumanPreemption,
                params(&[("count", &(count + liquid_pins).to_string())]),
            )
        }
        Err(err) => err_env(catalog, locale_pref, "human.preempt", err),
    }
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
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "preferences.set", err),
    };
    let reason = p
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or("update preferences");
    match cp
        .set_preferences_with_context(&actor, theme, locale, reason, &ctx)
        .await
    {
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
