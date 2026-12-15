//! Wave 16A Four-Layer Flexible Rules Engine E2E Suite (Zero Mocks!):
//! 1. `ApiEndpoint { host, port, path_prefix }` exact/port/segment-boundary path matching & validation.
//! 2. `ProcessAndTarget { process, target_host }` routing different processes on the same API to different outbounds.
//! 3. Per-node `NodePolicy` (`allow_only` anti-theft, `direct_bypass` local override, switching nodes without losing global rules).
//! 4. Drag-and-drop `reorder` priority persistence + single-rule `toggle` + daemon restart survival.
//! 5. Transparent 4-layer attribution (`anti_self_lockout | node_policy | user_rule | global_default`).

use std::path::PathBuf;
use std::time::Duration;

use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::{Value, json};

async fn spawn_daemon(dir: PathBuf) -> (DaemonHandle, DaemonClient) {
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("flx.sock");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: Some("127.0.0.1:0".parse().unwrap()),
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock, handle.token.clone(), Some("en".to_string()));
    (handle, client)
}

async fn must_ok(client: &DaemonClient, method: &str, params: Value) -> Value {
    let resp = client.call(method, params).await;
    assert_eq!(resp.code, ResponseCode::Ok, "{method} failed: {resp:?}");
    resp.facts
}

#[tokio::test]
async fn wave16a_api_endpoint_process_target_reorder_toggle_and_four_layer_attribution() {
    let dir = std::env::temp_dir().join(format!("flx-w16a-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (handle, client) = spawn_daemon(dir.clone()).await;

    let nodes_yaml = concat!(
        "proxies:\n",
        "  - { name: \"US-Edge-01\", type: anytls, server: 198.51.100.1, port: 443, password: \"p1\", sni: us.example }\n",
        "  - { name: \"JP-Dedicated-01\", type: anytls, server: 198.51.100.2, port: 443, password: \"p2\", sni: jp.example }\n",
        "  - { name: \"SG-Edge-01\", type: anytls, server: 198.51.100.3, port: 443, password: \"p3\", sni: sg.example }\n",
    );
    must_ok(
        &client,
        "nodes.import",
        json!({ "payload": nodes_yaml, "actor_kind": "human" }),
    )
    .await;
    must_ok(
        &client,
        "node.select",
        json!({ "outbound": "SG-Edge-01", "actor_kind": "human" }),
    )
    .await;

    // 1. ApiEndpoint negative validation controls (control char, backslash, traversal, port=0, query)
    for bad_cond in [
        json!({ "type": "api_endpoint", "host": "api.example.com", "port": 0 }),
        json!({ "type": "api_endpoint", "host": "api.example.com", "path_prefix": "/v1/../secret" }),
        json!({ "type": "api_endpoint", "host": "api.example.com", "path_prefix": "/v1\\admin" }),
        json!({ "type": "api_endpoint", "host": "api.example.com\r\n", "path_prefix": "/v1" }),
        json!({ "type": "api_endpoint", "host": "api.example.com", "path_prefix": "/v1?q=1" }),
    ] {
        let res = client
            .call(
                "rules.set",
                json!({ "condition": bad_cond, "outbound": "US-Edge-01", "actor_kind": "human" }),
            )
            .await;
        assert_eq!(res.code, ResponseCode::InvalidArgument);
    }

    // 2. Add ApiEndpoint rule (host + port + path_prefix) and ProcessAndTarget rules for same API!
    let r_ep = must_ok(
        &client,
        "rules.set",
        json!({
            "id": "rule-api-v1",
            "condition": { "type": "api_endpoint", "host": "api.payments.example", "port": 8443, "path_prefix": "/v1/charges" },
            "outbound": "US-Edge-01",
            "actor_kind": "human"
        }),
    )
    .await;
    assert_eq!(r_ep["rule"]["condition_type"], json!("api_endpoint"));
    assert_eq!(r_ep["rule"]["port"], json!(8443));
    assert_eq!(r_ep["rule"]["path_prefix"], json!("/v1/charges"));

    // Process A (`Cursor`) calling `api.service.example` -> US-Edge-01; Process B (`curl`) -> direct!
    must_ok(
        &client,
        "rules.set",
        json!({
            "id": "rule-cursor-api",
            "condition": { "type": "process_and_target", "process": "Cursor", "target_host": "api.service.example" },
            "outbound": "US-Edge-01",
            "actor_kind": "human"
        }),
    )
    .await;
    must_ok(
        &client,
        "rules.set",
        json!({
            "id": "rule-curl-api",
            "condition": { "type": "process_and_target", "process": "curl", "target_host": "api.service.example" },
            "outbound": "direct",
            "actor_kind": "human"
        }),
    )
    .await;

    // Verify ApiEndpoint matching: exact host+port+segment-boundary path matches; /v1/charges2 or wrong port misses!
    let hit_ep = must_ok(
        &client,
        "rules.test",
        json!({ "target": "https://api.payments.example:8443/v1/charges/create?dry=1" }),
    )
    .await;
    assert_eq!(hit_ep["matched_layer"], json!("user_rule"));
    assert_eq!(hit_ep["matched_rule_id"], json!("rule-api-v1"));
    assert_eq!(hit_ep["resolved_outbound"], json!("US-Edge-01"));
    assert_eq!(hit_ep["port"], json!(8443));
    assert_eq!(hit_ep["path"], json!("/v1/charges/create"));

    let miss_seg = must_ok(
        &client,
        "rules.test",
        json!({ "target": "api.payments.example", "port": 8443, "path": "/v1/charges2" }),
    )
    .await;
    assert_eq!(miss_seg["matched_layer"], json!("global_default"));
    assert_eq!(miss_seg["resolved_outbound"], json!("SG-Edge-01"));

    let miss_port = must_ok(
        &client,
        "rules.test",
        json!({ "target": "https://api.payments.example/v1/charges/create" }),
    )
    .await;
    assert_eq!(miss_port["matched_layer"], json!("global_default"));
    assert_eq!(miss_port["resolved_outbound"], json!("SG-Edge-01"));

    // Verify ProcessAndTarget same-API split by process
    let proc_cursor = must_ok(
        &client,
        "rules.test",
        json!({ "target": "https://api.service.example/v2/run", "app": "Cursor" }),
    )
    .await;
    assert_eq!(proc_cursor["matched_layer"], json!("user_rule"));
    assert_eq!(proc_cursor["matched_rule_id"], json!("rule-cursor-api"));
    assert_eq!(proc_cursor["resolved_outbound"], json!("US-Edge-01"));

    let proc_curl = must_ok(
        &client,
        "rules.test",
        json!({ "target": "https://api.service.example/v2/run", "app": "curl" }),
    )
    .await;
    assert_eq!(proc_curl["matched_layer"], json!("user_rule"));
    assert_eq!(proc_curl["matched_rule_id"], json!("rule-curl-api"));
    assert_eq!(proc_curl["resolved_outbound"], json!("direct"));

    let proc_other = must_ok(
        &client,
        "rules.test",
        json!({ "target": "https://api.service.example/v2/run", "app": "Safari" }),
    )
    .await;
    assert_eq!(proc_other["matched_layer"], json!("global_default"));
    assert_eq!(proc_other["resolved_outbound"], json!("SG-Edge-01"));

    // 3. Drag-and-drop reorder priority + single-rule toggle!
    must_ok(
        &client,
        "rules.set",
        json!({
            "id": "rule-overlap-a",
            "condition": { "type": "domain_suffix", "domain": "overlap.example" },
            "outbound": "US-Edge-01",
            "actor_kind": "human"
        }),
    )
    .await;
    must_ok(
        &client,
        "rules.set",
        json!({
            "id": "rule-overlap-b",
            "condition": { "type": "domain_suffix", "domain": "overlap.example" },
            "outbound": "JP-Dedicated-01",
            "actor_kind": "human"
        }),
    )
    .await;
    let before = must_ok(
        &client,
        "rules.test",
        json!({ "target": "a.overlap.example" }),
    )
    .await;
    assert_eq!(before["matched_rule_id"], json!("rule-overlap-a"));
    assert_eq!(before["resolved_outbound"], json!("US-Edge-01"));

    let reordered = must_ok(
        &client,
        "rules.set",
        json!({
            "action": "reorder",
            "order": ["rule-overlap-b", "rule-overlap-a", "rule-api-v1", "rule-cursor-api", "rule-curl-api"],
            "actor_kind": "human"
        }),
    )
    .await;
    assert_eq!(reordered["persisted"], json!(true));
    assert_eq!(reordered["rules"][0]["id"], json!("rule-overlap-b"));

    let after_reorder = must_ok(
        &client,
        "rules.test",
        json!({ "target": "a.overlap.example" }),
    )
    .await;
    assert_eq!(after_reorder["matched_rule_id"], json!("rule-overlap-b"));
    assert_eq!(after_reorder["resolved_outbound"], json!("JP-Dedicated-01"));

    // Toggle `rule-overlap-b` OFF -> falls through to `rule-overlap-a`!
    let toggled = must_ok(
        &client,
        "rules.set",
        json!({ "action": "toggle", "id": "rule-overlap-b", "enabled": false, "actor_kind": "human" }),
    )
    .await;
    assert_eq!(toggled["rule"]["enabled"], json!(false));

    let after_toggle = must_ok(
        &client,
        "rules.test",
        json!({ "target": "a.overlap.example" }),
    )
    .await;
    assert_eq!(after_toggle["matched_rule_id"], json!("rule-overlap-a"));
    assert_eq!(after_toggle["resolved_outbound"], json!("US-Edge-01"));

    // 4. Per-Node Policy (`allow_only` anti-theft + `direct_bypass` exception) on JP-Dedicated-01
    let set_np = must_ok(
        &client,
        "rules.set",
        json!({
            "action": "set_node_policy",
            "node_name": "JP-Dedicated-01",
            "node_policy": {
                "mode_override": "follow_global",
                "allow_only": [
                    { "type": "api_endpoint", "host": "jp-only.example", "port": 443, "path_prefix": "/v1" },
                    { "type": "app_process", "name_or_bundle": "GameClient" }
                ],
                "direct_bypass": [
                    { "type": "domain_suffix", "domain": "bypass-on-jp.example" }
                ]
            },
            "actor_kind": "human"
        }),
    )
    .await;
    assert_eq!(set_np["persisted"], json!(true));

    must_ok(
        &client,
        "node.select",
        json!({ "outbound": "JP-Dedicated-01", "actor_kind": "human" }),
    )
    .await;

    let np_bypass = must_ok(
        &client,
        "rules.test",
        json!({ "target": "api.bypass-on-jp.example" }),
    )
    .await;
    assert_eq!(np_bypass["matched_layer"], json!("node_policy"));
    assert_eq!(np_bypass["resolved_outbound"], json!("direct"));
    assert_eq!(
        np_bypass["matched_source"],
        json!("node_policy:direct_bypass")
    );

    let np_allow = must_ok(
        &client,
        "rules.test",
        json!({ "target": "https://jp-only.example/v1/stream" }),
    )
    .await;
    assert_eq!(np_allow["matched_layer"], json!("node_policy"));
    assert_eq!(np_allow["resolved_outbound"], json!("JP-Dedicated-01"));

    let np_theft = must_ok(
        &client,
        "rules.test",
        json!({ "target": "https://telemetry.background.example/ping", "app": "Updater" }),
    )
    .await;
    assert_eq!(np_theft["matched_layer"], json!("node_policy"));
    assert_eq!(np_theft["resolved_outbound"], json!("direct"));
    assert_eq!(
        np_theft["matched_source"],
        json!("node_policy:allow_only_fallback")
    );

    let np_loop = must_ok(
        &client,
        "rules.test",
        json!({ "target": "http://127.0.0.1:8080/status", "app": "GameClient" }),
    )
    .await;
    assert_eq!(np_loop["matched_layer"], json!("anti_self_lockout"));
    assert_eq!(np_loop["matched_rule_id"], json!("pinned:loopback"));
    assert_eq!(np_loop["resolved_outbound"], json!("direct"));

    // Switch back to SG-Edge-01: global rules & Layer 3 builtins (`china_direct`) intact!
    must_ok(
        &client,
        "node.select",
        json!({ "outbound": "SG-Edge-01", "actor_kind": "human" }),
    )
    .await;
    let cn_direct = must_ok(
        &client,
        "rules.test",
        json!({ "target": "https://www.baidu.com/" }),
    )
    .await;
    assert_eq!(cn_direct["matched_layer"], json!("global_default"));
    assert_eq!(cn_direct["matched_rule_id"], json!("builtin:china_direct"));
    assert_eq!(cn_direct["resolved_outbound"], json!("direct"));

    // 5. Full daemon restart preserves drag order, toggle state, and per-node policies!
    handle.shutdown().await;
    let (handle2, client2) = spawn_daemon(dir.clone()).await;
    let reloaded = must_ok(&client2, "rules.list", json!({})).await;
    assert_eq!(reloaded["rules"][0]["id"], json!("rule-overlap-b"));
    assert_eq!(reloaded["rules"][0]["enabled"], json!(false));
    assert_eq!(
        reloaded["node_policies"]["JP-Dedicated-01"]["allow_only"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    handle2.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
