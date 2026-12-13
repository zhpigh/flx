use std::time::Duration;

use flx_capture::{InterfaceKind, NetworkContext};
use flx_core::{Actor, GuardrailError, OutboundProtocol};
use flx_i18n::{LocaleCatalog, MessageKey, ResponseEnvelope, params};
use flx_proto::{probe_tcp_and_record, protocol_capabilities};
use serde_json::{Value, json};

use crate::handlers::{err_env, ok_env};
use crate::runtime::DaemonRuntime;

pub(crate) async fn handle_protocols_list(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
) -> ResponseEnvelope {
    let st = rt.cp.status().await;
    let caps = protocol_capabilities();
    ok_env(
        catalog,
        locale_pref,
        "protocols.list",
        json!({
            "state_version": st.state_version,
            "protocols": caps.protocols,
            "transports": caps.transports,
            "dns_protocols": caps.dns_protocols,
            "features": caps.features,
        }),
        MessageKey::StatusConnected,
        params(&[("version", &st.state_version.to_string())]),
    )
}

pub(crate) async fn handle_ewma_status(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
) -> ResponseEnvelope {
    let st = rt.cp.status().await;
    let snap = rt.ewma.read().await.snapshot();
    ok_env(
        catalog,
        locale_pref,
        "ewma.status",
        json!({
            "state_version": st.state_version,
            "active_node": snap.active_node,
            "switch_count": snap.switch_count,
            "nodes": snap.nodes,
        }),
        MessageKey::StatusConnected,
        params(&[("version", &st.state_version.to_string())]),
    )
}

pub(crate) async fn handle_ewma_probe(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let timeout_ms = p.get("timeout_ms").and_then(Value::as_u64).unwrap_or(1500);
    let probe_timeout = Duration::from_millis(timeout_ms);

    let mut targets: Vec<(String, String, u16)> = Vec::new();
    if let Some(arr) = p.get("targets").and_then(Value::as_array) {
        for item in arr {
            if let (Some(name), Some(host), Some(port)) = (
                item.get("name").and_then(Value::as_str),
                item.get("host").and_then(Value::as_str),
                item.get("port")
                    .and_then(Value::as_u64)
                    .and_then(|v| u16::try_from(v).ok()),
            ) {
                targets.push((name.to_string(), host.to_string(), port));
            }
        }
    } else {
        for node in rt.cp.list_nodes().await {
            if !matches!(
                node.protocol,
                OutboundProtocol::Direct | OutboundProtocol::Reject
            ) && !node.server.is_empty()
                && node.port > 0
            {
                targets.push((node.name, node.server, node.port));
            }
        }
    }

    let mut guard = rt.ewma.write().await;
    for (name, host, port) in targets {
        let _ = probe_tcp_and_record(&mut guard, &name, &host, port, probe_timeout).await;
    }
    let snap = guard.snapshot();
    drop(guard);

    let st = rt.cp.status().await;
    ok_env(
        catalog,
        locale_pref,
        "ewma.probe",
        json!({
            "state_version": st.state_version,
            "active_node": snap.active_node,
            "switch_count": snap.switch_count,
            "nodes": snap.nodes,
        }),
        MessageKey::StatusConnected,
        params(&[("version", &st.state_version.to_string())]),
    )
}

pub(crate) async fn handle_inbound_status(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
) -> ResponseEnvelope {
    let st = rt.cp.status().await;
    let facts = match rt.mixed_status().await {
        Some(ms) => json!({
            "state_version": st.state_version,
            "active": true,
            "listen_addr": ms.listen_addr,
            "active_connections": ms.active_connections,
            "connections": ms.connections,
            "last_invalidation": ms.last_invalidation,
        }),
        None => json!({
            "state_version": st.state_version,
            "active": false,
            "listen_addr": Value::Null,
            "active_connections": 0,
            "connections": [],
        }),
    };
    ok_env(
        catalog,
        locale_pref,
        "inbound.status",
        facts,
        MessageKey::StatusConnected,
        params(&[("version", &st.state_version.to_string())]),
    )
}

pub(crate) async fn handle_killswitch_status(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
) -> ResponseEnvelope {
    let st = rt.cp.status().await;
    let ks = rt.kill_switch.status();
    ok_env(
        catalog,
        locale_pref,
        "killswitch.status",
        json!({
            "state_version": st.state_version,
            "kill_switch": ks,
        }),
        MessageKey::StatusConnected,
        params(&[("version", &st.state_version.to_string())]),
    )
}

pub(crate) async fn handle_killswitch_set(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    if let Some(armed) = p.get("armed").and_then(Value::as_bool) {
        rt.kill_switch.set_armed(armed);
    }
    if let Some(healthy) = p.get("tunnel_healthy").and_then(Value::as_bool) {
        rt.kill_switch.set_tunnel_healthy(healthy);
    }
    handle_killswitch_status(rt, catalog, locale_pref).await
}

pub(crate) async fn handle_scene_status(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
) -> ResponseEnvelope {
    let st = rt.cp.status().await;
    let scene = rt.scene.read().await.status();
    ok_env(
        catalog,
        locale_pref,
        "scene.status",
        json!({
            "state_version": st.state_version,
            "scene": scene,
        }),
        MessageKey::StatusConnected,
        params(&[("version", &st.state_version.to_string())]),
    )
}

pub(crate) async fn handle_scene_evaluate(
    rt: &DaemonRuntime,
    catalog: &LocaleCatalog,
    locale_pref: &str,
    p: &Value,
) -> ResponseEnvelope {
    let ssid = p.get("ssid").and_then(Value::as_str).map(String::from);
    let iface = p
        .get("interface")
        .and_then(Value::as_str)
        .map(InterfaceKind::parse)
        .unwrap_or(InterfaceKind::Wifi);
    let apply = p.get("apply").and_then(Value::as_bool).unwrap_or(true);

    let ctx = NetworkContext {
        ssid,
        interface: iface,
        gateway_ip: None,
    };
    let transition = rt.scene.write().await.evaluate(ctx);
    if apply && transition.changed {
        let actor = Actor::Human("scene_auto".to_string());
        if let Err(err) = rt
            .cp
            .propose_mode_switch(&actor, transition.target_mode, "scene auto-switch")
            .await
        {
            return err_env(catalog, locale_pref, "scene.evaluate", err);
        }
        let _ = rt.reconcile_mixed_routing().await;
    }

    let st = rt.cp.status().await;
    let scene = rt.scene.read().await.status();
    if st.state_version == 0 {
        return err_env(
            catalog,
            locale_pref,
            "scene.evaluate",
            GuardrailError::invalid_argument("scene", "invalid state"),
        );
    }
    ok_env(
        catalog,
        locale_pref,
        "scene.evaluate",
        json!({
            "state_version": st.state_version,
            "transition": transition,
            "scene": scene,
        }),
        MessageKey::StatusConnected,
        params(&[("version", &st.state_version.to_string())]),
    )
}
