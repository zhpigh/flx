//! Wave 14A Zero-Mock End-to-End Test Suite:
//! 1. Local HTTP server returning `Subscription-Userinfo` + Clash YAML -> `sub.fetch`, `sub.list`,
//!    and `sub.refresh` (zero URL token leak, quota/expiry parsing, 0600 persistence, strict
//!    Human-only & UntrustedExternal rejection, independent `rules.json` preservation).
//! 2. Built-in `sensitive_direct` service pack routing banking/payment/government/RFC1918/mDNS
//!    targets directly in `rule` mode (`rules.test` source attribution & zero Fake-IP DNS hijack).
//! 3. `wifi.guard` / `network.wifi_status`: trusted vs untrusted public Wi-Fi evaluation,
//!    zero-side-effect `dry_run: true` (preserving pending 2PC tx), Captive Portal anti-self-lockout,
//!    auto-restore on trusted SSID, fail-closed `UntrustedExternal` & AI rejection, RSI #10 isolation.

use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flx_core::SubscriptionUserinfo;
use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_test_daemon(tag: &str) -> (PathBuf, DaemonHandle, DaemonClient) {
    let dir = std::env::temp_dir().join(format!("flx-w14a-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("flx.sock");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock_path, handle.token.clone(), Some("en".to_string()));
    (dir, handle, client)
}

async fn spawn_mutable_http_sub_server(
    initial_header: String,
    initial_body: String,
) -> (SocketAddr, Arc<Mutex<(String, String)>>) {
    let state = Arc::new(Mutex::new((initial_header, initial_body)));
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let state_bg = Arc::clone(&state);
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let (hdr, body) = state_bg.lock().unwrap().clone();
            tokio::spawn(async move {
                let mut req = [0u8; 2048];
                let _ = sock.read(&mut req).await;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/yaml\r\n{hdr}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });
    (addr, state)
}

#[tokio::test]
async fn wave14a_subinfo_parse_redacted_list_and_refresh_preserves_user_rules() {
    assert!(SubscriptionUserinfo::parse_header("").is_none());
    assert!(SubscriptionUserinfo::parse_header("foo=bar").is_none());
    assert!(SubscriptionUserinfo::parse_header("upload=999999999999999999999999999").is_none());
    assert!(SubscriptionUserinfo::parse_header("upload=-1; download=10").is_none());
    assert!(SubscriptionUserinfo::parse_header("upload=10\r\nX-Bad: 1").is_none());
    let reordered = SubscriptionUserinfo::parse_header(
        "EXPIRE=1900000000; Total=104857600; Download=2048; UPLOAD=1024; extra=ignored",
    )
    .expect("reordered case-insensitive userinfo");
    assert_eq!(reordered.upload_bytes, Some(1024));
    assert_eq!(reordered.download_bytes, Some(2048));
    assert_eq!(reordered.total_bytes, Some(104_857_600));
    assert_eq!(reordered.expire_unix_secs, Some(1_900_000_000));
    assert_eq!(reordered.used_bytes(), Some(3072));
    assert_eq!(reordered.remaining_bytes(), Some(104_854_528));

    let clash_v1 = "proxies:\n  - name: US-Alpha-01\n    type: ss\n    server: 198.51.100.10\n    port: 8388\n    cipher: aes-256-gcm\n    password: demo-pw-1\n  - name: JP-Alpha-02\n    type: trojan\n    server: 198.51.100.11\n    port: 443\n    password: demo-pw-2\n";
    let (sub_addr, sub_state) = spawn_mutable_http_sub_server(
        "Subscription-Userinfo: upload=1024; download=2048; total=104857600; expire=1900000000"
            .to_string(),
        clash_v1.to_string(),
    )
    .await;

    let (dir, handle, client) = spawn_test_daemon("subinfo").await;
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);

    // 1. Add independent user rule before fetching/refreshing
    assert_eq!(
        client
            .call(
                "rules.set",
                json!({
                    "action": "upsert",
                    "id": "rule-keep-openai",
                    "condition": { "type": "service_pack", "id": "openai" },
                    "outbound": "auto:US",
                    "actor_kind": "human"
                }),
            )
            .await
            .code,
        ResponseCode::Ok
    );

    // 2. Fetch subscription with secret query token -> parse all 4 quota fields, zero token leak
    let secret = "SECRET_SUB_QUERY_TOK_W14A_999";
    let fetch = client
        .call(
            "sub.fetch",
            json!({
                "url": format!("http://{sub_addr}/api/sub?token={secret}&flag=clash"),
                "group": "Airport-Wave14",
                "auto_refresh_secs": 43200,
                "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(fetch.code, ResponseCode::Ok, "{fetch:?}");
    assert!(!serde_json::to_string(&fetch).unwrap().contains(secret));
    assert_eq!(
        fetch.facts["subscription"]["group"],
        json!("Airport-Wave14")
    );
    assert_eq!(fetch.facts["subscription"]["url_host"], json!("127.0.0.1"));
    assert_eq!(fetch.facts["subscription"]["node_count"], json!(2));
    assert_eq!(fetch.facts["subscription"]["upload_bytes"], json!(1024));
    assert_eq!(fetch.facts["subscription"]["download_bytes"], json!(2048));
    assert_eq!(
        fetch.facts["subscription"]["total_bytes"],
        json!(104_857_600)
    );
    assert_eq!(
        fetch.facts["subscription"]["expire_unix_secs"],
        json!(1_900_000_000)
    );
    assert_eq!(
        fetch.facts["subscription"]["auto_refresh_secs"],
        json!(43200)
    );

    // 3. sub.list returns redacted metadata with ZERO token leakage; 0600 file perms
    let listed = client.call("sub.list", json!({})).await;
    assert_eq!(listed.code, ResponseCode::Ok);
    assert!(!serde_json::to_string(&listed).unwrap().contains(secret));
    assert_eq!(listed.facts["count"], json!(1));
    assert_eq!(
        listed.facts["subscriptions"][0]["total_bytes"],
        json!(104_857_600)
    );
    let subs_mode = std::fs::metadata(dir.join("subscriptions.json"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(subs_mode, 0o600);
    assert!(
        !std::fs::read_to_string(dir.join("profile.json"))
            .unwrap()
            .contains(secret)
    );
    let audit = client.call("audit.list", json!({})).await;
    assert!(!serde_json::to_string(&audit).unwrap().contains(secret));

    // 4. sub.refresh rejects AI & UntrustedExternal fail-closed
    for bad in [
        json!({ "group": "Airport-Wave14", "actor_kind": "ai", "trust": "trusted_user" }),
        json!({ "group": "Airport-Wave14", "actor_kind": "human", "trust": "untrusted_external" }),
    ] {
        assert_eq!(
            client.call("sub.refresh", bad).await.code,
            ResponseCode::Unauthorized
        );
    }

    // 5. Update upstream server & run Human sub.refresh -> refreshes nodes/quota, preserves rules.json
    let clash_v2 = "proxies:\n  - name: SG-Fresh-99\n    type: ss\n    server: 198.51.100.99\n    port: 8388\n    cipher: aes-256-gcm\n    password: demo-pw-99\n";
    *sub_state.lock().unwrap() = (
        "Subscription-Userinfo: EXPIRE=1950000000; TOTAL=209715200; Download=4096; Upload=2048"
            .to_string(),
        clash_v2.to_string(),
    );
    let refreshed = client
        .call(
            "sub.refresh",
            json!({ "group": "Airport-Wave14", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(refreshed.code, ResponseCode::Ok, "{refreshed:?}");
    assert!(!serde_json::to_string(&refreshed).unwrap().contains(secret));
    assert_eq!(refreshed.facts["imported_count"], json!(1));
    assert_eq!(refreshed.facts["removed_count"], json!(2));
    assert_eq!(refreshed.facts["subscription"]["upload_bytes"], json!(2048));
    assert_eq!(
        refreshed.facts["subscription"]["download_bytes"],
        json!(4096)
    );
    assert_eq!(
        refreshed.facts["subscription"]["total_bytes"],
        json!(209_715_200)
    );
    assert_eq!(
        refreshed.facts["subscription"]["expire_unix_secs"],
        json!(1_950_000_000)
    );

    let nodes = client.call("nodes.list", json!({})).await;
    let names: Vec<&str> = nodes.facts["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|n| n["name"].as_str())
        .collect();
    assert!(names.contains(&"SG-Fresh-99") && !names.contains(&"US-Alpha-01"));
    let rules_after = client.call("rules.list", json!({})).await;
    assert_eq!(rules_after.facts["rules"].as_array().unwrap().len(), 1);
    assert_eq!(
        rules_after.facts["rules"][0]["id"],
        json!("rule-keep-openai")
    );

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave14a_wifi_guard_dry_run_captive_portal_restore_and_taint() {
    let (dir, handle, client) = spawn_test_daemon("wifiguard").await;

    for (params, code) in [
        (
            json!({ "ssid": "Cafe_Free", "dry_run": true, "actor_kind": "human", "trust": "untrusted_external" }),
            ResponseCode::Unauthorized,
        ),
        (
            json!({ "ssid": "Cafe_Free", "dry_run": true, "actor_kind": "ai", "trust": "trusted_user" }),
            ResponseCode::Unauthorized,
        ),
        (
            json!({ "trust": 123, "actor_kind": "human" }),
            ResponseCode::InvalidArgument,
        ),
        (
            json!({ "enabled": true, "untrusted_action": "reject", "actor_kind": "human" }),
            ResponseCode::InvalidArgument,
        ),
    ] {
        assert_eq!(client.call("wifi.guard", params).await.code, code);
    }

    let cfg = client
        .call(
            "wifi.guard",
            json!({
                "enabled": true,
                "trusted_ssids": ["Home-5G", "Office-Corp"],
                "untrusted_action": "auto:US",
                "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(cfg.code, ResponseCode::Ok);
    assert_eq!(cfg.facts["policy"]["enabled"], json!(true));
    assert_eq!(cfg.facts["policy"]["untrusted_action"], json!("auto:US"));

    // RSI #10: dry_run MUST NOT mutate state_version OR burn an active pending 2PC transaction
    let pending = client
        .call(
            "mode.set",
            json!({ "mode": "global", "actor_kind": "ai", "actor_id": "agent-1" }),
        )
        .await;
    assert_eq!(pending.code, ResponseCode::ApprovalRequired);
    let tx_id = pending.facts["pending_tx"]["tx_id"]
        .as_str()
        .unwrap()
        .to_string();
    let ver_before_dry = pending.facts["state_version"].as_u64().unwrap();

    let dry = client
        .call(
            "wifi.guard",
            json!({ "ssid": "CoffeeShop_Free_WiFi", "dry_run": true, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(dry.code, ResponseCode::Ok);
    assert_eq!(dry.facts["state_version"], json!(ver_before_dry));
    assert_eq!(
        dry.facts["evaluation"]["trust_state"],
        json!("untrusted_public")
    );
    assert_eq!(
        dry.facts["evaluation"]["decision"],
        json!("protect_untrusted")
    );
    assert_eq!(
        dry.facts["evaluation"]["recommended_outbound"],
        json!("auto:US")
    );
    assert_eq!(dry.facts["evaluation"]["applied"], json!(false));
    assert_eq!(dry.facts["policy"]["guard_active"], json!(false));
    let st_after_dry = client.call("status", json!({})).await;
    assert_eq!(st_after_dry.facts["pending_tx"]["tx_id"], json!(tx_id));
    // Rollback pending AI tx cleanly so we start from rule/direct
    assert_eq!(
        client
            .call("rollback", json!({ "actor_kind": "human" }))
            .await
            .code,
        ResponseCode::RollbackTriggered
    );

    // Live apply on unknown public Wi-Fi switches to auto:US
    let protect = client
        .call(
            "wifi.guard",
            json!({ "ssid": "CoffeeShop_Free_WiFi", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(protect.code, ResponseCode::Ok);
    assert_eq!(
        protect.facts["evaluation"]["decision"],
        json!("protect_untrusted")
    );
    assert_eq!(protect.facts["evaluation"]["applied"], json!(true));
    assert_eq!(
        protect.facts["evaluation"]["effective_outbound"],
        json!("auto:US")
    );
    assert_eq!(protect.facts["policy"]["guard_active"], json!(true));
    assert_eq!(
        protect.facts["policy"]["saved_restore_outbound"],
        json!("direct")
    );

    // Captive Portal login NEVER locks out or forces tunnel
    let captive = client
        .call(
            "network.wifi_status",
            json!({ "ssid": "Airport_Portal", "captive_portal": true, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(captive.code, ResponseCode::Ok);
    assert_eq!(
        captive.facts["evaluation"]["trust_state"],
        json!("captive_portal_pending")
    );
    assert_eq!(
        captive.facts["evaluation"]["decision"],
        json!("captive_portal_bypass")
    );
    assert_eq!(
        captive.facts["evaluation"]["captive_portal_safe"],
        json!(true)
    );
    assert_eq!(captive.facts["evaluation"]["applied"], json!(false));

    // Returning to trusted Home-5G restores previous outbound ("direct")
    let restore = client
        .call(
            "network.wifi_status",
            json!({ "ssid": "Home-5G", "captive_portal": false, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(restore.code, ResponseCode::Ok);
    assert_eq!(restore.facts["evaluation"]["trust_state"], json!("trusted"));
    assert_eq!(
        restore.facts["evaluation"]["decision"],
        json!("restore_trusted")
    );
    assert_eq!(restore.facts["evaluation"]["applied"], json!(true));
    assert_eq!(
        restore.facts["evaluation"]["effective_outbound"],
        json!("direct")
    );
    assert_eq!(restore.facts["policy"]["guard_active"], json!(false));

    // RSI #09 + #10 disk check: wifi-guard.json is 0600 and NEVER stores ephemeral runtime fields
    let wg_path = dir.join("wifi-guard.json");
    assert_eq!(
        std::fs::metadata(&wg_path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let wg_raw = std::fs::read_to_string(&wg_path).unwrap();
    assert!(!wg_raw.contains("guard_active") && !wg_raw.contains("current_ssid"));

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
