//! Wave 22 Zero-Mock Hardening & Conflict Diagnostics Regression Suite (flx-daemon):
//! - P1-4: Daemon shutdown via watch::channel closes idle UDS client connections cleanly
//! - P2-1: sub_fetch blocks ASCII control bytes (< 0x20, 0x7f) and disables curl URL globbing (-g)
//! - P2-6: WebShareHandle stop closes idle unauthenticated TCP connections promptly
//! - Wave 22: `diagnostics.conflicts` RPC & `heal.status` read-only `conflict_summary` (zero token leak)

use std::fs;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_daemon::{DaemonConfig, WebShareHandle, WebShareMode, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UnixStream};

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let short: String = tag.chars().take(6).collect();
    let dir = std::env::temp_dir().join(format!(
        "f22-{short}-{:x}-{:x}",
        std::process::id(),
        nanos & 0xffff_ffff
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn assert_closed(res: std::io::Result<usize>) {
    assert!(
        matches!(res, Ok(0))
            || matches!(
                res,
                Err(ref e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::BrokenPipe
                    )
            ),
        "expected EOF/ConnectionReset on shutdown, got {res:?}"
    );
}

#[tokio::test]
async fn p1_4_daemon_watch_shutdown_closes_open_idle_uds_client() {
    let dir = temp_dir("uds-shutdown");
    let sock = dir.join("flx.sock");
    let tok = dir.join("flx.token");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok,
        profile_path: None,
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(3600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();

    let mut idle_uds = UnixStream::connect(&sock).await.unwrap();
    tokio::time::sleep(Duration::from_millis(30)).await;

    handle.shutdown().await;

    let mut buf = [0u8; 8];
    let res = tokio::time::timeout(Duration::from_secs(2), idle_uds.read(&mut buf))
        .await
        .expect("idle UDS client must observe EOF promptly on daemon shutdown");
    assert_closed(res);

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn p2_1_sub_fetch_rejects_control_chars_and_disables_curl_globbing() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv = tokio::spawn(async move {
        let mut req_count = 0usize;
        while let Ok((mut s, _)) = listener.accept().await {
            req_count += 1;
            let mut buf = [0u8; 2048];
            let _ = s.read(&mut buf).await;
            let body = "vless://11111111-1111-1111-1111-111111111111@203.0.113.20:443?security=tls#US-GlobOff-01\n";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = s.write_all(resp.as_bytes()).await;
            let _ = s.shutdown().await;
            if req_count >= 1 {
                break;
            }
        }
        req_count
    });

    let dir = temp_dir("sub-globoff");
    let sock = dir.join("flx.sock");
    let tok = dir.join("flx.token");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok,
        profile_path: None,
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(3600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);
    let client = flx_daemon::DaemonClient::new(&sock, handle.token.clone(), None);

    for bad_url in [
        format!("http://{addr}/sub?x=\x07"),
        format!("http://{addr}/sub?x=\x1b"),
        format!("http://{addr}/sub?x=\x7f"),
    ] {
        let resp = client
            .call(
                "sub.fetch",
                json!({ "url": bad_url, "actor_kind": "human" }),
            )
            .await;
        assert_eq!(resp.code, ResponseCode::InvalidArgument);
    }

    let glob_url = format!("http://{addr}/sub?set={{a,b}}");
    let ok = client
        .call(
            "sub.fetch",
            json!({ "url": glob_url, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(ok.code, ResponseCode::Ok, "resp={ok:?}");
    let count = srv.await.unwrap();
    assert_eq!(count, 1, "curl -g must not expand {{a,b}} into 2 requests");

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn p2_6_web_share_stop_terminates_idle_unauthenticated_tcp_conn() {
    let dir = temp_dir("webshare-shutdown");
    fs::write(dir.join("file.bin"), b"wave22-ok").unwrap();
    let (mut ws, created) = WebShareHandle::start(
        dir.clone(),
        WebShareMode::Download,
        Some("file.bin".into()),
        30,
        false,
    )
    .await
    .unwrap();

    let mut idle = TcpStream::connect(created.listen_addr).await.unwrap();
    tokio::time::sleep(Duration::from_millis(30)).await;

    ws.stop("test_stop").await;

    let mut buf = [0u8; 8];
    let res = tokio::time::timeout(Duration::from_secs(2), idle.read(&mut buf))
        .await
        .expect("idle WebShare connection must close promptly on stop()");
    assert_closed(res);

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave22_diagnostics_conflicts_rpc_and_heal_status_summary_zero_token_leak() {
    let dir = temp_dir("conflict-rpc");
    let sock = dir.join("flx.sock");
    let tok = dir.join("flx.token");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok,
        profile_path: None,
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(3600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = flx_daemon::DaemonClient::new(&sock, handle.token.clone(), None);

    let clean_diag = client.call("diagnostics.conflicts", json!({})).await;
    assert_eq!(clean_diag.code, ResponseCode::Ok);
    assert_eq!(clean_diag.facts["summary"]["clean"], json!(true));
    assert_eq!(clean_diag.facts["summary"]["total_conflicts"], json!(0));

    let r1 = client
        .call(
            "rules.set",
            json!({
                "id": "r-broad",
                "condition": { "type": "domain_suffix", "domain": "openai.com" },
                "outbound": "direct",
                "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(r1.code, ResponseCode::Ok, "r1={r1:?}");
    let r2 = client
        .call(
            "rules.set",
            json!({
                "id": "r-shadowed",
                "condition": { "type": "domain_suffix", "domain": "api.openai.com" },
                "outbound": "Missing-Node-X",
                "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(r2.code, ResponseCode::Ok, "r2={r2:?}");

    let secret_tok = "RPC_SECRET_TOKEN_XYZ789";
    let dup_url = format!("https://feed.example.test/sub?token={secret_tok}");
    {
        let mut subs = handle.runtime.subscriptions.write().await;
        subs.push(flx_core::SubscriptionMeta::new("grp-a", &dup_url, 0, None, 100, 3600).unwrap());
        subs.push(flx_core::SubscriptionMeta::new("grp-b", &dup_url, 0, None, 100, 3600).unwrap());
    }

    let diag = client.call("diagnostics.conflicts", json!({})).await;
    assert_eq!(diag.code, ResponseCode::Ok);
    assert_eq!(diag.facts["summary"]["clean"], json!(false));
    assert!(
        diag.facts["summary"]["rule_conflict_count"]
            .as_u64()
            .unwrap()
            >= 2
    );
    assert!(
        diag.facts["summary"]["subscription_conflict_count"]
            .as_u64()
            .unwrap()
            >= 1
    );

    let serialized = serde_json::to_string(&diag).unwrap();
    assert!(!serialized.contains(secret_tok));
    assert!(!serialized.contains("token="));

    let hs = client.call("heal.status", json!({})).await;
    assert_eq!(hs.code, ResponseCode::Ok);
    assert_eq!(hs.facts["conflict_summary"]["clean"], json!(false));
    assert_eq!(
        hs.facts["conflict_summary"]["total_conflicts"],
        diag.facts["summary"]["total_conflicts"]
    );
    assert!(hs.facts.get("circuit_open_count").is_some());

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
