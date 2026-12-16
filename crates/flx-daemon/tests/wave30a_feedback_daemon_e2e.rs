//! Wave 30A zero-mock daemon E2E tests:
//! real 0600 UDS daemon, real local HTTP TCP relay listener, consent gate negative controls,
//! live node/sub host redaction, crash-notice send-and-clear, and local-only friction ring.

use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::{
    CrashNoticeDraft, FEEDBACK_SCHEMA_VERSION, FeedbackSanitizer, OutboundNode, OutboundProtocol,
    SubscriptionMeta,
};
use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Mutex;

fn unique_temp_dir(label: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "flx-wave30a-daemon-{label}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

struct LocalRelayCapture {
    url: String,
    hit_count: Arc<AtomicUsize>,
    captured_requests: Arc<Mutex<Vec<String>>>,
    task: tokio::task::JoinHandle<()>,
}

async fn spawn_local_relay_server() -> LocalRelayCapture {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hit_count = Arc::new(AtomicUsize::new(0));
    let captured_requests = Arc::new(Mutex::new(Vec::new()));
    let hits_bg = Arc::clone(&hit_count);
    let cap_bg = Arc::clone(&captured_requests);

    let task = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let hits = Arc::clone(&hits_bg);
            let cap = Arc::clone(&cap_bg);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 32 * 1024];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let raw = String::from_utf8_lossy(&buf[..n]).to_string();
                hits.fetch_add(1, Ordering::SeqCst);
                cap.lock().await.push(raw);
                let body = r#"{"id":"relay_ok_01","tracking_url":"https://github.com/flx-network/flx/discussions/42"}"#;
                let resp = format!(
                    "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            });
        }
    });

    LocalRelayCapture {
        url: format!("http://{addr}/v1/submit"),
        hit_count,
        captured_requests,
        task,
    }
}

#[tokio::test]
async fn daemon_feedback_preview_strips_live_nodes_and_subs_and_enforces_consent_gate() {
    let dir = unique_temp_dir("preview-consent");
    let relay = spawn_local_relay_server().await;
    let handle = start_daemon(DaemonConfig {
        socket_path: dir.join("flx.sock"),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(3600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    handle
        .runtime
        .feedback
        .set_allow_loopback_relay_for_test(true);

    // Seed live sensitive node & subscription in DaemonRuntime
    let mut opts = std::collections::BTreeMap::new();
    opts.insert("sni".to_string(), "sni-secret.myvpn.example".to_string());
    let node = OutboundNode::new(
        "HK-Secret-Node",
        OutboundProtocol::Vless,
        "hk-edge-secret.myvpn.example",
        443,
        None,
        opts,
    );
    let _ = handle
        .control_plane
        .import_nodes(&flx_core::Actor::Human("owner".into()), vec![node], "test")
        .await;
    let sub = SubscriptionMeta::new(
        "default",
        "https://sub.private-airport.example/client?token=live_sub_secret_77",
        1,
        None,
        0,
        0,
    )
    .unwrap();
    handle.runtime.subscriptions.write().await.push(sub);

    let client = DaemonClient::new(&handle.socket_path, handle.token.clone(), None);

    // 1. Preview strips live node server, SNI, subscription URL, IP, and local path
    let pv = client
        .call(
            "feedback.preview",
            json!({
                "kind": "bug",
                "summary": "Failed connecting via hk-edge-secret.myvpn.example sni-secret.myvpn.example https://sub.private-airport.example/client?token=live_sub_secret_77 from 203.0.113.88 /Users/alice_dev/flx"
            }),
        )
        .await;
    assert_eq!(pv.code, ResponseCode::Ok);
    assert_eq!(pv.facts["schema"], FEEDBACK_SCHEMA_VERSION);
    assert_eq!(pv.facts["outbound_sent"], false);
    assert_eq!(pv.facts["preview"]["payload"]["redaction_verified"], true);
    let pv_text = serde_json::to_string(&pv.facts).unwrap();
    for leak in [
        "hk-edge-secret.myvpn.example",
        "sni-secret.myvpn.example",
        "private-airport.example",
        "live_sub_secret_77",
        "203.0.113.88",
        "alice_dev",
    ] {
        assert!(!pv_text.contains(leak), "preview leaked '{leak}'");
    }

    // 2. Negative control: user_consented=false MUST fail with UNAUTHORIZED and hit relay 0 times
    let denied = client
        .call(
            "feedback.submit",
            json!({
                "user_consented": false,
                "channel": "anonymous-relay",
                "relay_url": relay.url,
                "summary": "should never leave device"
            }),
        )
        .await;
    assert!(!denied.ok);
    assert_eq!(denied.code, ResponseCode::Unauthorized);
    assert_eq!(relay.hit_count.load(Ordering::SeqCst), 0);

    // 3. Negative control: missing user_consented MUST fail with UNAUTHORIZED
    let missing = client
        .call(
            "feedback.submit",
            json!({
                "channel": "anonymous-relay",
                "relay_url": relay.url,
                "summary": "missing consent must fail"
            }),
        )
        .await;
    assert!(!missing.ok);
    assert_eq!(missing.code, ResponseCode::Unauthorized);
    assert_eq!(relay.hit_count.load(Ordering::SeqCst), 0);

    // 4. Positive control: user_consented=true posts sanitized compact JSON to real local relay
    let sent = client
        .call(
            "feedback.submit",
            json!({
                "user_consented": true,
                "channel": "anonymous-relay",
                "relay_url": relay.url,
                "summary": "DNS stall on hk-edge-secret.myvpn.example 203.0.113.88"
            }),
        )
        .await;
    assert!(sent.ok);
    assert_eq!(sent.code, ResponseCode::Ok);
    assert_eq!(sent.facts["outbound_sent"], true);
    assert_eq!(sent.facts["relay_outcome"]["http_status"], 201);
    assert_eq!(sent.facts["relay_outcome"]["response_id"], "relay_ok_01");
    assert_eq!(relay.hit_count.load(Ordering::SeqCst), 1);

    let reqs = relay.captured_requests.lock().await;
    let raw_req = &reqs[0];
    assert!(raw_req.starts_with("POST /v1/submit HTTP/1.1"));
    assert!(!raw_req.to_ascii_lowercase().contains("authorization:"));
    assert!(!raw_req.to_ascii_lowercase().contains("cookie:"));
    assert!(!raw_req.contains("hk-edge-secret.myvpn.example"));
    assert!(!raw_req.contains("203.0.113.88"));
    let body_str = raw_req.split_once("\r\n\r\n").unwrap().1;
    let body_json: Value = serde_json::from_str(body_str).unwrap();
    assert_eq!(body_json["schema"], FEEDBACK_SCHEMA_VERSION);
    assert_eq!(body_json["redaction_verified"], true);

    // 5. Local-bundle, github-url, mailto channels succeed without touching relay
    for ch in ["local-bundle", "github-url", "mailto", "dry-run"] {
        let res = client
            .call(
                "feedback.submit",
                json!({
                    "user_consented": true,
                    "channel": ch,
                    "summary": "Channel check"
                }),
            )
            .await;
        assert!(res.ok, "channel {ch} failed");
        assert_eq!(res.facts["outbound_sent"], false);
    }
    assert_eq!(relay.hit_count.load(Ordering::SeqCst), 1);

    relay.task.abort();
    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn daemon_crash_recovery_consent_clear_and_local_friction_ring() {
    let dir = unique_temp_dir("crash-friction");
    let relay = spawn_local_relay_server().await;
    let handle = start_daemon(DaemonConfig {
        socket_path: dir.join("flx.sock"),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(3600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    handle
        .runtime
        .feedback
        .set_allow_loopback_relay_for_test(true);

    // Record a sanitized crash notice atomically on disk
    handle
        .runtime
        .feedback
        .crash_store
        .lock()
        .unwrap()
        .record_crash(
            &CrashNoticeDraft {
                app_version: "0.14.2".into(),
                commit: "dde5f68".into(),
                os: "macOS 15.3 (arm64)".into(),
                module: "flx-daemon::dns".into(),
                error_code: "PANIC_DNS_RING".into(),
                exit_code: Some(101),
                stack_summary: "at /Users/alice_dev/flx/dns.rs:99 peer 198.51.100.12".into(),
            },
            &FeedbackSanitizer::default(),
        )
        .unwrap();

    let client = DaemonClient::new(&handle.socket_path, handle.token.clone(), None);

    // Read-only pending check does not clear or send
    let pending = client.call("feedback.crash_pending", json!({})).await;
    assert_eq!(pending.code, ResponseCode::Ok);
    assert_eq!(pending.facts["has_pending"], true);
    assert_eq!(pending.facts["outbound_sent"], false);
    assert_eq!(relay.hit_count.load(Ordering::SeqCst), 0);

    // Consented submit from pending crash sends to relay and clears file immediately
    let submitted = client
        .call(
            "feedback.submit",
            json!({
                "user_consented": true,
                "from_pending_crash": true,
                "channel": "anonymous-relay",
                "relay_url": relay.url
            }),
        )
        .await;
    assert_eq!(submitted.code, ResponseCode::Ok);
    assert_eq!(submitted.facts["outbound_sent"], true);
    assert_eq!(submitted.facts["pending_crash_cleared"], true);
    assert_eq!(relay.hit_count.load(Ordering::SeqCst), 1);

    let after = client.call("feedback.crash_pending", json!({})).await;
    assert_eq!(after.facts["has_pending"], false);

    // Record another crash notice and test explicit dismiss
    handle
        .runtime
        .feedback
        .crash_store
        .lock()
        .unwrap()
        .record_crash(
            &CrashNoticeDraft {
                module: "flx-daemon".into(),
                error_code: "SIGABRT".into(),
                ..CrashNoticeDraft::default()
            },
            &FeedbackSanitizer::default(),
        )
        .unwrap();
    let dismissed = client.call("feedback.crash_dismiss", json!({})).await;
    assert_eq!(dismissed.code, ResponseCode::Ok);
    assert_eq!(dismissed.facts["dismissed"], true);
    assert_eq!(dismissed.facts["has_pending"], false);

    // AI/CLI friction ring: strictly local, bounded <= 256, zero outbound traffic
    for i in 0..260u32 {
        let fr = client
            .call(
                "feedback.report_friction",
                json!({
                    "actor_kind": "ai",
                    "tool_or_cmd": "flx_intent_connect",
                    "category": "timeout",
                    "error_code": "E_TIMEOUT",
                    "latency_ms": 2500,
                    "retry_count": 2,
                    "summary": format!("retry #{i} failed via 203.0.113.55")
                }),
            )
            .await;
        assert_eq!(fr.code, ResponseCode::Ok);
        assert_eq!(fr.facts["recorded"], true);
        assert_eq!(fr.facts["outbound_sent"], false);
    }
    let listed = client
        .call("feedback.report_friction", json!({ "list_only": true }))
        .await;
    assert_eq!(listed.code, ResponseCode::Ok);
    assert_eq!(listed.facts["ring_len"], 256);
    assert_eq!(listed.facts["ring_capacity"], 256);
    assert_eq!(listed.facts["outbound_sent"], false);
    assert_eq!(listed.facts["clusters"][0]["hits"], 256);
    assert!(
        !serde_json::to_string(&listed.facts)
            .unwrap()
            .contains("203.0.113.55")
    );
    assert_eq!(relay.hit_count.load(Ordering::SeqCst), 1);

    relay.task.abort();
    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
