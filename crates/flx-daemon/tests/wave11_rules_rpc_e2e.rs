//! Wave 11A `rules.set` / `rules.list` / `rules.test` E2E Regression Suite (Zero Mocks!):
//! Verifies zero-regex service packs (`gemini` -> `auto:US`, `tiktok` -> `auto:JP`),
//! URL auto-stripping, `AppProcess` + process-tree inheritance, Anti-Self-Lockout pin guards,
//! rule deletion, and independent `rules.json` survival across subscription refetch & restart.

use std::path::PathBuf;
use std::time::Duration;

use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_daemon(dir: PathBuf) -> (DaemonHandle, DaemonClient) {
    std::fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("flx.sock");
    let token_path = dir.join("flx.token");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: token_path,
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: Some("127.0.0.1:0".parse().unwrap()),
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock_path, handle.token.clone(), Some("en".to_string()));
    (handle, client)
}

#[tokio::test]
async fn wave11a_rules_rpc_service_packs_url_strip_app_tree_and_sub_reload_persistence() {
    let dir = std::env::temp_dir().join(format!("flx-w11-rules-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (handle, client) = spawn_daemon(dir.clone()).await;

    let nodes_yaml = concat!(
        "proxies:\n",
        "  - { name: \"US-Edge-01\", type: anytls, server: 198.51.100.1, port: 443, password: \"p1\", sni: us.example }\n",
        "  - { name: \"JP-Tokyo-01\", type: anytls, server: 198.51.100.2, port: 443, password: \"p2\", sni: jp.example }\n",
        "  - { name: \"HK-Edge-01\", type: anytls, server: 198.51.100.3, port: 443, password: \"p3\", sni: hk.example }\n",
    );
    assert_eq!(
        client
            .call(
                "nodes.import",
                json!({ "payload": nodes_yaml, "actor_kind": "human" })
            )
            .await
            .code,
        ResponseCode::Ok
    );

    // 1. Add fine rules: gemini -> auto:US, tiktok -> auto:JP, URL-stripped domain, AppProcess(Cursor)
    let r_gem = client
        .call(
            "rules.set",
            json!({
                "id": "rule-gemini",
                "condition": { "type": "service_pack", "id": "gemini" },
                "outbound": "auto:US",
                "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(r_gem.code, ResponseCode::Ok);
    assert_eq!(r_gem.facts["persisted"], json!(true));

    assert_eq!(
        client
            .call(
                "rules.set",
                json!({
                    "id": "rule-tiktok",
                    "condition": { "type": "service_pack", "id": "tiktok" },
                    "outbound": "auto:JP",
                    "actor_kind": "human"
                }),
            )
            .await
            .code,
        ResponseCode::Ok
    );

    let r_url = client
        .call(
            "rules.set",
            json!({
                "id": "rule-corp",
                "condition": {
                    "type": "domain_suffix",
                    "domain": "https://portal.corp-internal.example/login?next=/home#top"
                },
                "outbound": "HK-Edge-01",
                "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(r_url.code, ResponseCode::Ok);
    assert_eq!(
        r_url.facts["rule"]["condition_value"],
        json!("portal.corp-internal.example")
    );

    assert_eq!(
        client
            .call(
                "rules.set",
                json!({
                    "id": "rule-cursor",
                    "condition": { "type": "app_process", "name_or_bundle": "Cursor", "include_children": true },
                    "outbound": "auto:US",
                    "actor_kind": "human"
                }),
            )
            .await
            .code,
        ResponseCode::Ok
    );

    // 2. Anti-Self-Lockout negative controls: loopback and rejecting pinned LLM API MUST be rejected!
    for bad_req in [
        json!({
            "condition": { "type": "domain_suffix", "domain": "localhost" },
            "outbound": "auto:US",
            "actor_kind": "human"
        }),
        json!({
            "condition": { "type": "ip_cidr", "cidr": "127.0.0.0/8" },
            "outbound": "reject",
            "actor_kind": "human"
        }),
        json!({
            "condition": { "type": "service_pack", "id": "openai" },
            "outbound": "reject",
            "actor_kind": "human"
        }),
    ] {
        assert_eq!(
            client.call("rules.set", bad_req).await.code,
            ResponseCode::PinnedByAntiSelfLockout
        );
    }

    // 3. rules.list returns 4 user rules, 9 built-in service packs (incl. sensitive_direct), and region groups
    let listed = client.call("rules.list", json!({})).await;
    assert_eq!(listed.code, ResponseCode::Ok);
    assert_eq!(listed.facts["rules"].as_array().unwrap().len(), 4);
    assert_eq!(listed.facts["service_packs"].as_array().unwrap().len(), 9);
    let groups = listed.facts["region_groups"].as_array().unwrap();
    let us_grp = groups.iter().find(|g| g["target"] == "auto:US").unwrap();
    assert_eq!(us_grp["node_count"], json!(1));
    assert_eq!(us_grp["fastest_node"], json!("US-Edge-01"));

    // 4. rules.test resolves service packs, URL stripping, and process-tree inheritance
    let t_gem = client
        .call(
            "rules.test",
            json!({ "target": "https://gemini.google.com/app", "app": "Cursor" }),
        )
        .await;
    assert_eq!(t_gem.code, ResponseCode::Ok);
    assert_eq!(t_gem.facts["matched_rule"], json!("rule-gemini"));
    assert_eq!(t_gem.facts["target_policy"], json!("auto:US"));
    assert_eq!(t_gem.facts["resolved_outbound"], json!("US-Edge-01"));
    assert_eq!(t_gem.facts["fail_closed"], json!(false));

    let t_tt = client
        .call(
            "rules.test",
            json!({ "target": "https://www.tiktok.com/@creator" }),
        )
        .await;
    assert_eq!(t_tt.facts["matched_rule"], json!("rule-tiktok"));
    assert_eq!(t_tt.facts["target_policy"], json!("auto:JP"));
    assert_eq!(t_tt.facts["resolved_outbound"], json!("JP-Tokyo-01"));

    let t_child = client
        .call(
            "rules.test",
            json!({
                "target": "https://registry.npmjs.org/pkg",
                "app": "node",
                "app_ancestors": ["Cursor"]
            }),
        )
        .await;
    assert_eq!(t_child.facts["matched_rule"], json!("rule-cursor"));
    assert_eq!(t_child.facts["resolved_outbound"], json!("US-Edge-01"));

    // 5. Subscription reload + full daemon restart MUST preserve all user rules independently!
    let sub_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let sub_addr = sub_listener.local_addr().unwrap();
    let sub_task = tokio::spawn(async move {
        if let Ok((mut s, _)) = sub_listener.accept().await {
            let _ = s.read(&mut [0u8; 1024]).await;
            let body = "anytls://pw@198.51.100.9:443?sni=sg.example#SG-Fresh-01\n";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes()).await;
        }
    });
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);
    assert_eq!(
        client
            .call(
                "sub.fetch",
                json!({ "url": format!("http://{sub_addr}/sub"), "group": "FreshSub", "actor_kind": "human" }),
            )
            .await
            .code,
        ResponseCode::Ok
    );
    sub_task.abort();
    handle.shutdown().await;

    // Restart daemon from the same directory: rules.json must reload automatically!
    let (handle2, client2) = spawn_daemon(dir.clone()).await;
    let reloaded = client2.call("rules.list", json!({})).await;
    assert_eq!(reloaded.code, ResponseCode::Ok);
    assert_eq!(
        reloaded.facts["rules"].as_array().unwrap().len(),
        4,
        "user rules must survive subscription reload and daemon restart"
    );

    // 6. Delete a rule and verify count drops to 3
    let del = client2
        .call(
            "rules.set",
            json!({ "action": "delete", "id": "rule-corp", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(del.code, ResponseCode::Ok);
    assert_eq!(del.facts["rules_count"], json!(3));

    handle2.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
