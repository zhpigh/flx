use std::time::Duration;

use flx_core::{ControlPlane, Profile, RoutingMode};
use flx_daemon::{DaemonRuntime, RpcRequest, dispatch_rpc_with_runtime};
use flx_i18n::ResponseCode;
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
async fn regression_p1_2_untrusted_blocked_on_tx_confirm_revoke_and_scene() {
    let cp = ControlPlane::new(Profile::default(), Duration::from_secs(10));
    let rt = DaemonRuntime::new(cp);

    // 1. Trusted AI initiates 2PC mode switch -> APPROVAL_REQUIRED
    let propose = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "mode.set",
            json!({
                "mode": "global",
                "actor_kind": "ai",
                "actor_id": "trusted-agent",
                "reason": "test 2pc"
            }),
        ),
    )
    .await;
    assert_eq!(propose.code, ResponseCode::ApprovalRequired);
    let tx_id = propose.facts["pending_tx"]["tx_id"]
        .as_str()
        .unwrap()
        .to_string();

    // 1b. UntrustedExternal MUST be rejected on tx.confirm and leave tx pending
    let bad_confirm = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "tx.confirm",
            json!({
                "tx_id": tx_id,
                "actor_kind": "human",
                "trust": "untrusted_external"
            }),
        ),
    )
    .await;
    assert_eq!(bad_confirm.code, ResponseCode::Unauthorized);
    assert!(rt.cp.status().await.pending_tx.is_some());

    // 1c. Trusted human confirms cleanly -> OK
    let ok_confirm = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "tx.confirm",
            json!({ "tx_id": tx_id, "actor_kind": "human" }),
        ),
    )
    .await;
    assert_eq!(ok_confirm.code, ResponseCode::Ok);
    assert_eq!(rt.cp.status().await.mode, RoutingMode::Global);

    // 2. Trusted lease.add -> UntrustedExternal lease.revoke MUST be rejected and lease stays active
    let add_lease = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "lease.add",
            json!({
                "actor_kind": "ai",
                "actor_id": "trusted-agent",
                "expr": { "type": "domain_suffix", "value": "example.org" },
                "outbound": "direct",
                "ttl_secs": 120
            }),
        ),
    )
    .await;
    assert_eq!(add_lease.code, ResponseCode::Ok);
    let lease_id = add_lease.facts["lease"]["lease_id"]
        .as_str()
        .unwrap()
        .to_string();

    let bad_revoke_lease = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "lease.revoke",
            json!({
                "lease_id": lease_id,
                "actor_kind": "human",
                "trust": "untrusted_external"
            }),
        ),
    )
    .await;
    assert_eq!(bad_revoke_lease.code, ResponseCode::Unauthorized);
    assert_eq!(rt.cp.list_leases().await.len(), 1);

    // 3. Trusted isolated_proxy.create -> UntrustedExternal isolated_proxy.revoke MUST be rejected
    let add_px = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "isolated_proxy.create",
            json!({ "outbound": "direct", "ttl_secs": 120 }),
        ),
    )
    .await;
    assert_eq!(add_px.code, ResponseCode::Ok);
    let proxy_id = add_px.facts["proxy"]["proxy_id"]
        .as_str()
        .unwrap()
        .to_string();

    let bad_revoke_px = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "isolated_proxy.revoke",
            json!({
                "proxy_id": proxy_id,
                "actor_kind": "human",
                "trust": "untrusted_external"
            }),
        ),
    )
    .await;
    assert_eq!(bad_revoke_px.code, ResponseCode::Unauthorized);
    assert_eq!(rt.cp.list_isolated_proxies().await.len(), 1);

    // 4. scene.evaluate(apply=false) with UntrustedExternal MUST be rejected without mutating scene
    let scene_before = rt.scene.read().await.status();
    let bad_scene = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "scene.evaluate",
            json!({
                "ssid": "CafeFreeWiFi",
                "interface": "wifi",
                "apply": false,
                "trust": "untrusted_external"
            }),
        ),
    )
    .await;
    assert_eq!(bad_scene.code, ResponseCode::Unauthorized);
    assert_eq!(rt.scene.read().await.status(), scene_before);

    let _ = rt.cp.shutdown_isolated_proxies().await;
}

#[tokio::test]
async fn regression_p2_1_fail_closed_parse_plane_context_rejects_non_string_and_unknown() {
    let cp = ControlPlane::new(Profile::default(), Duration::from_secs(10));
    let rt = DaemonRuntime::new(cp);

    // Non-string types (number, bool, object, array) and unknown strings for `trust` MUST fail closed!
    for bad_trust in [
        json!(123),
        json!(true),
        json!({"level": "untrusted_external"}),
        json!(["untrusted_external"]),
        json!("unknown_trust_value"),
    ] {
        let r_scene = dispatch_rpc_with_runtime(
            &rt,
            &rpc(
                "scene.evaluate",
                json!({ "ssid": "HomeWiFi", "apply": false, "trust": bad_trust }),
            ),
        )
        .await;
        assert_eq!(r_scene.code, ResponseCode::InvalidArgument);

        let r_mode = dispatch_rpc_with_runtime(
            &rt,
            &rpc(
                "mode.set",
                json!({ "mode": "direct", "actor_kind": "human", "trust": bad_trust }),
            ),
        )
        .await;
        assert_eq!(r_mode.code, ResponseCode::InvalidArgument);

        let r_ks = dispatch_rpc_with_runtime(
            &rt,
            &rpc(
                "killswitch.set",
                json!({ "armed": false, "actor_kind": "human", "trust": bad_trust }),
            ),
        )
        .await;
        assert_eq!(r_ks.code, ResponseCode::InvalidArgument);
    }

    // Non-string `client_plane` and `qos_class` MUST also fail closed with InvalidArgument
    let bad_plane = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "isolated_proxy.create",
            json!({ "outbound": "direct", "ttl_secs": 60, "client_plane": 42 }),
        ),
    )
    .await;
    assert_eq!(bad_plane.code, ResponseCode::InvalidArgument);

    let bad_qos = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "isolated_proxy.create",
            json!({ "outbound": "direct", "ttl_secs": 60, "qos_class": false }),
        ),
    )
    .await;
    assert_eq!(bad_qos.code, ResponseCode::InvalidArgument);

    assert!(rt.cp.status().await.kill_switch);
    assert_eq!(rt.cp.status().await.mode, RoutingMode::Rule);
}
