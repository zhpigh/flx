//! Wave 30A zero-mock daemon security negative-control tests (P0-1, P0-2, P0-4, P0-5, P1/P2).

use std::collections::BTreeMap;
use std::fs;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::{
    Actor, CrashNoticeDraft, FeedbackSanitizer, OutboundNode, OutboundProtocol, SubscriptionMeta,
};
use flx_daemon::feedback_relay::{
    MAX_RELAY_RESPONSE_BYTES, build_curl_relay_invocation, canonicalize_relay_endpoint,
    post_anonymous_relay,
};
use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use flx_i18n::{MessageKey, ResponseCode};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn unique_sec_dir(label: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let short: String = label.chars().take(6).collect();
    let dir = std::env::temp_dir().join(format!(
        "f30s-{short}-{:x}-{:x}",
        std::process::id(),
        nanos & 0xffff_ffff
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

async fn spawn_oversized_relay_server() -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        if let Ok((mut stream, _)) = listener.accept().await {
            let mut buf = vec![0u8; 4096];
            let _ = stream.read(&mut buf).await;
            let huge_body = "x".repeat(MAX_RELAY_RESPONSE_BYTES + 4096);
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{huge_body}",
                huge_body.len()
            );
            let _ = stream.write_all(resp.as_bytes()).await;
        }
    });
    (format!("http://{addr}/v1/submit"), task)
}

#[tokio::test]
async fn p0_1_relay_ssrf_trailing_dot_allowlist_curl_stdin_and_oversized_response() {
    // 1. Trailing-dot host normalization before SSRF validation & --resolve binding
    let (canon_url, canon_host) =
        canonicalize_relay_endpoint("https://feedback.flx.network./v1/submit").unwrap();
    assert_eq!(canon_host, "feedback.flx.network");
    assert_eq!(canon_url, "https://feedback.flx.network/v1/submit");

    for ssrf_url in [
        "https://localhost./v1/submit",
        "https://sub.localhost./v1/submit",
        "https://127.0.0.1./v1/submit",
        "https://169.254.169.254./latest/meta-data",
    ] {
        let err = post_anonymous_relay(ssrf_url, "{}", false)
            .await
            .unwrap_err();
        assert_eq!(err.code, ResponseCode::InvalidArgument);
        assert_eq!(
            err.message_key,
            MessageKey::ErrSubSsrfBlocked,
            "expected SSRF block for {ssrf_url}, got {:?}",
            err.message_key
        );
    }

    // 2. Arbitrary external relay_url rejected even with allow_loopback=true
    for untrusted in [
        "https://attacker.example/v1/submit",
        "https://feedback.flx.network/v1/other",
    ] {
        let err_prod = post_anonymous_relay(untrusted, "{}", false)
            .await
            .unwrap_err();
        assert_eq!(err_prod.code, ResponseCode::InvalidArgument);
        let err_loop = post_anonymous_relay(untrusted, "{}", true)
            .await
            .unwrap_err();
        assert_eq!(err_loop.code, ResponseCode::InvalidArgument);
    }

    // 3. Hardened curl -q -g --noproxy * -K - stdin config (zero URL/body on argv)
    let body = r#"{"schema":"sovereign.feedback.v1","summary":"test"}"#;
    let inv = build_curl_relay_invocation(
        "https://feedback.flx.network/v1/submit",
        "feedback.flx.network.",
        443,
        IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34)),
        body,
    )
    .unwrap();
    assert_eq!(inv.resolve_pin, "feedback.flx.network:443:93.184.216.34");
    for required in [
        "-q",
        "-g",
        "--noproxy",
        "*",
        "--max-filesize",
        "Expect:",
        "-K",
        "-",
    ] {
        assert!(
            inv.args.iter().any(|a| a == required),
            "missing curl arg '{required}' in {:?}",
            inv.args
        );
    }
    assert!(
        !inv.args
            .iter()
            .any(|a| a.contains("https://") || a.contains("sovereign.feedback")),
        "URL or payload leaked into curl argv: {:?}",
        inv.args
    );
    assert!(
        inv.stdin_config
            .contains("url = \"https://feedback.flx.network/v1/submit\"")
    );
    assert!(inv.stdin_config.contains("data-raw = "));

    // 4. Oversized relay response (> 16 KiB) MUST be hard-rejected, never silently truncated
    let (oversized_url, task) = spawn_oversized_relay_server().await;
    let err = post_anonymous_relay(&oversized_url, "{}", true)
        .await
        .unwrap_err();
    assert_eq!(err.code, ResponseCode::InvalidArgument);
    task.abort();
}

#[tokio::test]
async fn p0_1_p0_2_ai_actor_blocked_and_caller_overrides_rejected_with_symlink_confinement() {
    let dir = unique_sec_dir("p01-p02");
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_bg = Arc::clone(&hits);
    let relay_task = tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            hits_bg.fetch_add(1, Ordering::SeqCst);
            let mut b = [0u8; 1024];
            let _ = s.read(&mut b).await;
            let _ = s
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}")
                .await;
        }
    });
    let relay_url = format!("http://{addr}/v1/submit");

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
        .set_loopback_relay_for_test(&relay_url);
    let client = DaemonClient::new(&handle.socket_path, handle.token.clone(), None);

    // P0-1: Caller relay_url override via RPC MUST be rejected
    let override_res = client
        .call(
            "feedback.submit",
            json!({
                "actor_kind": "human",
                "user_consented": true,
                "channel": "anonymous-relay",
                "relay_url": "https://evil.example/steal",
                "summary": "override blocked"
            }),
        )
        .await;
    assert_eq!(override_res.code, ResponseCode::InvalidArgument);
    assert_eq!(hits.load(Ordering::SeqCst), 0);

    // P0-2: Actor::Ai CANNOT trigger anonymous-relay, local-bundle, or bundle_dir
    for req in [
        json!({"actor_kind":"ai","user_consented":true,"channel":"anonymous-relay","summary":"x"}),
        json!({"actor_kind":"ai","user_consented":true,"channel":"local-bundle","summary":"x"}),
        json!({"actor_kind":"ai","user_consented":true,"channel":"dry-run","bundle_dir":"/tmp/evil","summary":"x"}),
    ] {
        let res = client.call("feedback.submit", req).await;
        assert!(!res.ok);
        assert_eq!(res.code, ResponseCode::Unauthorized);
    }
    assert_eq!(hits.load(Ordering::SeqCst), 0);

    // P0-2: Even Actor::Human cannot pass arbitrary bundle_dir over RPC
    let arb_dir = client
        .call(
            "feedback.submit",
            json!({
                "actor_kind": "human",
                "user_consented": true,
                "channel": "local-bundle",
                "bundle_dir": "/tmp/arbitrary-escape",
                "summary": "arbitrary path rejected"
            }),
        )
        .await;
    assert!(!arb_dir.ok);
    assert_eq!(arb_dir.code, ResponseCode::InvalidArgument);

    // P0-2/P1-P2: Symlink escape on managed feedback/bundles dir MUST fail closed
    #[cfg(unix)]
    {
        let outside = unique_sec_dir("sym-outside");
        let fb_dir = dir.join("feedback");
        fs::create_dir_all(&fb_dir).unwrap();
        std::os::unix::fs::symlink(&outside, fb_dir.join("bundles")).unwrap();
        let sym_res = client
            .call(
                "feedback.submit",
                json!({
                    "actor_kind": "human",
                    "user_consented": true,
                    "channel": "local-bundle",
                    "summary": "symlink escape blocked"
                }),
            )
            .await;
        assert!(!sym_res.ok);
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&outside);
    }

    relay_task.abort();
    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn p0_4_runtime_sanitizer_and_p0_5_untrusted_external_guards() {
    let dir = unique_sec_dir("p04-p05");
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

    // Seed node with credential_ref + sensitive transport_options + subscription query/path tokens
    let mut opts = BTreeMap::new();
    opts.insert("sni".into(), "sni-hidden.myvpn.example".into());
    opts.insert("obfs_password".into(), "obfs_secret_pass_77".into());
    opts.insert("pbk".into(), "reality_pub_key_88".into());
    opts.insert("path".into(), "/secret-ws-route-55".into());
    let node = OutboundNode::new(
        "Sec-Node",
        OutboundProtocol::Vless,
        "edge-hidden.myvpn.example",
        443,
        Some("cred_ref_secret_99".into()),
        opts,
    );
    let _ = handle
        .control_plane
        .import_nodes(&Actor::Human("owner".into()), vec![node], "seed")
        .await;
    let sub = SubscriptionMeta::new(
        "vip",
        "https://sub.hidden-airport.example/dl/opaquePath9911?token=q_secret_44&auth=q_auth_66",
        1,
        None,
        0,
        0,
    )
    .unwrap();
    handle.runtime.subscriptions.write().await.push(sub);

    // Seed CrashNotice and FrictionRing entry
    handle
        .runtime
        .feedback
        .crash_store
        .lock()
        .unwrap()
        .record_crash(
            &CrashNoticeDraft {
                module: "flx-daemon".into(),
                error_code: "E_CRASH_SEED".into(),
                ..CrashNoticeDraft::default()
            },
            &FeedbackSanitizer::default(),
        )
        .unwrap();

    let client = DaemonClient::new(&handle.socket_path, handle.token.clone(), None);
    let seeded_fr = client
        .call(
            "feedback.report_friction",
            json!({ "summary": "trusted baseline friction", "tool_or_cmd": "flxctl" }),
        )
        .await;
    assert_eq!(seeded_fr.code, ResponseCode::Ok);

    // P0-4: Preview mentioning ONLY raw runtime secrets (without URLs or KV labels) strips ALL of them
    let pv = client
        .call(
            "feedback.preview",
            json!({
                "summary": "Raw leak test cred_ref_secret_99 obfs_secret_pass_77 reality_pub_key_88 /secret-ws-route-55 q_secret_44 q_auth_66 opaquePath9911"
            }),
        )
        .await;
    assert_eq!(pv.code, ResponseCode::Ok);
    let pv_text = serde_json::to_string(&pv.facts).unwrap();
    for secret in [
        "cred_ref_secret_99",
        "obfs_secret_pass_77",
        "reality_pub_key_88",
        "/secret-ws-route-55",
        "q_secret_44",
        "q_auth_66",
        "opaquePath9911",
    ] {
        assert!(
            !pv_text.contains(secret),
            "runtime sanitizer leaked {secret}"
        );
    }

    // P0-5: untrusted_external MUST be rejected on ALL 5 feedback/crash/friction/audit endpoints
    for (method, params) in [
        (
            "feedback.preview",
            json!({"trust":"untrusted_external","summary":"read audit"}),
        ),
        (
            "feedback.submit",
            json!({"trust":"untrusted_external","user_consented":true,"summary":"x"}),
        ),
        (
            "feedback.crash_pending",
            json!({"trust":"untrusted_external"}),
        ),
        (
            "feedback.crash_dismiss",
            json!({"trust":"untrusted_external"}),
        ),
        (
            "feedback.report_friction",
            json!({"trust":"untrusted_external","summary":"inject"}),
        ),
        (
            "feedback.report_friction",
            json!({"trust":"untrusted_external","list_only":true}),
        ),
    ] {
        let res = client.call(method, params).await;
        assert!(!res.ok, "{method} should reject untrusted_external");
        assert_eq!(res.code, ResponseCode::Unauthorized, "{method} wrong code");
    }

    // Verify CrashNotice was NOT dismissed and FrictionRing was NOT mutated by untrusted_external
    let still_pending = client.call("feedback.crash_pending", json!({})).await;
    assert_eq!(still_pending.facts["has_pending"], true);
    let ring = client
        .call("feedback.report_friction", json!({ "list_only": true }))
        .await;
    assert_eq!(ring.facts["ring_len"], 1);

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
