//! Wave 15B-Core Audit P1 Remediation Regression Suite (Zero-Mock, Negative Controls):
//! - P1-1 (L-006): `sub.remove` / `sub.refresh` preempt AI 2PC cleanly without RAM/disk split-brain
//!   and roll back atomically on `profile.json` persistence failure.
//! - P1-2 (RSI #14): `extract_canonical_host`, `parse_strict_port`, `validate_sub_url`, and
//!   `resolve_redirect_url` reject backslashes, `@` userinfo spoofing, `:0`, `:+80`, `:080`, empty `:`.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use flx_core::host::parse_strict_port;
use flx_core::{Profile, extract_canonical_host};
use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_test_daemon(tag: &str) -> (PathBuf, DaemonHandle, DaemonClient) {
    let dir = std::env::temp_dir().join(format!("flx-w15b-p1-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("flx.sock");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(10),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock_path, handle.token.clone(), Some("en".to_string()));
    (dir, handle, client)
}

async fn spawn_http_server(response_fn: impl Fn() -> String + Send + Sync + 'static) -> SocketAddr {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let f = Arc::new(response_fn);
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            let f_c = f.clone();
            tokio::spawn(async move {
                let mut req = [0u8; 1024];
                let _ = s.read(&mut req).await;
                let resp = f_c();
                let _ = s.write_all(resp.as_bytes()).await;
            });
        }
    });
    addr
}

fn ok_http(body: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[tokio::test]
async fn p1_1_sub_remove_and_refresh_preempt_ai_2pc_without_split_brain() {
    let body_a = "proxies:\n  - { name: SubA-1, type: ss, server: 198.51.100.10, port: 8388, cipher: aes-256-gcm, password: pw1 }\n";
    let body_b_v1 = "proxies:\n  - { name: SubB-1, type: ss, server: 198.51.100.20, port: 8388, cipher: aes-256-gcm, password: pw2 }\n";
    let body_b_v2 = "proxies:\n  - { name: SubB-2, type: ss, server: 198.51.100.21, port: 8388, cipher: aes-256-gcm, password: pw3 }\n";
    let addr_a = spawn_http_server(move || ok_http(body_a)).await;
    let b_ver = Arc::new(AtomicUsize::new(1));
    let b_ver_srv = b_ver.clone();
    let addr_b = spawn_http_server(move || {
        if b_ver_srv.load(Ordering::SeqCst) == 1 {
            ok_http(body_b_v1)
        } else {
            ok_http(body_b_v2)
        }
    })
    .await;

    let (dir, handle, client) = spawn_test_daemon("preempt").await;
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);

    // 1. Import grp-a and select SubA-1 in rule mode as Human.
    let f_a = client
        .call(
            "sub.fetch",
            json!({ "url": format!("http://{addr_a}/sub"), "group": "grp-a", "actor_kind": "human" }),
        )
        .await;
    assert!(f_a.ok, "sub.fetch a failed: {f_a:?}");
    let sel_a = client
        .call(
            "node.select",
            json!({ "outbound": "SubA-1", "actor_kind": "human", "reason": "pick sub a" }),
        )
        .await;
    assert!(sel_a.ok, "node.select a failed: {sel_a:?}");

    // 2. AI starts an unconfirmed 2PC mode.set("global").
    let ai_prop = client
        .call(
            "mode.set",
            json!({ "mode": "global", "actor_kind": "ai", "actor_id": "ai:agent", "reason": "ai test" }),
        )
        .await;
    assert_eq!(ai_prop.code, ResponseCode::ApprovalRequired);

    // 3. Human removes grp-a -> MUST preempt AI 2PC, restore mode="rule", fall back to "direct",
    //    and keep RAM and disk profile.json 100% consistent.
    let rm_a = client
        .call(
            "sub.remove",
            json!({ "group": "grp-a", "actor_kind": "human" }),
        )
        .await;
    assert!(rm_a.ok, "sub.remove failed: {rm_a:?}");
    assert_eq!(rm_a.facts["selected_outbound"], "direct");
    assert_eq!(rm_a.facts["switched_outbound"], true);

    let st = client.call("status", json!({})).await;
    assert_eq!(st.facts["mode"], "rule");
    assert_eq!(st.facts["selected_outbound"], "direct");
    assert!(st.facts["pending_tx"].is_null());

    let disk_prof = Profile::load_from_file(&dir.join("profile.json")).unwrap();
    assert_eq!(disk_prof.mode.as_str(), "rule");
    assert_eq!(disk_prof.selected_outbound, "direct");
    assert!(!disk_prof.nodes.iter().any(|n| n.name == "SubA-1"));

    // 4. Atomic rollback on profile.json write failure (EISDIR on rename).
    let f_b = client
        .call(
            "sub.fetch",
            json!({ "url": format!("http://{addr_b}/sub"), "group": "grp-b", "actor_kind": "human" }),
        )
        .await;
    assert!(f_b.ok);
    assert!(
        client
            .call(
                "node.select",
                json!({ "outbound": "SubB-1", "actor_kind": "human" }),
            )
            .await
            .ok
    );
    let ai_prop2 = client
        .call(
            "mode.set",
            json!({ "mode": "global", "actor_kind": "ai", "actor_id": "ai:agent2" }),
        )
        .await;
    assert_eq!(ai_prop2.code, ResponseCode::ApprovalRequired);

    let prof_path = dir.join("profile.json");
    let saved_prof_bytes = std::fs::read(&prof_path).unwrap();
    std::fs::remove_file(&prof_path).unwrap();
    std::fs::create_dir(&prof_path).unwrap();
    std::fs::write(prof_path.join("blocker"), b"x").unwrap();

    let rm_fail = client
        .call(
            "sub.remove",
            json!({ "group": "grp-b", "actor_kind": "human" }),
        )
        .await;
    assert!(!rm_fail.ok);

    let subs_after_fail = client.call("sub.list", json!({})).await;
    assert!(
        subs_after_fail.facts["subscriptions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["group"] == "grp-b")
    );
    let st_after_fail = client.call("status", json!({})).await;
    assert!(!st_after_fail.facts["pending_tx"].is_null());

    // 5. Restore profile.json and verify `sub.refresh` preempts AI 2PC cleanly without split-brain.
    std::fs::remove_dir_all(&prof_path).unwrap();
    std::fs::write(&prof_path, saved_prof_bytes).unwrap();
    b_ver.store(2, Ordering::SeqCst);

    let ref_b = client
        .call(
            "sub.refresh",
            json!({ "group": "grp-b", "actor_kind": "human" }),
        )
        .await;
    assert!(ref_b.ok, "sub.refresh failed: {ref_b:?}");
    let st_ref = client.call("status", json!({})).await;
    assert_eq!(st_ref.facts["mode"], "rule");
    assert_eq!(st_ref.facts["selected_outbound"], "SubB-2");
    assert!(st_ref.facts["pending_tx"].is_null());
    let disk_prof2 = Profile::load_from_file(&prof_path).unwrap();
    assert_eq!(disk_prof2.mode.as_str(), "rule");
    assert_eq!(disk_prof2.selected_outbound, "SubB-2");

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn p1_2_url_and_host_hardening_rejects_backslash_userinfo_and_bad_ports() {
    assert_eq!(parse_strict_port("80"), Some(80));
    assert_eq!(parse_strict_port("65535"), Some(65535));
    for bad_port in ["", "0", "080", "+80", "-80", "65536", "80a", " 80"] {
        assert_eq!(parse_strict_port(bad_port), None);
    }

    assert_eq!(
        extract_canonical_host("https://user@api.openai.com/v1/chat").unwrap(),
        "api.openai.com"
    );
    assert_eq!(
        extract_canonical_host("http://198.51.100.1:443/sub").unwrap(),
        "198.51.100.1"
    );
    for bad_target in [
        "https://api.openai.com\\evil.com/v1",
        "http://127.0.0.1\\@198.51.100.1/sub",
        "http://a@b@198.51.100.1/sub",
        "http://198.51.100.1:0/sub",
        "http://198.51.100.1:+80/sub",
        "http://198.51.100.1:/sub",
        "http://198.51.100.1:080/sub",
        "http://[::1]:0/",
        "http://[::1]:+443/",
    ] {
        assert!(extract_canonical_host(bad_target).is_err());
    }

    let redir_addr = spawn_http_server(|| {
        "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1\\@198.51.100.1/sub\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            .to_string()
    })
    .await;
    let (dir, handle, client) = spawn_test_daemon("url").await;
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);

    let redir_url = format!("http://{redir_addr}/start");
    for bad_url in [
        "http://127.0.0.1\\@198.51.100.1/sub",
        "http://user:pass@198.51.100.1/sub",
        "https://trusted.example@198.51.100.1/sub",
        "http://198.51.100.1:0/sub",
        "http://198.51.100.1:+80/sub",
        "http://198.51.100.1:080/sub",
        "http://198.51.100.1:/sub",
        redir_url.as_str(),
    ] {
        let resp = client
            .call(
                "sub.fetch",
                json!({ "url": bad_url, "group": "bad", "actor_kind": "human" }),
            )
            .await;
        assert_eq!(resp.code, ResponseCode::InvalidArgument, "url={bad_url}");
    }

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
