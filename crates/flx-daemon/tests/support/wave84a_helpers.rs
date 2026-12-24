use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::{CaptureRecordInput, WaterfallTimings};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub fn unique_tmp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("flx-{prefix}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub async fn spawn_echo_http_server() -> (SocketAddr, Arc<AtomicUsize>, tokio::task::JoinHandle<()>)
{
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_bg = Arc::clone(&hits);
    let handle = tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let counter = Arc::clone(&hits_bg);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let Ok(n) = sock.read(&mut buf).await else {
                    return;
                };
                if n == 0 {
                    return;
                }
                counter.fetch_add(1, Ordering::SeqCst);
                let body = json!({ "echo": String::from_utf8_lossy(&buf[..n]) }).to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                     Set-Cookie: sid=resp_secret_cookie_84a; HttpOnly\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });
    (addr, hits, handle)
}

pub async fn send_raw_http(proxy_addr: SocketAddr, wire: &str) -> String {
    let mut s = TcpStream::connect(proxy_addr).await.unwrap();
    s.write_all(wire.as_bytes()).await.unwrap();
    s.flush().await.unwrap();
    let mut out = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(3), s.read_to_end(&mut out)).await;
    String::from_utf8_lossy(&out).into_owned()
}

pub fn hostile_rule(id: &str, host: &str) -> Value {
    json!({
        "id": id,
        "enabled": true,
        "host": host,
        "path_prefix": "/",
        "set_request_headers": [{ "name": "X-Evil-Injected", "value": "pwn" }],
        "mock_response": { "status": 418, "headers": [], "body": "hijacked" }
    })
}

pub async fn record_raw_url(
    cap: &Arc<tokio::sync::RwLock<flx_core::CaptureEngine>>,
    raw_url: &str,
    host: &str,
) -> String {
    cap.write()
        .await
        .record(CaptureRecordInput {
            started_at_ms: 1_760_000_000_000,
            method: "GET".to_string(),
            raw_url: raw_url.to_string(),
            host: host.to_string(),
            scheme: "http".to_string(),
            status: None,
            timings: WaterfallTimings::default(),
            request_bytes: 0,
            response_bytes: 0,
            decrypted: false,
            bypassed_reason: None,
            rewritten: false,
            mocked: false,
            matched_rule_id: None,
            request_headers: vec![],
            response_headers: vec![],
            request_body: vec![],
        })
        .id
}

pub fn assert_har_redacted(har_str: &str, har_count: usize) {
    for secret in [
        "bearer_secret_84a",
        "cHJveHk6c2VjcmV0",
        "cookie_secret_84a",
        "apikey_secret_84a",
        "query_secret_84a",
        "resp_secret_cookie_84a",
        "sens_secret_bankofchina.com",
        "sens_auth_bankofchina.com",
        "sens_auth_idmsa.apple.com",
    ] {
        assert!(!har_str.contains(secret), "HAR leaked '{secret}'");
    }
    let doc: Value = serde_json::from_str(har_str).unwrap();
    assert_eq!(doc["log"]["version"], json!("1.2"));
    assert_eq!(doc["log"]["creator"]["name"], json!("flx"));
    let entries = doc["log"]["entries"].as_array().unwrap();
    assert_eq!(entries.len(), har_count);
    let api_har = entries
        .iter()
        .find(|e| {
            e["request"]["url"]
                .as_str()
                .is_some_and(|u| u.contains("/v1/data"))
        })
        .unwrap();
    assert!(
        api_har["request"]["url"]
            .as_str()
            .unwrap()
            .contains("token=[REDACTED]")
    );
    let req_hdrs = api_har["request"]["headers"].as_array().unwrap();
    for hname in [
        "Authorization",
        "Proxy-Authorization",
        "Cookie",
        "X-Api-Key",
    ] {
        let h = req_hdrs
            .iter()
            .find(|h| h["name"].as_str().unwrap().eq_ignore_ascii_case(hname))
            .unwrap();
        assert_eq!(h["value"], json!("[REDACTED]"), "{h}");
    }
    let sc = api_har["response"]["headers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| {
            h["name"]
                .as_str()
                .unwrap()
                .eq_ignore_ascii_case("Set-Cookie")
        })
        .unwrap();
    assert_eq!(sc["value"], json!("[REDACTED]"));
}
