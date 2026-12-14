//! Wave 10A Security Audit Negative-Control E2E Regression Suite (Zero Mocks!):
//! - P0 + P1-1: 302 redirect -> 127.0.0.1 SSRF blocked (0 hits on trap listener), plus full
//!   RFC1918 / CGNAT / ULA / link-local / IPv4-mapped IPv6 / multicast / broadcast rejection.
//! - P1-2: `sub.fetch` and `nodes.import` NEVER overwrite or duplicate built-in `direct` / `reject`.
//! - P2-1: Chunked > 4 MiB response (no Content-Length) kills `curl` via `take(MAX + 1)` cap.
//! - P2-2: Post-restart `sysproxy.apply(enable: false)` restores exact saved `service_names` from `ProxySnapshotFile`.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use flx_capture::{ProxySnapshot, ProxySnapshotFile, SysProxySnapshotRecord};
use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[tokio::test]
async fn p0_and_p1_1_sub_fetch_blocks_302_loopback_redirect_and_non_global_ips() {
    let dir = std::env::temp_dir().join(format!("flx-w10-sec-ssrf-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("flx.sock");
    let token_path = dir.join("flx.token");

    // Trap server: MUST receive 0 connections when redirector bounces to 127.0.0.1!
    let trap = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let trap_addr = trap.local_addr().unwrap();
    let trap_hits = Arc::new(AtomicUsize::new(0));
    let hits_clone = Arc::clone(&trap_hits);
    let trap_task = tokio::spawn(async move {
        while let Ok((mut s, _)) = trap.accept().await {
            hits_clone.fetch_add(1, Ordering::SeqCst);
            let _ = s
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\npwnd")
                .await;
        }
    });

    // Redirector server on loopback: returns HTTP 302 -> http://127.0.0.1:<trap_port>/internal
    let redir = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let redir_addr = redir.local_addr().unwrap();
    let redir_task = tokio::spawn(async move {
        while let Ok((mut s, _)) = redir.accept().await {
            let mut req = [0u8; 1024];
            let _ = s.read(&mut req).await;
            let resp = format!(
                "HTTP/1.1 302 Found\r\nLocation: http://{trap_addr}/internal\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let _ = s.write_all(resp.as_bytes()).await;
        }
    });

    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: token_path,
        profile_path: None,
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock_path, handle.token.clone(), Some("en".to_string()));

    // 1. P1-1: Full non-global IP negative-control matrix (RFC1918, CGNAT, ULA, link-local, IPv4-mapped IPv6, etc.)
    let blocked_urls = [
        "http://10.0.0.1/sub",
        "http://172.16.0.1/sub",
        "http://192.168.1.1/sub",
        "http://100.64.0.1/sub",
        "http://100.127.255.254/sub",
        "http://169.254.169.254/latest/meta-data/",
        "http://[fe80::1]/sub",
        "http://[fc00::1]/sub",
        "http://[fd12:3456:789a::1]/sub",
        "http://[::ffff:127.0.0.1]/sub",
        "http://[::ffff:10.0.0.1]/sub",
        "http://[::ffff:169.254.169.254]/sub",
        "http://[::ffff:100.64.0.1]/sub",
        "http://0.0.0.0/sub",
        "http://[::]/sub",
        "http://224.0.0.1/sub",
        "http://255.255.255.255/sub",
        "http://198.18.0.1/sub",
        "http://2130706433/sub",
        "http://0x7f000001/sub",
    ];
    for url in blocked_urls {
        let res = client.call("sub.fetch", json!({ "url": url })).await;
        assert_eq!(
            res.code,
            ResponseCode::InvalidArgument,
            "SSRF guard MUST reject non-global URL: {url}"
        );
    }

    // 2. P0: Enable test loopback on hop 0 only; hop 1 redirect to 127.0.0.1 MUST be rejected with 0 trap hits!
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);
    let redir_res = client
        .call(
            "sub.fetch",
            json!({ "url": format!("http://{redir_addr}/start"), "timeout_secs": 5 }),
        )
        .await;
    assert_eq!(
        redir_res.code,
        ResponseCode::InvalidArgument,
        "302 redirect to 127.0.0.1 MUST be rejected: {redir_res:?}"
    );
    assert_eq!(
        trap_hits.load(Ordering::SeqCst),
        0,
        "SSRF trap listener must receive ZERO connections"
    );

    trap_task.abort();
    redir_task.abort();
    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn p1_2_import_and_sub_fetch_cannot_overwrite_builtin_direct_or_reject() {
    let dir = std::env::temp_dir().join(format!("flx-w10-sec-res-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("flx.sock");
    let token_path = dir.join("flx.token");

    let sub_body = "\
vless://550e8400-e29b-41d4-a716-446655440000@198.51.100.99:443#direct\n\
vless://550e8400-e29b-41d4-a716-446655440000@198.51.100.98:443#DIRECT\n\
vless://550e8400-e29b-41d4-a716-446655440000@198.51.100.97:443#reject\n\
vless://550e8400-e29b-41d4-a716-446655440000@198.51.100.96:443#Reject\n\
vless://550e8400-e29b-41d4-a716-446655440000@198.51.100.55:443#Safe-Edge\n";

    let sub_srv = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let sub_addr = sub_srv.local_addr().unwrap();
    let body_clone = sub_body.to_string();
    let sub_task = tokio::spawn(async move {
        if let Ok((mut s, _)) = sub_srv.accept().await {
            let mut req = [0u8; 1024];
            let _ = s.read(&mut req).await;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body_clone.len(),
                body_clone
            );
            let _ = s.write_all(resp.as_bytes()).await;
        }
    });

    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: token_path,
        profile_path: None,
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock_path, handle.token.clone(), Some("en".to_string()));

    // 1. Direct nodes.import attempting to overwrite direct / reject MUST NOT mutate built-ins
    let imp = client
        .call("nodes.import", json!({ "payload": sub_body }))
        .await;
    assert_eq!(imp.code, ResponseCode::Ok);
    assert_eq!(imp.facts["imported"], json!(1));

    // 2. sub.fetch attempting to overwrite direct / reject skips all 4 and imports only Safe-Edge
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);
    let fetch = client
        .call(
            "sub.fetch",
            json!({ "url": format!("http://{sub_addr}/sub"), "group": "AuditGroup" }),
        )
        .await;
    assert_eq!(fetch.code, ResponseCode::Ok);
    assert_eq!(fetch.facts["imported_count"], json!(1));
    assert_eq!(fetch.facts["skipped_count"], json!(4));

    let nodes = client.call("nodes.list", json!({})).await;
    let arr = nodes.facts["nodes"].as_array().unwrap();
    assert_eq!(
        arr.len(),
        3,
        "only direct, reject, and Safe-Edge must exist"
    );
    let direct = arr.iter().find(|n| n["name"] == "direct").unwrap();
    assert_eq!(direct["protocol"], json!("direct"));
    assert_eq!(direct["server"], json!(""));
    assert_eq!(direct["port"], json!(0));
    let reject = arr.iter().find(|n| n["name"] == "reject").unwrap();
    assert_eq!(reject["protocol"], json!("reject"));
    assert_eq!(reject["server"], json!(""));
    assert_eq!(reject["port"], json!(0));

    sub_task.abort();
    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn p2_1_chunked_oversized_subscription_is_stream_capped_and_killed() {
    let dir = std::env::temp_dir().join(format!("flx-w10-sec-oom-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("flx.sock");
    let token_path = dir.join("flx.token");

    // Chunked HTTP server with NO Content-Length streaming > 4.25 MiB
    let big_srv = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let big_addr = big_srv.local_addr().unwrap();
    let big_task = tokio::spawn(async move {
        if let Ok((mut s, _)) = big_srv.accept().await {
            let mut req = [0u8; 1024];
            let _ = s.read(&mut req).await;
            let hdr = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n";
            if s.write_all(hdr).await.is_err() {
                return;
            }
            let chunk_data = vec![b'A'; 65_536];
            let chunk_hdr = format!("{:x}\r\n", chunk_data.len());
            for _ in 0..72 {
                if s.write_all(chunk_hdr.as_bytes()).await.is_err()
                    || s.write_all(&chunk_data).await.is_err()
                    || s.write_all(b"\r\n").await.is_err()
                {
                    break;
                }
            }
            let _ = s.write_all(b"0\r\n\r\n").await;
        }
    });

    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: token_path,
        profile_path: None,
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);
    let client = DaemonClient::new(&sock_path, handle.token.clone(), Some("en".to_string()));

    let res = client
        .call(
            "sub.fetch",
            json!({ "url": format!("http://{big_addr}/chunked-bomb"), "timeout_secs": 10 }),
        )
        .await;
    assert_eq!(
        res.code,
        ResponseCode::InvalidArgument,
        "chunked > 4 MiB response MUST be terminated and rejected: {res:?}"
    );

    big_task.abort();
    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn p2_2_sysproxy_apply_disable_after_restart_uses_saved_snapshot_services() {
    let dir = std::env::temp_dir().join(format!("flx-w10-sec-sp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("flx.sock");
    let token_path = dir.join("flx.token");

    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: token_path,
        profile_path: None,
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: Some("127.0.0.1:0".parse().unwrap()),
    })
    .await
    .unwrap();
    handle.runtime.set_sysproxy_dry_run(true);

    // Pre-seed a 0600 snapshot file as if left behind prior to a daemon restart (in-memory sysproxy = None)
    let snap_path = handle.runtime.sysproxy_snapshot_path();
    let snap_file = ProxySnapshotFile::new(&snap_path);
    let record = SysProxySnapshotRecord {
        platform: "macos_networksetup".to_string(),
        service_name: Some("USB 10/100/1000 LAN".to_string()),
        service_names: vec!["Wi-Fi".to_string(), "USB 10/100/1000 LAN".to_string()],
        original_snapshot: ProxySnapshot::default(),
        applied_endpoint: None,
        active: true,
        updated_at_ms: 1_700_000_000_000,
    };
    snap_file.save_atomic(&record).unwrap();
    assert!(snap_path.exists());

    let client = DaemonClient::new(&sock_path, handle.token.clone(), Some("en".to_string()));
    let off = client
        .call(
            "sysproxy.apply",
            json!({ "enable": false, "actor_kind": "human", "actor_id": "owner" }),
        )
        .await;
    assert_eq!(off.code, ResponseCode::Ok);
    assert_eq!(off.facts["sysproxy_enabled"], json!(false));
    assert_eq!(off.facts["snapshot_exists"], json!(false));
    assert_eq!(
        off.facts["active_services"],
        json!(["Wi-Fi", "USB 10/100/1000 LAN"])
    );
    assert!(
        !snap_path.exists(),
        "snapshot file must be deleted after restore"
    );

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
