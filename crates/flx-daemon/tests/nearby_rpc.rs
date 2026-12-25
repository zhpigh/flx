//! Real DaemonRuntime JSON-RPC integration tests for `mesh.nearby_discover` & `mesh.sas_code`.

use std::time::Duration;

use flx_core::{ControlPlane, Profile};
use flx_daemon::{DaemonRuntime, RpcRequest, dispatch_rpc_with_runtime};
use flx_i18n::ResponseCode;
use serde_json::{Value, json};

async fn call(rt: &DaemonRuntime, method: &str, params: Value) -> flx_i18n::ResponseEnvelope {
    let req = RpcRequest {
        jsonrpc: "2.0".to_string(),
        id: json!(1),
        method: method.to_string(),
        params,
        token: None,
        locale: Some("en".to_string()),
    };
    dispatch_rpc_with_runtime(rt, &req).await
}

#[tokio::test]
async fn dual_daemon_nearby_discover_and_symmetric_sas_with_trust_transition() {
    let rt_a = DaemonRuntime::new(ControlPlane::new(
        Profile::default(),
        Duration::from_secs(5),
    ));
    let rt_b = DaemonRuntime::new(ControlPlane::new(
        Profile::default(),
        Duration::from_secs(5),
    ));

    // Set distinct device names
    let _ = call(
        &rt_a,
        "mesh.device_update",
        json!({ "actor_kind": "human", "id": "self", "name": "MacBook Pro" }),
    )
    .await;
    let _ = call(
        &rt_b,
        "mesh.device_update",
        json!({ "actor_kind": "human", "id": "self", "name": "Windows Workstation" }),
    )
    .await;

    // Bind both daemons to ephemeral localhost UDP ports
    let boot_a = call(
        &rt_a,
        "mesh.nearby_discover",
        json!({ "bind_addr": "127.0.0.1:0", "scan_ms": 30 }),
    )
    .await;
    assert_eq!(boot_a.code, ResponseCode::Ok);
    let addr_a = boot_a.facts["listen_addr"].as_str().unwrap().to_string();
    let pub_a = boot_a.facts["local_pubkey_hex"]
        .as_str()
        .unwrap()
        .to_string();

    let boot_b = call(
        &rt_b,
        "mesh.nearby_discover",
        json!({ "bind_addr": "127.0.0.1:0", "scan_ms": 30 }),
    )
    .await;
    assert_eq!(boot_b.code, ResponseCode::Ok);
    let addr_b = boot_b.facts["listen_addr"].as_str().unwrap().to_string();
    let pub_b = boot_b.facts["local_pubkey_hex"]
        .as_str()
        .unwrap()
        .to_string();

    // Active discovery: A discovers B
    let disc_a = call(
        &rt_a,
        "mesh.nearby_discover",
        json!({ "targets": [addr_b], "scan_ms": 120 }),
    )
    .await;
    assert_eq!(disc_a.code, ResponseCode::Ok);
    let devs_a = disc_a.facts["devices"].as_array().unwrap();
    assert_eq!(devs_a.len(), 1);
    assert_eq!(devs_a[0]["device_name"], json!("Windows Workstation"));
    assert_eq!(devs_a[0]["trusted"], json!(false));
    let sas_from_a = devs_a[0]["sas_code"].as_str().unwrap().to_string();

    // B computes SAS via `mesh.sas_code` and discovers A
    let sas_b = call(&rt_b, "mesh.sas_code", json!({ "peer_pubkey_hex": pub_a })).await;
    assert_eq!(sas_b.code, ResponseCode::Ok);
    assert_eq!(sas_b.facts["sas_code"].as_str().unwrap(), sas_from_a);
    assert_eq!(sas_b.facts["confirmation_state"], json!("awaiting_confirm"));

    // Pair B into A -> pending has matching SAS -> approve -> nearby_discover reports trusted: true
    let pair_a = call(&rt_a, "pair.create", json!({ "actor_kind": "human" })).await;
    let short_code = pair_a.facts["short_code"].as_str().unwrap().to_string();
    let req_b = call(
        &rt_a,
        "pair.request",
        json!({
            "code": short_code,
            "peer_pubkey_hex": pub_b,
            "device_name": "Windows Workstation"
        }),
    )
    .await;
    assert_eq!(req_b.code, ResponseCode::Ok);
    assert_eq!(req_b.facts["sas_code"].as_str().unwrap(), sas_from_a);
    assert_eq!(req_b.facts["confirmation_state"], json!("pending_approval"));

    let req_id = req_b.facts["request"]["request_id"]
        .as_str()
        .unwrap()
        .to_string();
    let pending = call(&rt_a, "pair.pending", json!({ "actor_kind": "human" })).await;
    assert_eq!(
        pending.facts["pending"][0]["sas_code"].as_str().unwrap(),
        sas_from_a
    );

    let approved = call(
        &rt_a,
        "pair.approve",
        json!({ "actor_kind": "human", "request_id": req_id, "is_own_device": true }),
    )
    .await;
    assert_eq!(approved.code, ResponseCode::Ok);

    let disc_a2 = call(
        &rt_a,
        "mesh.nearby_discover",
        json!({ "targets": [addr_a], "scan_ms": 30 }),
    )
    .await;
    assert_eq!(disc_a2.facts["devices"][0]["trusted"], json!(true));

    let sas_a_after = call(&rt_a, "mesh.sas_code", json!({ "peer_pubkey_hex": pub_b })).await;
    assert_eq!(sas_a_after.facts["peer_trusted"], json!(true));
    assert_eq!(sas_a_after.facts["confirmation_state"], json!("trusted"));

    if let Some(svc) = rt_a.nearby.lock().await.take() {
        svc.shutdown().await;
    }
    if let Some(svc) = rt_b.nearby.lock().await.take() {
        svc.shutdown().await;
    }
}
