//! Wave 14A Security & Architecture Audit Negative-Control Regression Suite:
//! - P1-1: Global-mode Captive Portal anti-self-lockout switches to `direct` and restores `global`
//!   + original outbound after portal login completes.
//! - P1-2 & P2-1: `UnifiedDnsEngine::allocate_fake_ip` rejects `sensitive_direct` domains (banking,
//!   gov, captive portal) and `classify_domain` prioritizes `sensitive_direct` ahead of `china_direct`.
//! - P1-3 & P2-2: `wifi.guard` / `network.wifi_status` strictly rejects AI on `status` queries
//!   (zero SSID PII leakage) and rejects unknown `action` verbs fail-closed.
//! - P1-4: `sub.fetch` pre-validates group control-chars/length, URL length, and 64-group cap
//!   BEFORE mutating `profile.json` or memory (zero split-brain).
//! - P2-3: `symlink_metadata` catches dangling symlinks on `subscriptions.json`, `wifi-guard.json`,
//!   and `rules.json` with `PermissionDenied`.

use std::io::ErrorKind;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::time::Duration;

use flx_core::{
    ConfigError, DnsUpstreamRoute, MAX_SUBSCRIPTION_GROUPS, SubscriptionMeta, UnifiedDnsEngine,
    load_subscriptions_with_recovery, load_user_rules_with_recovery, load_wifi_guard_with_recovery,
};
use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_daemon(tag: &str) -> (PathBuf, DaemonHandle, DaemonClient) {
    let dir = std::env::temp_dir().join(format!("flx-w14a-audit-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("flx.sock");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock, handle.token.clone(), Some("en".to_string()));
    (dir, handle, client)
}

#[tokio::test]
async fn p1_1_global_mode_captive_portal_switches_direct_and_restores_global() {
    let (dir, handle, client) = spawn_daemon("p1-1").await;

    // Import proxy node and enter Global mode
    assert_eq!(
        client
            .call(
                "nodes.import",
                json!({ "payload": "ss://YWVzLTI1Ni1nY206cHc=@198.51.100.77:8388#US-Global-01", "actor_kind": "human" }),
            )
            .await
            .code,
        ResponseCode::Ok
    );
    assert_eq!(
        client
            .call(
                "node.select",
                json!({ "outbound": "US-Global-01", "actor_kind": "human" }),
            )
            .await
            .code,
        ResponseCode::Ok
    );
    assert_eq!(
        client
            .call(
                "mode.set",
                json!({ "mode": "global", "actor_kind": "human" })
            )
            .await
            .code,
        ResponseCode::Ok
    );
    assert_eq!(
        client
            .call(
                "wifi.guard",
                json!({
                    "enabled": true,
                    "trusted_ssids": ["Home-5G"],
                    "untrusted_action": "keep_current",
                    "actor_kind": "human"
                }),
            )
            .await
            .code,
        ResponseCode::Ok
    );

    // Captive Portal while in Global mode MUST switch to `direct` so login is never locked out!
    let captive = client
        .call(
            "wifi.guard",
            json!({ "ssid": "Hotel-Guest-WiFi", "captive_portal": true, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(captive.code, ResponseCode::Ok);
    assert_eq!(
        captive.facts["evaluation"]["decision"],
        json!("captive_portal_bypass")
    );
    assert_eq!(captive.facts["evaluation"]["applied"], json!(true));
    assert_eq!(
        captive.facts["evaluation"]["effective_mode"],
        json!("direct")
    );
    assert_eq!(
        client.call("status", json!({})).await.facts["mode"],
        json!("direct")
    );
    assert_eq!(
        captive.facts["policy"]["saved_restore_mode"],
        json!("global")
    );

    // Once captive portal finishes (captive_portal: false) on KeepCurrent, Global mode is restored!
    let cleared = client
        .call(
            "wifi.guard",
            json!({ "ssid": "Hotel-Guest-WiFi", "captive_portal": false, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(cleared.code, ResponseCode::Ok);
    assert_eq!(cleared.facts["evaluation"]["applied"], json!(true));
    assert_eq!(
        cleared.facts["evaluation"]["effective_mode"],
        json!("global")
    );
    assert_eq!(
        cleared.facts["evaluation"]["effective_outbound"],
        json!("US-Global-01")
    );

    // Also verify Global -> Captive Portal -> return to Trusted SSID restores Global + US-Global-01
    let captive2 = client
        .call(
            "wifi.guard",
            json!({ "ssid": "Airport-Portal", "captive_portal": true, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(
        captive2.facts["evaluation"]["effective_mode"],
        json!("direct")
    );
    let home = client
        .call(
            "wifi.guard",
            json!({ "ssid": "Home-5G", "captive_portal": false, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(
        home.facts["evaluation"]["decision"],
        json!("restore_trusted")
    );
    assert_eq!(home.facts["evaluation"]["effective_mode"], json!("global"));
    assert_eq!(
        home.facts["evaluation"]["effective_outbound"],
        json!("US-Global-01")
    );

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn p1_2_and_p2_1_dns_allocate_fake_ip_blocks_sensitive_and_prioritizes_pack() {
    let dns = UnifiedDnsEngine::default();
    for sensitive in [
        "www.icbc.com.cn",
        "www.cmbchina.com",
        "www.gov.cn",
        "alipay.com",
        "captive.apple.com",
        "msftconnecttest.com",
    ] {
        let err = dns.allocate_fake_ip(sensitive).unwrap_err();
        assert_eq!(
            err.code,
            ResponseCode::InvalidArgument,
            "allocate_fake_ip must reject sensitive domain {sensitive}"
        );
        let (route, pack) = dns.classify_domain(sensitive);
        assert_eq!(route, DnsUpstreamRoute::ChinaDirect);
        assert_eq!(
            pack,
            Some("sensitive_direct"),
            "sensitive_direct must take precedence over china_direct for {sensitive}"
        );
    }
    // Ordinary domestic domain still classifies as china_direct
    assert_eq!(
        dns.classify_domain("www.baidu.com"),
        (DnsUpstreamRoute::ChinaDirect, Some("china_direct"))
    );
}

#[tokio::test]
async fn p1_3_and_p2_2_wifi_guard_blocks_ai_status_pii_and_unknown_action() {
    let (dir, handle, client) = spawn_daemon("p1-3").await;
    let home_pii = "Secret-Home-SSID-42";
    let cafe_pii = "Secret-Cafe-SSID-99";
    assert_eq!(
        client
            .call(
                "wifi.guard",
                json!({
                    "enabled": true,
                    "trusted_ssids": [home_pii],
                    "untrusted_action": "auto:US",
                    "ssid": cafe_pii,
                    "actor_kind": "human"
                }),
            )
            .await
            .code,
        ResponseCode::Ok
    );

    // P1-3: AI actor querying status MUST be rejected with UNAUTHORIZED & ZERO SSID PII leakage!
    for method in ["wifi.guard", "network.wifi_status"] {
        for params in [
            json!({ "actor_kind": "ai", "actor_id": "agent-1" }),
            json!({ "action": "status", "actor_kind": "ai", "actor_id": "agent-1" }),
            json!({ "action": "status", "actor_kind": "human", "trust": "untrusted_external" }),
        ] {
            let res = client.call(method, params).await;
            assert_eq!(res.code, ResponseCode::Unauthorized);
            let raw = serde_json::to_string(&res).unwrap();
            assert!(!raw.contains(home_pii), "{method} leaked trusted SSID PII");
            assert!(!raw.contains(cafe_pii), "{method} leaked current SSID PII");
        }
    }

    // P2-2: Unknown action verb MUST fail closed with INVALID_ARGUMENT
    let bad_action = client
        .call(
            "wifi.guard",
            json!({ "action": "wipe_all", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(bad_action.code, ResponseCode::InvalidArgument);

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn p1_4_sub_fetch_prevalidates_before_profile_mutation_no_split_brain() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let sub_addr = listener.local_addr().unwrap();
    let srv = tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            let _ = s.read(&mut [0u8; 512]).await;
            let body =
                "ss://YWVzLTI1Ni1nY206cHc=@198.51.100.88:8388#Should-Not-Leak-Into-Profile\n";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = s.write_all(resp.as_bytes()).await;
        }
    });

    let (dir, handle, client) = spawn_daemon("p1-4").await;
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);

    let baseline_nodes = client.call("nodes.list", json!({})).await.facts["nodes"]
        .as_array()
        .unwrap()
        .len();

    // 1. Control-char group, >128-byte group, and >2048-byte URL all fail BEFORE touching profile
    let long_group = "g".repeat(129);
    let long_url = format!("http://{sub_addr}/sub?pad={}", "a".repeat(2050));
    for params in [
        json!({ "url": format!("http://{sub_addr}/sub"), "group": "Bad\x07Group", "actor_kind": "human" }),
        json!({ "url": format!("http://{sub_addr}/sub"), "group": long_group, "actor_kind": "human" }),
        json!({ "url": long_url, "group": "Valid-Group", "actor_kind": "human" }),
    ] {
        let res = client.call("sub.fetch", params).await;
        assert_eq!(res.code, ResponseCode::InvalidArgument);
    }

    // 2. Fill 64 subscription groups; 65th distinct group MUST fail WITHOUT mutating profile.json!
    {
        let mut subs = handle.runtime.subscriptions.write().await;
        for i in 0..MAX_SUBSCRIPTION_GROUPS {
            subs.push(
                SubscriptionMeta::new(
                    &format!("grp-{i:02}"),
                    "https://sub.example.com/feed",
                    1,
                    None,
                    1_700_000_000,
                    3600,
                )
                .unwrap(),
            );
        }
    }
    let over_cap = client
        .call(
            "sub.fetch",
            json!({ "url": format!("http://{sub_addr}/sub"), "group": "grp-65-overflow", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(over_cap.code, ResponseCode::InvalidArgument);

    // Zero split-brain: node inventory unchanged and Should-Not-Leak-Into-Profile was NEVER added!
    let nodes_after = client.call("nodes.list", json!({})).await;
    assert_eq!(
        nodes_after.facts["nodes"].as_array().unwrap().len(),
        baseline_nodes
    );
    assert!(
        !serde_json::to_string(&nodes_after)
            .unwrap()
            .contains("Should-Not-Leak-Into-Profile")
    );

    srv.abort();
    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn p2_3_dangling_symlinks_rejected_fail_closed() {
    let dir = std::env::temp_dir().join(format!("flx-w14a-p2-3-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let missing_target = dir.join("does-not-exist.json");
    let subs_link = dir.join("subscriptions.json");
    let wg_link = dir.join("wifi-guard.json");
    let rules_link = dir.join("rules.json");
    symlink(&missing_target, &subs_link).unwrap();
    symlink(&missing_target, &wg_link).unwrap();
    symlink(&missing_target, &rules_link).unwrap();

    assert!(matches!(
        load_subscriptions_with_recovery(&subs_link),
        Err(ConfigError::Io(e)) if e.kind() == ErrorKind::PermissionDenied
    ));
    assert!(matches!(
        load_wifi_guard_with_recovery(&wg_link),
        Err(ConfigError::Io(e)) if e.kind() == ErrorKind::PermissionDenied
    ));
    assert!(matches!(
        load_user_rules_with_recovery(&rules_link),
        Err(ConfigError::Io(e)) if e.kind() == ErrorKind::PermissionDenied
    ));

    let _ = std::fs::remove_dir_all(&dir);
}
