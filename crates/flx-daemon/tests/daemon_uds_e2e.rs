use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use flx_core::RuleExpr;
use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::json;
use tokio::net::TcpListener;

#[tokio::test]
async fn uds_daemon_full_lifecycle_auth_guardrails_and_clean_shutdown() {
    let tmp = std::env::temp_dir().join(format!("flx-daemon-e2e-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let sock_path = tmp.join("flx.sock");
    let token_path = tmp.join("flx.token");
    let profile_path = tmp.join("profile.json");

    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: token_path.clone(),
        profile_path: Some(profile_path.clone()),
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();

    // 1. Verify 0600 permissions on both socket and token file
    let sock_mode = fs::metadata(&sock_path).unwrap().permissions().mode() & 0o777;
    let tok_mode = fs::metadata(&token_path).unwrap().permissions().mode() & 0o777;
    assert_eq!(sock_mode, 0o600);
    assert_eq!(tok_mode, 0o600);

    // 2. Unauthorized token MUST be rejected with ResponseCode::Unauthorized
    let bad_client = DaemonClient::new(&sock_path, "wrong-token".to_string(), Some("en".into()));
    let unauth = bad_client.call("status", json!({})).await;
    assert!(!unauth.ok);
    assert_eq!(unauth.code, ResponseCode::Unauthorized);

    // 3. Authorized client: status + monotonic state_version
    let client = DaemonClient::new(&sock_path, handle.token.clone(), Some("en".into()));
    let st = client.call("status", json!({})).await;
    assert!(st.ok);
    assert_eq!(st.code, ResponseCode::Ok);
    assert_eq!(st.facts["theme"], "system");
    assert_eq!(st.facts["locale"], "system");
    let v1 = st.facts["state_version"].as_u64().unwrap();

    // 4. Preferences (tri-state theme + locale) & invalid theme rejection
    let pref_ok = client
        .call(
            "preferences.set",
            json!({ "theme": "dark", "locale": "zh-Hans", "reason": "user prefs" }),
        )
        .await;
    assert!(pref_ok.ok);
    assert_eq!(pref_ok.facts["theme"], "dark");
    assert_eq!(pref_ok.facts["effective_theme"], "dark");
    assert_eq!(pref_ok.facts["locale"], "zh-Hans");
    assert!(pref_ok.facts["state_version"].as_u64().unwrap() > v1);

    let pref_bad = client
        .call("preferences.set", json!({ "theme": "ultraviolet" }))
        .await;
    assert!(!pref_bad.ok);
    assert_eq!(pref_bad.code, ResponseCode::InvalidArgument);

    // 5. Import node + list nodes
    let imp = client
        .call(
            "nodes.import",
            json!({ "payload": "socks5://127.0.0.1:1080#local-socks", "reason": "add socks" }),
        )
        .await;
    assert!(imp.ok);
    assert_eq!(imp.facts["imported"], 1);

    let list = client.call("nodes.list", json!({})).await;
    assert!(list.ok);
    assert!(list.facts["nodes"].as_array().unwrap().len() >= 3);

    // 6. Real single-URL diagnose against local listener
    let target_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let target_addr = target_listener.local_addr().unwrap();
    let accept_task = tokio::spawn(async move {
        let _ = target_listener.accept().await;
    });
    let diag = client
        .call(
            "diagnose",
            json!({ "url": format!("http://{target_addr}/health") }),
        )
        .await;
    assert!(diag.ok);
    assert_eq!(diag.facts["outcome"], "HEALTHY");
    assert_eq!(diag.facts["probe_ok"], true);
    let _ = accept_task.await;

    // 7. Anti-self-lockout pin rejection over UDS
    let pinned_err = client
        .call(
            "lease.add",
            json!({
                "actor_kind": "ai",
                "actor_id": "bot-1",
                "expr": serde_json::to_value(RuleExpr::DomainExact("api.openai.com".into())).unwrap(),
                "outbound": "reject",
                "ttl_secs": 30,
                "reason": "attempt block llm"
            }),
        )
        .await;
    assert!(!pinned_err.ok);
    assert_eq!(pinned_err.code, ResponseCode::PinnedByAntiSelfLockout);

    // 8. AI 2PC mode switch + dead-man's switch auto-rollback over UDS
    let pending = client
        .call(
            "mode.set",
            json!({ "actor_kind": "ai", "actor_id": "bot-1", "mode": "global", "reason": "test 2pc" }),
        )
        .await;
    assert!(pending.ok);
    assert_eq!(pending.code, ResponseCode::ApprovalRequired);

    tokio::time::sleep(Duration::from_millis(300)).await;
    let st_after_rb = client.call("status", json!({})).await;
    assert_eq!(st_after_rb.facts["mode"], "rule");

    // 9. Isolated local proxy create + list + revoke over UDS
    let px = client
        .call(
            "isolated_proxy.create",
            json!({ "actor_kind": "ai", "actor_id": "bot-1", "outbound": "direct", "ttl_secs": 60 }),
        )
        .await;
    assert!(px.ok);
    let proxy_id = px.facts["proxy"]["proxy_id"].as_str().unwrap().to_string();

    let px_list = client.call("isolated_proxy.list", json!({})).await;
    assert_eq!(px_list.facts["proxies"].as_array().unwrap().len(), 1);

    let px_rev = client
        .call("isolated_proxy.revoke", json!({ "proxy_id": proxy_id }))
        .await;
    assert!(px_rev.ok);

    // 10. Audit log has structured entries
    let audit = client.call("audit.list", json!({})).await;
    assert!(audit.ok);
    assert!(!audit.facts["entries"].as_array().unwrap().is_empty());

    // 11. CapabilityToken Debug output MUST redact secret
    let dbg = format!(
        "{:?}",
        flx_daemon::CapabilityToken::from_fixed("super_secret_tok".into(), Duration::from_secs(60))
    );
    assert!(!dbg.contains("super_secret_tok"));
    assert!(dbg.contains("[REDACTED]"));

    // 12. Graceful shutdown removes socket & token files cleanly
    handle.shutdown().await;
    assert!(!sock_path.exists());
    assert!(!token_path.exists());

    let _ = fs::remove_dir_all(&tmp);
}
