use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

use flx_core::cjson as json;
use flx_core::{ControlPlane, GuardrailError};
use flx_i18n::{EnvelopeInput, LocaleCatalog, MessageKey, ResponseCode, ResponseEnvelope, params};
use serde_json::Value;

use crate::handlers_intent::handle_intent_connect;
use crate::handlers_mode::handle_mode_set;
use crate::handlers_ops::{
    handle_diagnose, handle_isolated_proxy_create, handle_isolated_proxy_revoke, handle_lease_add,
    handle_lease_revoke, handle_node_select, handle_nodes_import, parse_plane_context,
};
use crate::handlers_pair::{handle_pair_create, handle_pair_inspect};
use crate::handlers_sub::{handle_sub_fetch, handle_sub_list, handle_sub_refresh};
use crate::handlers_sub_remove::handle_sub_remove;
use crate::handlers_transfer::{
    handle_transfer_offer, handle_transfer_resume, handle_transfer_status,
};
pub(crate) use crate::handlers_util::{
    err_env, handle_audit_list, handle_isolated_proxy_list, handle_lease_list, handle_nodes_list,
    ok_env, outcome_to_envelope, parse_actor,
};
use crate::handlers_wave2::{
    handle_ewma_probe, handle_ewma_status, handle_inbound_status, handle_killswitch_set,
    handle_killswitch_status, handle_protocols_list, handle_scene_evaluate, handle_scene_status,
};
use crate::handlers_wave5::{
    handle_heal_run, handle_heal_status, handle_mesh_expose, handle_mesh_peers, handle_mesh_status,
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
use crate::handlers_wave18_fw_geo::try_route_wave18_rpc;
use crate::handlers_web_share::handle_transfer_web_share;
use crate::handlers_wifi_guard::handle_wifi_guard;
use crate::protocol::RpcRequest;
use crate::runtime::DaemonRuntime;

/// Dispatch a verified JSON-RPC 2.0 request to a standalone `ControlPlane`.
pub fn dispatch_rpc<'a>(
    cp: &'a ControlPlane,
    req: &'a RpcRequest,
) -> Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>> {
    Box::pin(async move {
        let rt = DaemonRuntime::new(cp.clone());
        dispatch_rpc_with_runtime_inner(&rt, req).await
    })
}

/// Dispatch a verified JSON-RPC 2.0 request against a live `DaemonRuntime`.
/// Returns a boxed future so downstream crates (`flx-cli`, `flx-ffi`) share a single
/// monomorphized dispatcher instead of duplicating the entire RPC state machine.
pub fn dispatch_rpc_with_runtime<'a>(
    rt: &'a DaemonRuntime,
    req: &'a RpcRequest,
) -> Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>> {
    Box::pin(dispatch_rpc_with_runtime_inner(rt, req))
}

type BoxRpcFuture<'a> = Pin<Box<dyn Future<Output = ResponseEnvelope> + Send + 'a>>;

#[inline(never)]
async fn dispatch_rpc_with_runtime_inner(rt: &DaemonRuntime, req: &RpcRequest) -> ResponseEnvelope {
    let status_snapshot = rt.cp.status().await;
    let locale_pref = req
        .locale
        .as_deref()
        .unwrap_or(&status_snapshot.locale)
        .to_string();
    let catalog = rt.cp.catalog().await;

    let response = route_rpc(
        rt,
        &catalog,
        &locale_pref,
        status_snapshot.state_version,
        req,
    )
    .await;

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
            | "sub.schedule_tick"
            | "health.evaluate_failover"
            | "sub.remove"
            | "intent.connect"
            | "rules.set"
            | "wifi.guard"
            | "network.wifi_status"
    ) {
        let _ = rt.reconcile_mixed_routing().await;
    }

    response
}

fn route_rpc<'a>(
    rt: &'a DaemonRuntime,
    catalog: &'a LocaleCatalog,
    locale_pref: &'a str,
    state_version: u64,
    req: &'a RpcRequest,
) -> BoxRpcFuture<'a> {
    let cp = &rt.cp;
    let p = &req.params;
    match req.method.as_str() {
        "status" => Box::pin(handle_status(rt, catalog, locale_pref)),
        "nodes.list" => Box::pin(handle_nodes_list(rt, catalog, locale_pref, state_version)),
        "nodes.import" => Box::pin(handle_nodes_import(cp, catalog, locale_pref, p)),
        "nodes.remove" => Box::pin(handle_nodes_remove(rt, catalog, locale_pref, p)),
        "nodes.test_latency" => Box::pin(handle_nodes_test_latency(rt, catalog, locale_pref, p)),
        "sub.fetch" => Box::pin(handle_sub_fetch(rt, catalog, locale_pref, p)),
        "sub.list" => Box::pin(handle_sub_list(rt, catalog, locale_pref, p)),
        "sub.refresh" => Box::pin(handle_sub_refresh(rt, catalog, locale_pref, p)),
        "sub.remove" => Box::pin(handle_sub_remove(rt, catalog, locale_pref, p)),
        "diagnose" => Box::pin(handle_diagnose(cp, catalog, locale_pref, p)),
        "mode.set" => Box::pin(handle_mode_set(rt, catalog, locale_pref, p)),
        "node.select" => Box::pin(handle_node_select(cp, catalog, locale_pref, p)),
        "tx.confirm" => Box::pin(handle_tx_confirm(cp, catalog, locale_pref, p)),
        "rollback" => Box::pin(handle_rollback(cp, catalog, locale_pref, p)),
        "lease.add" => Box::pin(handle_lease_add(cp, catalog, locale_pref, p)),
        "lease.list" => Box::pin(handle_lease_list(cp, catalog, locale_pref, state_version)),
        "lease.revoke" => Box::pin(handle_lease_revoke(cp, catalog, locale_pref, p)),
        "human.preempt" => Box::pin(handle_human_preempt(rt, catalog, locale_pref, p)),
        "isolated_proxy.create" => {
            Box::pin(handle_isolated_proxy_create(cp, catalog, locale_pref, p))
        }
        "isolated_proxy.list" => Box::pin(handle_isolated_proxy_list(
            cp,
            catalog,
            locale_pref,
            state_version,
        )),
        "isolated_proxy.revoke" => {
            Box::pin(handle_isolated_proxy_revoke(cp, catalog, locale_pref, p))
        }
        "preferences.set" => Box::pin(handle_preferences_set(cp, catalog, locale_pref, p)),
        "audit.list" => Box::pin(handle_audit_list(cp, catalog, locale_pref, state_version)),
        "protocols.list" => Box::pin(handle_protocols_list(rt, catalog, locale_pref)),
        "ewma.status" => Box::pin(handle_ewma_status(rt, catalog, locale_pref)),
        "ewma.probe" => Box::pin(handle_ewma_probe(rt, catalog, locale_pref, p)),
        "inbound.status" => Box::pin(handle_inbound_status(rt, catalog, locale_pref)),
        "killswitch.status" => Box::pin(handle_killswitch_status(rt, catalog, locale_pref)),
        "killswitch.set" => Box::pin(handle_killswitch_set(rt, catalog, locale_pref, p)),
        "scene.status" => Box::pin(handle_scene_status(rt, catalog, locale_pref)),
        "scene.evaluate" => Box::pin(handle_scene_evaluate(rt, catalog, locale_pref, p)),
        "heal.run" => Box::pin(handle_heal_run(rt, catalog, locale_pref, p)),
        "heal.status" => Box::pin(handle_heal_status(rt, catalog, locale_pref, p)),
        "mesh.status" => Box::pin(handle_mesh_status(rt, catalog, locale_pref)),
        "mesh.peers" => Box::pin(handle_mesh_peers(rt, catalog, locale_pref)),
        "mesh.expose" => Box::pin(handle_mesh_expose(rt, catalog, locale_pref, p)),
        "intent.connect" => Box::pin(handle_intent_connect(rt, catalog, locale_pref, p)),
        "sysproxy.status" => Box::pin(handle_sysproxy_status(rt, catalog, locale_pref)),
        "sysproxy.apply" => Box::pin(handle_sysproxy_apply(rt, catalog, locale_pref, p)),
        "sysproxy.restore" => Box::pin(handle_sysproxy_restore(rt, catalog, locale_pref, p)),
        "traffic.stats" => Box::pin(handle_traffic_stats(rt, catalog, locale_pref)),
        "connections.list" => Box::pin(handle_connections_list(rt, catalog, locale_pref)),
        "liquid.status" => Box::pin(handle_liquid_status(rt, catalog, locale_pref)),
        "liquid.route" => Box::pin(handle_liquid_route(rt, catalog, locale_pref, p)),
        "liquid.policy" => Box::pin(handle_liquid_policy(rt, catalog, locale_pref, p)),
        "pair.create" => Box::pin(handle_pair_create(rt, catalog, locale_pref, p)),
        "pair.inspect" => Box::pin(handle_pair_inspect(rt, catalog, locale_pref, p)),
        "rules.list" => Box::pin(handle_rules_list(rt, catalog, locale_pref)),
        "rules.set" => Box::pin(handle_rules_set(rt, catalog, locale_pref, p)),
        "rules.test" => Box::pin(handle_rules_test(rt, catalog, locale_pref, p)),
        "network.recover" | "heal.network_changed" => {
            Box::pin(handle_network_recover(rt, catalog, locale_pref, p))
        }
        "dns.resolve" => Box::pin(handle_dns_resolve(rt, catalog, locale_pref, p)),
        "dns.stats" => Box::pin(handle_dns_stats(rt, catalog, locale_pref, p)),
        "privacy.posture" => Box::pin(handle_privacy_posture(rt, catalog, locale_pref, p)),
        "wifi.guard" | "network.wifi_status" => {
            Box::pin(handle_wifi_guard(rt, catalog, locale_pref, p))
        }
        "transfer.offer" => Box::pin(handle_transfer_offer(rt, catalog, locale_pref, p)),
        "transfer.resume" => Box::pin(handle_transfer_resume(rt, catalog, locale_pref, p)),
        "transfer.web_share" => Box::pin(handle_transfer_web_share(rt, catalog, locale_pref, p)),
        "transfer.status" => Box::pin(handle_transfer_status(rt, catalog, locale_pref, p)),
        other => {
            if let Some(fut) = try_route_wave18_rpc(rt, catalog, locale_pref, other, p) {
                return fut;
            }
            let env = err_env(
                catalog,
                locale_pref,
                "rpc.dispatch",
                GuardrailError::not_found(other),
            );
            Box::pin(async move { env })
        }
    }
}

async fn handle_tx_confirm(
    cp: &ControlPlane,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "tx.confirm", err),
    };
    if ctx.trust.is_untrusted() {
        let err = cp
            .reject_untrusted_action(
                &actor,
                "tx.confirm",
                "confirm pending transaction",
                "untrusted_external cannot confirm 2PC transaction",
                &ctx,
            )
            .await;
        return err_env(catalog, locale_pref, "tx.confirm", err);
    }
    let Some(tx_id) = crate::handlers_util::param_str(p, "tx_id")
        .filter(|s| flx_core::is_valid_identifier_slug(s))
    else {
        return crate::handlers_util::invalid_arg_env(
            catalog,
            locale_pref,
            "tx.confirm",
            "tx_id",
            "missing or invalid tx_id slug",
        );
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
    let snap_id = crate::handlers_util::param_str(p, "snapshot_id");
    let reason = crate::handlers_util::param_str(p, "reason").unwrap_or("rollback");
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
    let started = std::time::Instant::now();
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "human.preempt", err),
    };
    if ctx.trust.is_untrusted() {
        return crate::handlers_util::reject_untrusted_env(
            rt,
            catalog,
            locale_pref,
            &actor,
            ("human.preempt", "human.preempt"),
            "untrusted_external cannot preempt as Human",
            &ctx,
        )
        .await;
    }
    if !crate::handlers_sub::is_strict_human(&actor, p) {
        return err_env(
            catalog,
            locale_pref,
            "human.preempt",
            GuardrailError::unauthorized("human.preempt", "human.preempt is strictly human-only"),
        );
    }
    let human_id = crate::handlers_util::param_str(p, "actor_id").unwrap_or("owner");
    let reason = crate::handlers_util::param_str(p, "reason").unwrap_or("human preempt");
    match rt
        .cp
        .human_preempt_with_context(human_id, reason, &ctx)
        .await
    {
        Ok((state_version, count)) => {
            let liquid_pins = rt.mesh.write().await.liquid.preempt_ai_pins();
            let preemption_latency_us = started.elapsed().as_micros() as u64;
            ok_env(
                catalog,
                locale_pref,
                "human.preempt",
                json!({
                    "state_version": state_version,
                    "preempted": count,
                    "preempted_liquid_pins": liquid_pins,
                    "preemption_latency_us": preemption_latency_us,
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
    let theme = crate::handlers_util::param_str(p, "theme");
    let locale = crate::handlers_util::param_str(p, "locale");
    let actor = parse_actor(p);
    let ctx = match parse_plane_context(p) {
        Ok(c) => c,
        Err(err) => return err_env(catalog, locale_pref, "preferences.set", err),
    };
    let reason = crate::handlers_util::param_str(p, "reason").unwrap_or("update preferences");
    match cp
        .set_preferences_with_context(&actor, theme, locale, reason, &ctx)
        .await
    {
        Ok(status) => ok_env(
            catalog,
            &status.active_locale,
            "preferences.set",
            flx_core::jval(&status),
            MessageKey::AuditPreferencesUpdated,
            params(&[("theme", status.theme.as_str()), ("locale", &status.locale)]),
        ),
        Err(err) => err_env(catalog, locale_pref, "preferences.set", err),
    }
}
