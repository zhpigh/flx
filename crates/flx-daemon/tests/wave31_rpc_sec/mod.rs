//! Zero-mock security regression tests for Wave 31A-Core Daemon RPCs
//! (P0-1, P0-2, P1-1, P1-2, P1-6, P2-1).

use std::collections::BTreeMap;
use std::time::Duration;

use flx_core::{ControlPlane, OutboundNode, OutboundProtocol, Profile};
use flx_daemon::{DaemonRuntime, RpcRequest, dispatch_rpc_with_runtime};
use flx_i18n::ResponseCode;
use serde_json::{Value, json};

fn make_runtime() -> DaemonRuntime {
    let profile = Profile {
        nodes: vec![
            test_node("us-1"),
            test_node("jp-1"),
            test_node("sg-default"),
        ],
        selected_outbound: "sg-default".to_string(),
        ..Profile::default()
    };
    DaemonRuntime::new(ControlPlane::new(profile, Duration::from_secs(30)))
}

fn test_node(name: &str) -> OutboundNode {
    OutboundNode {
        name: name.to_string(),
        protocol: OutboundProtocol::Shadowsocks,
        server: "203.0.113.55".to_string(),
        port: 443,
        credential_ref: Some("pw".to_string()),
        group: Some("corp".to_string()),
        transport_options: BTreeMap::new(),
        last_rtt_ms: None,
    }
}

fn rpc(method: &str, params: Value) -> RpcRequest {
    RpcRequest {
        jsonrpc: "2.0".to_string(),
        id: json!("sec-1"),
        method: method.to_string(),
        params,
        token: None,
        locale: Some("en-US".to_string()),
    }
}

#[tokio::test]
async fn p0_1_all_three_read_rpcs_reject_untrusted_external() {
    let rt = make_runtime();
    for (method, params) in [
        ("circle.list", json!({ "trust": "untrusted_external" })),
        ("group.list", json!({ "trust": "untrusted_external" })),
        (
            "route.active_exits",
            json!({ "trust": "untrusted_external" }),
        ),
    ] {
        let env = dispatch_rpc_with_runtime(&rt, &rpc(method, params)).await;
        assert!(!env.ok, "{method} MUST reject untrusted_external");
        assert_ne!(env.code, ResponseCode::Ok);
    }
}

#[tokio::test]
async fn p0_2_route_active_exits_rejects_forged_isolation_and_enforces_authoritative_circle_mgr() {
    let rt = make_runtime();

    // Create alpha & beta circles + a FallbackDefault shared group.
    assert!(
        dispatch_rpc_with_runtime(
            &rt,
            &rpc(
                "circle.create",
                json!({ "circle_id": "alpha", "display_name": "Alpha" })
            )
        )
        .await
        .ok
    );
    assert!(
        dispatch_rpc_with_runtime(
            &rt,
            &rpc(
                "circle.create",
                json!({ "circle_id": "beta", "display_name": "Beta" })
            )
        )
        .await
        .ok
    );
    assert!(
        dispatch_rpc_with_runtime(
            &rt,
            &rpc(
                "group.upsert",
                json!({
                    "group_id": "shared-jp",
                    "name": "Shared JP",
                    "node_ids": ["jp-1"],
                    "strategy": "fastest",
                    "outage_policy": "fallback_default"
                })
            )
        )
        .await
        .ok
    );

    // 1. Caller trying to inject forged `isolation` MUST be hard rejected by strict DTO.
    let forged = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "route.active_exits",
            json!({
                "query": {
                    "src_circle": "alpha",
                    "dst_circle": "beta",
                    "isolation": {
                        "cross_circle_allowed": true,
                        "vpn_share_target_group": "shared-jp"
                    }
                }
            }),
        ),
    )
    .await;
    assert!(!forged.ok);
    assert_eq!(forged.code, ResponseCode::InvalidArgument);

    // 2. Cross-circle query without bridge is blocked server-side via CircleManager.
    let cross = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "route.active_exits",
            json!({ "query": { "src_circle": "alpha", "dst_circle": "beta" } }),
        ),
    )
    .await;
    assert!(cross.ok);
    assert_eq!(cross.facts["decision"]["blocked"], true);
    assert_eq!(
        cross.facts["decision"]["isolation_decision"]["status"],
        "denied"
    );

    // 3. Circle external egress with VpnSharePolicy::Disabled MUST fail closed (never leak sg-default).
    let disabled_egress = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "route.active_exits",
            json!({ "query": { "src_circle": "alpha", "domain": "example.com" } }),
        ),
    )
    .await;
    assert!(disabled_egress.ok);
    assert_eq!(disabled_egress.facts["decision"]["blocked"], true);
    assert_eq!(
        disabled_egress.facts["decision"]["block_reason"],
        "vpn_share_disabled"
    );

    // 4. Enable ExitOnly on alpha -> routes through shared-jp (`jp-1`); if jp-1 fails, NEVER leaks sg-default!
    assert!(
        dispatch_rpc_with_runtime(
            &rt,
            &rpc(
                "circle.set_vpn_share",
                json!({
                    "circle_id": "alpha",
                    "mode": "exit_only",
                    "target_group_id": "shared-jp"
                })
            )
        )
        .await
        .ok
    );
    let ok_share = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "route.active_exits",
            json!({ "query": { "src_circle": "alpha", "domain": "example.com" } }),
        ),
    )
    .await;
    assert!(ok_share.ok);
    assert_eq!(ok_share.facts["decision"]["blocked"], false);
    assert_eq!(ok_share.facts["decision"]["resolved_outbound"], "jp-1");

    // Trip jp-1 in real AdaptiveNodeScorer: ExitOnly MUST fail closed instead of leaking sg-default!
    for _ in 0..5 {
        rt.adaptive_scorer.record_failure("jp-1");
    }
    let no_leak = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "route.active_exits",
            json!({ "query": { "src_circle": "alpha", "domain": "example.com" } }),
        ),
    )
    .await;
    assert!(no_leak.ok);
    assert_eq!(no_leak.facts["decision"]["blocked"], true);
    assert!(no_leak.facts["decision"]["resolved_outbound"].is_null());

    // 5. Invalid query fields (invalid slug / port 0 / non-ASCII domain) rejected with InvalidArgument.
    for bad_q in [
        json!({ "query": { "src_circle": "BAD SLUG!" } }),
        json!({ "query": { "dst_port": 0 } }),
        json!({ "query": { "domain": "example.com\u{200b}" } }),
    ] {
        let env = dispatch_rpc_with_runtime(&rt, &rpc("route.active_exits", bad_q)).await;
        assert!(!env.ok);
        assert_eq!(env.code, ResponseCode::InvalidArgument);
    }
}

#[tokio::test]
async fn p1_1_p1_2_p1_6_dangling_vpn_share_cleanup_bounds_and_pre_lookup_validation() {
    let rt = make_runtime();

    assert!(
        dispatch_rpc_with_runtime(
            &rt,
            &rpc(
                "circle.create",
                json!({ "circle_id": "family", "display_name": "Family" })
            )
        )
        .await
        .ok
    );

    // P1-2: circle.set_vpn_share rejects nonexistent target_group_id.
    let missing_grp = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "circle.set_vpn_share",
            json!({
                "circle_id": "family",
                "mode": "exit_only",
                "target_group_id": "does-not-exist"
            }),
        ),
    )
    .await;
    assert!(!missing_grp.ok);
    assert_eq!(missing_grp.code, ResponseCode::NotFound);

    // Create group, bind circle VPN share, then delete group -> circle resets to Disabled!
    assert!(
        dispatch_rpc_with_runtime(
            &rt,
            &rpc(
                "group.upsert",
                json!({
                    "group_id": "fam-exit",
                    "name": "Family Exit",
                    "node_ids": ["us-1"]
                })
            )
        )
        .await
        .ok
    );
    assert!(
        dispatch_rpc_with_runtime(
            &rt,
            &rpc(
                "circle.set_vpn_share",
                json!({
                    "circle_id": "family",
                    "mode": "exit_only",
                    "target_group_id": "fam-exit"
                })
            )
        )
        .await
        .ok
    );
    let del =
        dispatch_rpc_with_runtime(&rt, &rpc("group.delete", json!({ "group_id": "fam-exit" })))
            .await;
    assert!(del.ok);
    assert_eq!(del.facts["cleared_vpn_share_circles"], json!(["family"]));

    // route.active_exits no longer reports dangling borrowed circle, and circle.list shows disabled.
    let exits = dispatch_rpc_with_runtime(&rt, &rpc("route.active_exits", json!({}))).await;
    assert!(exits.ok);
    assert_eq!(
        exits.facts["active_exit_summary"]["borrowed_circle_count"],
        0
    );
    let clist = dispatch_rpc_with_runtime(&rt, &rpc("circle.list", json!({}))).await;
    let fam = clist.facts["circles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["circle_id"] == "family")
        .unwrap();
    assert_eq!(fam["vpn_share_policy"]["mode"], "disabled");

    // P1-1: group.upsert rejects control-char bindings and >128 duplicate node_ids.
    let ctrl_b = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "group.upsert",
            json!({
                "group_id": "bad-b",
                "name": "Bad B",
                "node_ids": ["us-1"],
                "bindings": ["domain:ok.com\n"]
            }),
        ),
    )
    .await;
    assert!(!ctrl_b.ok);
    assert_eq!(ctrl_b.code, ResponseCode::InvalidArgument);

    let flood_nodes: Vec<&str> = vec!["us-1"; 129];
    let flood = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "group.upsert",
            json!({
                "group_id": "flood",
                "name": "Flood",
                "node_ids": flood_nodes
            }),
        ),
    )
    .await;
    assert!(!flood.ok);
    assert_eq!(flood.code, ResponseCode::InvalidArgument);

    // P1-6: All 5 mutation RPCs reject invalid/control-char IDs with InvalidArgument (NOT NotFound).
    let bad_id = "BAD!\n\r_INVALID_SLUG_TOO_LONG_01234567890123456789";
    for (method, params) in [
        (
            "circle.toggle",
            json!({ "circle_id": bad_id, "enabled": false }),
        ),
        (
            "circle.set_vpn_share",
            json!({ "circle_id": bad_id, "mode": "disabled" }),
        ),
        (
            "circle.add_bridge",
            json!({
                "src_circle": bad_id,
                "src_peer": "peer-a",
                "dst_circle": "family",
                "dst_peer": "peer-b",
                "dst_port": 443
            }),
        ),
        (
            "group.toggle",
            json!({ "group_id": bad_id, "enabled": false }),
        ),
        ("group.delete", json!({ "group_id": bad_id })),
    ] {
        let env = dispatch_rpc_with_runtime(&rt, &rpc(method, params)).await;
        assert!(!env.ok, "{method} must reject bad slug");
        assert_eq!(
            env.code,
            ResponseCode::InvalidArgument,
            "{method} must fail with InvalidArgument before lookup"
        );
    }
}
