use std::time::Duration;

use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::json;

#[tokio::test]
async fn daemon_sysproxy_status_restore_taint_guard_and_status_metadata() {
    let dir = std::env::temp_dir().join(format!("flx-wave6-daemon-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("flx.sock");
    let token_path = dir.join("flx.token");

    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: token_path.clone(),
        profile_path: None,
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: Some("127.0.0.1:0".parse().unwrap()),
    })
    .await
    .unwrap();

    let client = DaemonClient::new(&sock_path, handle.token.clone(), Some("en".to_string()));

    // 1. status includes 6 themes, >= 200 locales, live mixed_listen, and tun_capability
    let st = client.call("status", json!({})).await;
    assert_eq!(st.code, ResponseCode::Ok);
    assert_eq!(st.facts["available_themes"].as_array().unwrap().len(), 6);
    assert!(st.facts["supported_locales_count"].as_u64().unwrap() >= 200);
    assert!(
        st.facts["mixed_listen"]
            .as_str()
            .unwrap()
            .starts_with("127.0.0.1:")
    );
    assert!(st.facts["tun_capability"]["effective_mode"].is_string());

    // 2. sysproxy.status succeeds read-only without mutating host OS
    let sp = client.call("sysproxy.status", json!({})).await;
    assert_eq!(sp.code, ResponseCode::Ok);
    assert_eq!(sp.facts["managed_active"], json!(false));
    assert_eq!(sp.facts["snapshot_present"], json!(false));

    // 3. UntrustedExternal is rejected fail-closed on sysproxy.restore (L-010)
    let untrusted = client
        .call(
            "sysproxy.restore",
            json!({
                "actor_kind": "ai",
                "actor_id": "ext",
                "trust": "untrusted_external"
            }),
        )
        .await;
    assert_eq!(untrusted.code, ResponseCode::Unauthorized);

    // 4. Trusted restore when no snapshot exists is a safe no-op returning restored=false
    let restored = client
        .call(
            "sysproxy.restore",
            json!({ "actor_kind": "human", "actor_id": "owner" }),
        )
        .await;
    assert_eq!(restored.code, ResponseCode::Ok);
    assert_eq!(restored.facts["restored"], json!(false));

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
