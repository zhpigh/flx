mod wave31_rpc_sec;

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::{ControlPlane, OutboundNode, OutboundProtocol, Profile};
use flx_daemon::{
    DaemonConfig, DaemonRuntime, RpcRequest, dispatch_rpc_with_runtime, start_daemon,
};
use flx_i18n::ResponseCode;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

fn make_runtime_with_nodes() -> DaemonRuntime {
    let profile = Profile {
        nodes: vec![
            test_node("us-1"),
            test_node("us-2"),
            test_node("jp-1"),
            test_node("jp-2"),
            test_node("sg-default"),
        ],
        selected_outbound: "sg-default".to_string(),
        ..Profile::default()
    };
    let cp = ControlPlane::new(profile, Duration::from_secs(30));
    DaemonRuntime::new(cp)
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
        id: json!("req-1"),
        method: method.to_string(),
        params,
        token: None,
        locale: Some("en-US".to_string()),
    }
}

#[tokio::test]
async fn wave31_circle_group_and_active_exits_rpc_end_to_end() {
    let rt = make_runtime_with_nodes();

    // 1. Default circle.list contains `personal` with hard_isolated and disabled vpn share.
    let list_env = dispatch_rpc_with_runtime(&rt, &rpc("circle.list", json!({}))).await;
    assert!(list_env.ok);
    assert_eq!(list_env.code, ResponseCode::Ok);
    let circles = list_env.facts["circles"].as_array().expect("circles array");
    assert_eq!(circles.len(), 1);
    assert_eq!(circles[0]["circle_id"], "personal");
    assert_eq!(circles[0]["subnet_cidr"], "100.64.1.0/24");
    assert_eq!(circles[0]["vpn_share_policy"]["mode"], "disabled");

    // 2. Create two isolated circles (`family` and `work`).
    let fam_env = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "circle.create",
            json!({ "circle_id": "family", "display_name": "Family" }),
        ),
    )
    .await;
    assert!(fam_env.ok);
    let work_env = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "circle.create",
            json!({ "circle_id": "work", "display_name": "Work" }),
        ),
    )
    .await;
    assert!(work_env.ok);
    assert_ne!(
        fam_env.facts["circle"]["root_key_id"],
        work_env.facts["circle"]["root_key_id"]
    );
    assert_ne!(
        fam_env.facts["circle"]["subnet_cidr"],
        work_env.facts["circle"]["subnet_cidr"]
    );

    // 3. Upsert two concurrent outbound groups (`ai-line` and `jp-media`).
    let g1 = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "group.upsert",
            json!({
                "group_id": "ai-line",
                "name": "AI Line",
                "enabled": true,
                "node_ids": ["us-1", "us-2"],
                "strategy": "fastest",
                "outage_policy": "strict_hold",
                "bindings": ["pack:openai"]
            }),
        ),
    )
    .await;
    assert!(g1.ok);
    let g2 = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "group.upsert",
            json!({
                "group_id": "jp-media",
                "name": "JP Media",
                "enabled": true,
                "node_ids": ["jp-1", "jp-2"],
                "strategy": "failover",
                "outage_policy": "strict_hold",
                "bindings": ["domain:netflix.com"]
            }),
        ),
    )
    .await;
    assert!(g2.ok);

    // 4. Enable ExitOnly VPN Share on `family` targeting `jp-media` + add explicit bridge.
    let share_env = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "circle.set_vpn_share",
            json!({
                "circle_id": "family",
                "mode": "exit_only",
                "target_group_id": "jp-media"
            }),
        ),
    )
    .await;
    assert!(share_env.ok);
    assert_eq!(
        share_env.facts["circle"]["vpn_share_policy"]["mode"],
        "exit_only"
    );

    let bridge_env = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "circle.add_bridge",
            json!({
                "src_circle": "family",
                "src_peer": "peer-a",
                "dst_circle": "work",
                "dst_peer": "peer-d",
                "dst_port": 8443
            }),
        ),
    )
    .await;
    assert!(bridge_env.ok);
    assert_eq!(bridge_env.facts["bridge"]["dst_port"], 8443);

    // 5. route.active_exits reflects 2 active groups + 1 borrowed circle with zero secret leak.
    let exits = dispatch_rpc_with_runtime(&rt, &rpc("route.active_exits", json!({}))).await;
    assert!(exits.ok);
    let summary = &exits.facts["active_exit_summary"];
    assert_eq!(summary["capsule_visible"], true);
    assert_eq!(summary["active_group_count"], 2);
    assert_eq!(summary["borrowed_circle_count"], 1);
    assert_eq!(
        summary["borrowed_circles"][0]["exposes_subscription_secrets"],
        false
    );

    // 6. Toggle group off preserves nodes & bindings; toggle circle off removes it from borrowed.
    let t_grp = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "group.toggle",
            json!({ "group_id": "jp-media", "enabled": false }),
        ),
    )
    .await;
    assert!(t_grp.ok);
    assert_eq!(t_grp.facts["group"]["enabled"], false);
    assert_eq!(t_grp.facts["group"]["node_ids"], json!(["jp-1", "jp-2"]));
    assert_eq!(
        t_grp.facts["group"]["bindings"],
        json!(["domain:netflix.com"])
    );

    let t_cir = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "circle.toggle",
            json!({ "circle_id": "family", "enabled": false }),
        ),
    )
    .await;
    assert!(t_cir.ok);
    assert_eq!(t_cir.facts["circle"]["enabled"], false);

    // 7. Select ephemeral multi-select pool, list, then delete custom group.
    let pool = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "group.select_pool",
            json!({
                "node_ids": ["us-1", "jp-1"],
                "strategy": "load_balance",
                "outage_policy": "strict_hold",
                "enabled": true
            }),
        ),
    )
    .await;
    assert!(pool.ok);
    assert_eq!(pool.facts["group"]["group_id"], "ephemeral_pool");

    let del =
        dispatch_rpc_with_runtime(&rt, &rpc("group.delete", json!({ "group_id": "jp-media" })))
            .await;
    assert!(del.ok);
    assert_eq!(del.facts["deleted_group"]["group_id"], "jp-media");

    let glist = dispatch_rpc_with_runtime(&rt, &rpc("group.list", json!({}))).await;
    assert!(glist.ok);
    assert_eq!(glist.facts["groups"].as_array().unwrap().len(), 2);

    // 8. route.active_exits with live query evaluates ephemeral_pool strictly inside {us-1, jp-1}.
    let live_q = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "route.active_exits",
            json!({ "query": { "domain": "example.org", "flow_key": "f-1" } }),
        ),
    )
    .await;
    assert!(live_q.ok);
    assert_eq!(live_q.facts["decision"]["blocked"], false);
    let chosen = live_q.facts["decision"]["resolved_outbound"]
        .as_str()
        .expect("chosen outbound");
    assert!(matches!(chosen, "us-1" | "jp-1"));
}

#[tokio::test]
async fn untrusted_external_ai_actors_unknown_fields_and_dup_keys_are_hard_rejected() {
    let rt = make_runtime_with_nodes();

    // Every single Wave 31 write RPC MUST hard-reject `trust: "untrusted_external"`.
    let write_cases = vec![
        (
            "circle.create",
            json!({ "circle_id": "evil", "display_name": "Evil", "trust": "untrusted_external" }),
        ),
        (
            "circle.toggle",
            json!({ "circle_id": "personal", "enabled": false, "trust": "untrusted_external" }),
        ),
        (
            "circle.set_vpn_share",
            json!({ "circle_id": "personal", "mode": "exit_only", "target_group_id": "g1", "trust": "untrusted_external" }),
        ),
        (
            "circle.add_bridge",
            json!({ "src_circle": "personal", "src_peer": "a", "dst_circle": "work", "dst_peer": "b", "dst_port": 443, "trust": "untrusted_external" }),
        ),
        (
            "group.upsert",
            json!({ "group_id": "g1", "name": "G1", "node_ids": ["us-1"], "trust": "untrusted_external" }),
        ),
        (
            "group.toggle",
            json!({ "group_id": "g1", "enabled": false, "trust": "untrusted_external" }),
        ),
        (
            "group.delete",
            json!({ "group_id": "g1", "trust": "untrusted_external" }),
        ),
        (
            "group.select_pool",
            json!({ "node_ids": ["us-1"], "trust": "untrusted_external" }),
        ),
    ];
    for (method, params) in write_cases {
        let env = dispatch_rpc_with_runtime(&rt, &rpc(method, params)).await;
        assert!(!env.ok, "{method} must reject untrusted_external");
        assert_ne!(env.code, ResponseCode::Ok);
    }

    // AI actor is strictly rejected on write RPCs.
    let ai_env = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "circle.create",
            json!({ "circle_id": "ai-c", "display_name": "AI", "actor_kind": "ai", "actor_id": "bot" }),
        ),
    )
    .await;
    assert!(!ai_env.ok);
    assert_eq!(ai_env.code, ResponseCode::Unauthorized);

    // Unknown extra field rejected by strict serde(deny_unknown_fields).
    let extra_env = dispatch_rpc_with_runtime(
        &rt,
        &rpc(
            "group.select_pool",
            json!({ "node_ids": ["us-1"], "smuggled_field": 123 }),
        ),
    )
    .await;
    assert!(!extra_env.ok);
    assert_eq!(extra_env.code, ResponseCode::InvalidArgument);

    // Real UDS server rejects raw wire JSON duplicate-key smuggling on Wave 31 RPC.
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("flx-w31-{unique}"));
    std::fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("flx.sock");
    let token_file = dir.join("flx.token");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: token_file.clone(),
        profile_path: None,
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(300),
        mixed_listen_addr: None,
    })
    .await
    .expect("start real UDS daemon");
    let token = std::fs::read_to_string(&token_file)
        .expect("read token")
        .trim()
        .to_string();

    let stream = UnixStream::connect(&sock_path).await.expect("connect UDS");
    let (r, mut w) = stream.into_split();
    let raw_dup = format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":\"dup1\",\"method\":\"circle.create\",\"token\":\"{token}\",\"params\":{{\"circle_id\":\"a\",\"circle_id\":\"b\",\"display_name\":\"Dup\"}}}}\n"
    );
    w.write_all(raw_dup.as_bytes()).await.unwrap();
    let mut line = String::new();
    BufReader::new(r).read_line(&mut line).await.unwrap();
    let parsed: Value = serde_json::from_str(&line).expect("valid JSON response");
    assert_eq!(parsed["result"]["ok"], false);
    assert_eq!(parsed["result"]["code"], "INVALID_ARGUMENT");

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
