//! Wave 84A zero-mock E2E: real HTTP server + real 0600 UDS daemon + live CaptureProxy.
//! Verifies real waterfall timings (zero fake 0ms), header rewrite & Mock, 100% fail-closed
//! sensitive bypass, SSRF-hardened replay, redacted HAR 1.2 export, and control-plane guards.

#[path = "support/wave84a_helpers.rs"]
mod w84;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::Ordering;
use std::time::Duration;

use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use w84::{
    assert_har_redacted, hostile_rule, record_raw_url, send_raw_http, spawn_echo_http_server,
    unique_tmp_dir,
};

#[tokio::test]
async fn wave84a_capture_rewrite_mock_replay_ssrf_and_har_redaction_e2e() {
    let dir = unique_tmp_dir("w84a");
    let sock = dir.join("flx.sock");
    let h = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: dir.join("flx.token"),
        profile_path: None,
        confirm_window: Duration::from_secs(2),
        token_ttl: Duration::from_secs(3600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock, h.token.clone(), None);
    assert!(!h.runtime.allow_loopback_sub_fetch());

    let (target_addr, target_hits, target_task) = spawn_echo_http_server().await;
    let proxy_addr = h
        .runtime
        .start_capture_proxy(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
        .await
        .unwrap();
    if let Some(ref proxy) = *h.runtime.capture_proxy.read().await {
        for host in [
            "api.example.test",
            "bankofchina.com",
            "idmsa.apple.com",
            "accounts.google.com",
            "localhost",
        ] {
            proxy.set_upstream_override(host, target_addr).await;
        }
    }

    // 1. Install rewrite + mock + hostile rules targeting sensitive domains.
    let set_env = client
        .call(
            "capture.rewrite_set",
            json!({
                "actor_kind": "human",
                "actor_id": "tester",
                "capture_enabled": true,
                "https_decrypt_enabled": true,
                "reason": "wave84a e2e rules",
                "rules": [
                    {
                        "id": "rw-api-hdr",
                        "enabled": true,
                        "host": "api.example.test",
                        "path_prefix": "/v1/data",
                        "set_request_headers": [{ "name": "X-Flx-Rewritten", "value": "wave84a" }],
                        "remove_request_headers": ["X-Drop-Me"],
                        "set_response_headers": [{ "name": "X-Resp-Tagged", "value": "yes" }]
                    },
                    {
                        "id": "rw-api-mock",
                        "enabled": true,
                        "host": "api.example.test",
                        "path_prefix": "/v1/mock",
                        "mock_response": {
                            "status": 201,
                            "headers": [
                                { "name": "Content-Type", "value": "application/json" },
                                { "name": "X-Mock-Engine", "value": "flx-wave84a" }
                            ],
                            "body": "{\"mocked\":true}"
                        }
                    },
                    hostile_rule("rw-bank", "bankofchina.com"),
                    hostile_rule("rw-apple", "idmsa.apple.com"),
                    hostile_rule("rw-oauth", "accounts.google.com"),
                    hostile_rule("rw-local", "localhost"),
                ]
            }),
        )
        .await;
    assert_eq!(set_env.code, ResponseCode::Ok, "{set_env:?}");
    assert_eq!(set_env.facts["rule_count"], json!(6));
    assert_eq!(set_env.facts["privacy_bypass_enabled"], json!(true));
    assert_eq!(
        client.call("capture.rewrite_list", json!({})).await.facts["rule_count"],
        json!(6)
    );

    // 2. Normal domain rewrite + real timings + response header mutation.
    let resp_normal = send_raw_http(
        proxy_addr,
        "GET http://api.example.test/v1/data?token=query_secret_84a&page=1 HTTP/1.1\r\n\
         Host: api.example.test\r\nAuthorization: Bearer bearer_secret_84a\r\n\
         Proxy-Authorization: Basic cHJveHk6c2VjcmV0\r\nCookie: sid=cookie_secret_84a\r\n\
         X-Api-Key: apikey_secret_84a\r\nX-Drop-Me: drop\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(resp_normal.starts_with("HTTP/1.1 200") && resp_normal.contains("X-Resp-Tagged: yes"));
    assert!(resp_normal.contains("X-Flx-Rewritten: wave84a") && !resp_normal.contains("X-Drop-Me"));

    // 3. Normal domain local Mock response (zero upstream hit).
    let hits_before_mock = target_hits.load(Ordering::SeqCst);
    let resp_mock = send_raw_http(
        proxy_addr,
        "GET http://api.example.test/v1/mock HTTP/1.1\r\nHost: api.example.test\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(resp_mock.starts_with("HTTP/1.1 201") && resp_mock.contains("{\"mocked\":true}"));
    assert_eq!(target_hits.load(Ordering::SeqCst), hits_before_mock);

    // 4. Sensitive privacy domains 100% fail-closed bypass (HTTP + HTTPS CONNECT).
    for (host, expected_reason) in [
        ("bankofchina.com", "banking_finance"),
        ("idmsa.apple.com", "apple_system"),
        ("accounts.google.com", "oauth_identity"),
        ("localhost", "loopback_or_private"),
    ] {
        let resp = send_raw_http(
            proxy_addr,
            &format!(
                "GET http://{host}/secure?token=sens_secret_{host} HTTP/1.1\r\n\
                 Host: {host}\r\nAuthorization: Bearer sens_auth_{host}\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert!(
            resp.starts_with("HTTP/1.1 200")
                && !resp.contains("X-Evil-Injected")
                && !resp.contains("hijacked")
        );
        let wf = client
            .call(
                "capture.waterfall",
                json!({ "host": host, "only_bypassed": true }),
            )
            .await;
        let e = &wf.facts["entries"][0];
        assert_eq!(e["decrypted"], json!(false));
        assert_eq!(e["rewritten"], json!(false));
        assert_eq!(e["mocked"], json!(false));
        assert_eq!(e["bypassed_reason"], json!(expected_reason));
    }

    let mut connect_sock = TcpStream::connect(proxy_addr).await.unwrap();
    connect_sock
        .write_all(b"CONNECT bankofchina.com:443 HTTP/1.1\r\nHost: bankofchina.com:443\r\n\r\n")
        .await
        .unwrap();
    let mut cbuf = [0u8; 64];
    let n = connect_sock.read(&mut cbuf).await.unwrap();
    assert!(String::from_utf8_lossy(&cbuf[..n]).contains("200 Connection Established"));
    drop(connect_sock);
    tokio::time::sleep(Duration::from_millis(30)).await;

    // 5. Waterfall timings check (non-zero real measured ms; None for skipped stages).
    let wf_api = client
        .call(
            "capture.waterfall",
            json!({ "host": "api.example.test", "limit": 10 }),
        )
        .await;
    let entries = wf_api.facts["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2);
    let mock_e = entries.iter().find(|e| e["mocked"] == json!(true)).unwrap();
    assert!(mock_e["connect_ms"].is_null() && mock_e["tls_ms"].is_null());
    assert!(mock_e["total_ms"].as_u64().unwrap() >= 1);
    let live_e = entries
        .iter()
        .find(|e| e["mocked"] == json!(false))
        .unwrap();
    assert_eq!(live_e["rewritten"], json!(true));
    assert!(live_e["connect_ms"].as_u64().unwrap() >= 1);
    assert!(live_e["ttfb_ms"].as_u64().unwrap() >= 1);
    assert!(live_e["total_ms"].as_u64().unwrap() >= 1);
    assert!(live_e["tls_ms"].is_null());

    // 6. capture.replay SSRF production rejection + test-allowed loopback replay.
    let replay_url = format!("http://{target_addr}/replay-check?ok=1");
    let resp_lb = send_raw_http(
        proxy_addr,
        &format!("GET {replay_url} HTTP/1.1\r\nHost: {target_addr}\r\nConnection: close\r\n\r\n"),
    )
    .await;
    assert!(resp_lb.starts_with("HTTP/1.1 200"));
    let wf_lb = client
        .call(
            "capture.waterfall",
            json!({ "host": "127.0.0.1", "limit": 5 }),
        )
        .await;
    let lb_id = wf_lb.facts["entries"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let hits_before_ssrf = target_hits.load(Ordering::SeqCst);
    assert_eq!(
        client
            .call("capture.replay", json!({ "entry_id": lb_id }))
            .await
            .code,
        ResponseCode::InvalidArgument
    );
    assert_eq!(target_hits.load(Ordering::SeqCst), hits_before_ssrf);

    let meta_id = record_raw_url(
        &h.runtime.capture,
        "http://169.254.169.254/latest/meta-data",
        "169.254.169.254",
    )
    .await;
    h.runtime.with_loopback_sub_fetch_allowed();
    assert_eq!(
        client
            .call("capture.replay", json!({ "entry_id": meta_id }))
            .await
            .code,
        ResponseCode::InvalidArgument
    );

    let hits_before_ok = target_hits.load(Ordering::SeqCst);
    let replay_ok = client
        .call(
            "capture.replay",
            json!({ "entry_id": lb_id, "timeout_ms": 3000 }),
        )
        .await;
    assert_eq!(replay_ok.code, ResponseCode::Ok, "{replay_ok:?}");
    assert_eq!(replay_ok.facts["status"], json!(200));
    assert!(replay_ok.facts["connect_ms"].as_u64().unwrap() >= 1);
    assert!(replay_ok.facts["ttfb_ms"].as_u64().unwrap() >= 1);
    assert!(replay_ok.facts["total_ms"].as_u64().unwrap() >= 1);
    assert_eq!(target_hits.load(Ordering::SeqCst), hits_before_ok + 1);

    // 7. HAR 1.2 export + strict redaction verification.
    let har_env = client
        .call("capture.export_har", json!({ "limit": 50 }))
        .await;
    assert_eq!(har_env.code, ResponseCode::Ok);
    assert_eq!(har_env.facts["har_version"], json!("1.2"));
    let har_count = har_env.facts["entry_count"].as_u64().unwrap() as usize;
    assert!(har_count >= 7);
    assert_har_redacted(har_env.facts["har_json"].as_str().unwrap(), har_count);

    // 8. Control-plane guards: deny_unknown, untrusted_external, AI blocked on rewrite_set.
    assert_eq!(
        client
            .call("capture.waterfall", json!({ "bogus": 1 }))
            .await
            .code,
        ResponseCode::InvalidArgument
    );
    assert_eq!(
        client
            .call(
                "capture.export_har",
                json!({ "trust": "untrusted_external" })
            )
            .await
            .code,
        ResponseCode::Unauthorized
    );
    assert_eq!(
        client
            .call(
                "capture.rewrite_set",
                json!({ "actor_kind": "ai", "actor_id": "mcp", "rules": [] })
            )
            .await
            .code,
        ResponseCode::Unauthorized
    );

    target_task.abort();
    h.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
