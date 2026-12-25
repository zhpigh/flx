//! Real dual-daemon E2E tests for Zero-VPS Mesh RPCs:
//! `mesh.transport_status`, `mesh.zero_vps_start`, `mesh.ping`, `mesh.zero_vps_stop`.

use std::time::Duration;

use flx_core::{ControlPlane, Profile};
use flx_daemon::{DaemonRuntime, RpcRequest, dispatch_rpc_with_runtime};
use flx_i18n::ResponseCode;
use flx_mesh::LocalMqttTestBroker;
use serde_json::{Value, json};

fn rpc(method: &str, params: Value) -> RpcRequest {
    RpcRequest {
        jsonrpc: "2.0".to_string(),
        id: json!(1),
        method: method.to_string(),
        params,
        token: None,
        locale: Some("en".to_string()),
    }
}

#[tokio::test]
async fn daemon_zero_vps_mesh_ping_and_transport_status_e2e() {
    let broker = LocalMqttTestBroker::start().await.expect("start broker");
    let rt_mac = DaemonRuntime::new(ControlPlane::new(
        Profile::default(),
        Duration::from_secs(5),
    ));
    let rt_oppo = DaemonRuntime::new(ControlPlane::new(
        Profile::default(),
        Duration::from_secs(5),
    ));

    // 1. Idle transport_status reports zero_vps_mode=true and real serverless defaults
    let idle = dispatch_rpc_with_runtime(&rt_mac, &rpc("mesh.transport_status", json!({}))).await;
    assert_eq!(idle.code, ResponseCode::Ok);
    assert_eq!(idle.facts["transport"]["zero_vps_mode"], json!(true));
    assert_eq!(idle.facts["transport"]["active"], json!(false));

    // 2. Start Zero-VPS Mesh sessions on both daemons using shared circle secret
    let secret = "daemon-e2e-circle-secret-1816";
    let start_mac = dispatch_rpc_with_runtime(
        &rt_mac,
        &rpc(
            "mesh.zero_vps_start",
            json!({
                "actor_kind": "human",
                "actor_id": "test",
                "circle_secret": secret,
                "node_id": "daemon-mac",
                "virtual_ip": "100.64.88.1",
                "relay_url": broker.url(),
                "disable_stun": true,
                "enable_ipv6": false
            }),
        ),
    )
    .await;
    assert_eq!(start_mac.code, ResponseCode::Ok, "start_mac: {start_mac:?}");
    assert_eq!(start_mac.facts["transport"]["active"], json!(true));

    let start_oppo = dispatch_rpc_with_runtime(
        &rt_oppo,
        &rpc(
            "mesh.zero_vps_start",
            json!({
                "actor_kind": "human",
                "actor_id": "test",
                "circle_secret": secret,
                "node_id": "daemon-oppo",
                "virtual_ip": "100.64.88.2",
                "relay_url": broker.url(),
                "disable_stun": true,
                "enable_ipv6": false
            }),
        ),
    )
    .await;
    assert_eq!(
        start_oppo.code,
        ResponseCode::Ok,
        "start_oppo: {start_oppo:?}"
    );

    // 3. Ping OPPO virtual IP from Mac daemon (4 real ICMP Echo packets!)
    let ping = dispatch_rpc_with_runtime(
        &rt_mac,
        &rpc(
            "mesh.ping",
            json!({
                "target": "100.64.88.2",
                "count": 4,
                "timeout_ms": 2000,
                "interval_ms": 20,
                "wait_peer_ms": 3000
            }),
        ),
    )
    .await;
    assert_eq!(ping.code, ResponseCode::Ok, "mesh.ping: {ping:?}");
    assert_eq!(ping.facts["zero_vps_mode"], json!(true));
    assert_eq!(ping.facts["transmitted"], json!(4));
    assert_eq!(ping.facts["received"], json!(4));
    assert_eq!(ping.facts["packet_loss_pct"], json!(0));
    assert!(ping.facts["transport_tier"].as_str().is_some());

    // 4. Live transport_status reflects active peer + telemetry
    let live = dispatch_rpc_with_runtime(&rt_mac, &rpc("mesh.transport_status", json!({}))).await;
    assert_eq!(live.code, ResponseCode::Ok);
    assert_eq!(live.facts["transport"]["active"], json!(true));
    assert!(
        live.facts["transport"]["peers"]
            .as_array()
            .is_some_and(|arr| arr.iter().any(|p| p["node_id"] == "daemon-oppo"))
    );

    // 5. Stop sessions cleanly
    let stop_a = dispatch_rpc_with_runtime(
        &rt_mac,
        &rpc(
            "mesh.zero_vps_stop",
            json!({ "actor_kind": "human", "actor_id": "test" }),
        ),
    )
    .await;
    assert_eq!(stop_a.code, ResponseCode::Ok);
    assert_eq!(stop_a.facts["stopped"], json!(true));
    let _ = dispatch_rpc_with_runtime(
        &rt_oppo,
        &rpc(
            "mesh.zero_vps_stop",
            json!({ "actor_kind": "human", "actor_id": "test" }),
        ),
    )
    .await;
}
