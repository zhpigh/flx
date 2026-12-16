//! Wave 33 Zero-Mock Verification:
//! 1. Authoritative `contracts/feedback-contract-vectors.json` byte-for-byte contract parity
//!    (3-route submission payloads, redaction before/after, UTF-8 CJK no-panic, and live UDS
//!    negative controls for `user_consented=false`, `Actor::Ai`, untrusted taint, and overrides).
//! 2. `flx-link-core` L1 zero-UI reuse boundary (runtime `0600` UDS discovery, health probe,
//!    typed `sovereign.*` / `circle.*` / `transfer.*` calls, offline fallback, and compile-time
//!    `flx_mesh::link_core` primitives).

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::feedback::{
    MAX_RECENT_EVENTS, MAX_REPRO_STEPS, MAX_STACK_SUMMARY_CHARS, MAX_SUMMARY_CHARS,
};
use flx_core::{
    DEFAULT_ANONYMOUS_RELAY_URL, DEFAULT_FEEDBACK_EMAIL, DEFAULT_FRICTION_RING_CAPACITY,
    DEFAULT_GITHUB_REPO, FEEDBACK_SCHEMA_VERSION, FeedbackDiagnostics, FeedbackDraft,
    FeedbackEndpoints, FeedbackEnv, FeedbackError, FeedbackKind, FeedbackProduct,
    FeedbackSanitizer, FeedbackSource, MAX_ANONYMOUS_PAYLOAD_BYTES, MAX_CRASH_NOTICE_BYTES,
    MAX_GITHUB_URL_LEN, MAX_MAILTO_URL_LEN, build_feedback_preview, validate_submit_gate,
};
use flx_daemon::link_core::{
    LINK_CORE_API_VERSION, LinkCoreClient, LinkDiscoveryError, SCHEMA_FEEDBACK_V1,
    SCHEMA_ORI_CRDT_SYNC_V1, SCHEMA_TRANSFER_V1, circle, crdt_sync, read_capability_token_0600,
    transfer,
};
use flx_daemon::{DaemonConfig, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn unique_temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir =
        std::env::temp_dir().join(format!("flx-wave33-{label}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn load_feedback_vectors() -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contracts/feedback-contract-vectors.json");
    serde_json::from_str(&fs::read_to_string(&path).expect("read feedback contract vectors"))
        .expect("parse feedback contract vectors")
}

fn parse_expected_code(s: &str) -> ResponseCode {
    match s {
        "OK" => ResponseCode::Ok,
        "UNAUTHORIZED" => ResponseCode::Unauthorized,
        "INVALID_ARGUMENT" => ResponseCode::InvalidArgument,
        "DAEMON_UNREACHABLE" => ResponseCode::DaemonUnreachable,
        other => panic!("unexpected response code in vector: {other}"),
    }
}

async fn spawn_counting_relay() -> (String, Arc<AtomicUsize>, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let bg = Arc::clone(&hits);
    let task = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let counter = Arc::clone(&bg);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 16 * 1024];
                let _ = stream.read(&mut buf).await;
                counter.fetch_add(1, Ordering::SeqCst);
                let body = r#"{"id":"relay_w33_ok"}"#;
                let resp = format!(
                    "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
            });
        }
    });
    (format!("http://{addr}/v1/submit"), hits, task)
}

#[tokio::test]
async fn wave33_feedback_contract_vectors_zero_mock_parity() {
    let v = load_feedback_vectors();

    // 1. Schema & constants parity
    assert_eq!(v["schema_version"], FEEDBACK_SCHEMA_VERSION);
    let c = &v["constants"];
    assert_eq!(c["default_github_repo"], DEFAULT_GITHUB_REPO);
    assert_eq!(c["default_feedback_email"], DEFAULT_FEEDBACK_EMAIL);
    assert_eq!(
        c["default_anonymous_relay_url"],
        DEFAULT_ANONYMOUS_RELAY_URL
    );
    assert_eq!(
        c["max_anonymous_payload_bytes"],
        MAX_ANONYMOUS_PAYLOAD_BYTES
    );
    assert_eq!(c["max_summary_chars"], MAX_SUMMARY_CHARS);
    assert_eq!(c["max_repro_steps"], MAX_REPRO_STEPS);
    assert_eq!(c["max_recent_events"], MAX_RECENT_EVENTS);
    assert_eq!(c["max_stack_summary_chars"], MAX_STACK_SUMMARY_CHARS);
    assert_eq!(c["max_github_url_len"], MAX_GITHUB_URL_LEN);
    assert_eq!(c["max_mailto_url_len"], MAX_MAILTO_URL_LEN);
    assert_eq!(
        c["default_friction_ring_capacity"],
        DEFAULT_FRICTION_RING_CAPACITY
    );
    assert_eq!(c["max_crash_notice_bytes"], MAX_CRASH_NOTICE_BYTES);

    // 2. Enum wire & alias parity
    for (alias, canon) in v["enums"]["FeedbackSource"]["accepted_aliases"]
        .as_object()
        .unwrap()
    {
        let parsed = FeedbackSource::parse(alias).unwrap();
        assert_eq!(serde_json::to_value(parsed).unwrap(), *canon);
    }
    for (alias, canon) in v["enums"]["FeedbackKind"]["accepted_aliases"]
        .as_object()
        .unwrap()
    {
        let parsed = FeedbackKind::parse(alias).unwrap();
        assert_eq!(serde_json::to_value(parsed).unwrap(), *canon);
    }

    // 3. Three-route submission anchor
    let anchor = &v["three_route_submission_anchor"];
    let d = &anchor["draft"];
    let draft = FeedbackDraft {
        source: serde_json::from_value(d["source"].clone()).unwrap(),
        product: serde_json::from_value(d["product"].clone()).unwrap(),
        kind: serde_json::from_value(d["kind"].clone()).unwrap(),
        summary: d["summary"].as_str().unwrap().to_string(),
        repro_steps: serde_json::from_value(d["repro_steps"].clone()).unwrap(),
        env: Some(serde_json::from_value::<FeedbackEnv>(d["env"].clone()).unwrap()),
        diagnostics: serde_json::from_value::<FeedbackDiagnostics>(d["diagnostics"].clone())
            .unwrap(),
        include_env: d["include_env"].as_bool().unwrap(),
        contact_optional: None,
    };
    let preview = build_feedback_preview(
        &draft,
        &FeedbackSanitizer::default(),
        &FeedbackEndpoints::default(),
    )
    .expect("three-route anchor preview");
    let exp = &anchor["expected"];
    let (ch, gh, ml) = (
        &preview.channels,
        &preview.channels.github,
        &preview.channels.mailto,
    );
    assert_eq!(preview.payload.schema, exp["schema"].as_str().unwrap());
    assert!(
        preview
            .payload
            .id
            .starts_with(exp["id_prefix"].as_str().unwrap())
    );
    assert_eq!(
        preview.payload.id.len(),
        exp["id_len"].as_u64().unwrap() as usize
    );
    assert_eq!(
        preview.payload.redaction_verified,
        exp["redaction_verified"].as_bool().unwrap()
    );
    assert_eq!(
        ch.anonymous_relay.endpoint,
        exp["anonymous_relay"]["endpoint"].as_str().unwrap()
    );
    assert!(ch.anonymous_relay.within_limit && ch.anonymous_relay.requires_consent);
    assert!(
        gh.issue_url
            .starts_with(exp["github"]["issue_url_prefix"].as_str().unwrap())
    );
    assert!(
        gh.discussion_url
            .starts_with(exp["github"]["discussion_url_prefix"].as_str().unwrap())
    );
    assert!(
        gh.issue_url.len() <= MAX_GITHUB_URL_LEN && gh.discussion_url.len() <= MAX_GITHUB_URL_LEN
    );
    assert_eq!(ml.recipient, exp["mailto"]["recipient"].as_str().unwrap());
    assert!(
        ml.mailto_url
            .starts_with(exp["mailto"]["mailto_url_prefix"].as_str().unwrap())
    );
    assert!(ml.mailto_url.len() <= MAX_MAILTO_URL_LEN);
    for sec in exp["markdown_required_sections"].as_array().unwrap() {
        assert!(preview.markdown_bundle.contains(sec.as_str().unwrap()));
    }

    // Core negative control: user_consented=false -> ConsentRequired
    assert!(matches!(
        validate_submit_gate(&preview, false, true),
        Err(FeedbackError::ConsentRequired)
    ));
    assert!(validate_submit_gate(&preview, true, true).is_ok());

    // 4. Redaction before/after vectors
    for rv in v["redaction_vectors"].as_array().unwrap() {
        let name = rv["name"].as_str().unwrap();
        let known: Vec<String> = serde_json::from_value(rv["known_terms"].clone()).unwrap();
        let sanitizer = FeedbackSanitizer::new(known);
        let max_chars = rv["max_chars"].as_u64().unwrap() as usize;
        let (clean, report) = sanitizer.sanitize_text(rv["raw_input"].as_str().unwrap(), max_chars);
        assert_eq!(
            clean,
            rv["expected_sanitized"].as_str().unwrap(),
            "redaction vector '{name}' mismatch"
        );
        assert!(
            report.total_redactions >= rv["expected_min_redactions"].as_u64().unwrap() as usize,
            "redaction vector '{name}' redaction count too low"
        );
        sanitizer
            .verify_clean(&clean)
            .expect("verify_clean must pass");
        for needle in rv["forbidden_substrings"].as_array().unwrap() {
            assert!(!clean.contains(needle.as_str().unwrap()));
        }
    }

    // 5. UTF-8 CJK non-panic & truncation vectors
    let utf8_vecs = v["utf8_cjk_vectors"].as_array().unwrap();
    let cjk_mix = &utf8_vecs[0];
    let cjk_terms: Vec<String> = serde_json::from_value(cjk_mix["known_terms"].clone()).unwrap();
    let cjk_san = FeedbackSanitizer::new(cjk_terms);
    let cjk_draft = FeedbackDraft {
        product: FeedbackProduct::Flx,
        kind: FeedbackKind::Bug,
        summary: cjk_mix["summary"].as_str().unwrap().to_string(),
        include_env: true,
        ..FeedbackDraft::default()
    };
    let cjk_prev =
        build_feedback_preview(&cjk_draft, &cjk_san, &FeedbackEndpoints::default()).unwrap();
    assert!(cjk_prev.payload.redaction_verified);
    for must in cjk_mix["expected_contains"].as_array().unwrap() {
        assert!(cjk_prev.payload.summary.contains(must.as_str().unwrap()));
    }
    for forbid in cjk_mix["forbidden_substrings"].as_array().unwrap() {
        assert!(!cjk_prev.json_plaintext.contains(forbid.as_str().unwrap()));
    }

    let cjk_long = &utf8_vecs[1];
    let long_summary = cjk_long["repeat_phrase"]
        .as_str()
        .unwrap()
        .repeat(cjk_long["repeat_count"].as_u64().unwrap() as usize);
    let long_draft = FeedbackDraft {
        product: FeedbackProduct::Ori,
        kind: FeedbackKind::Friction,
        summary: long_summary,
        include_env: true,
        ..FeedbackDraft::default()
    };
    let long_prev = build_feedback_preview(
        &long_draft,
        &FeedbackSanitizer::default(),
        &FeedbackEndpoints::default(),
    )
    .unwrap();
    assert!(long_prev.payload.summary.chars().count() <= MAX_SUMMARY_CHARS);
    assert!(long_prev.channels.github.issue_url.len() <= MAX_GITHUB_URL_LEN);
    assert!(long_prev.channels.mailto.mailto_url.len() <= MAX_MAILTO_URL_LEN);

    // 6. Live 0600 UDS daemon negative controls (real socket + real TCP HTTP relay)
    let dir = unique_temp_dir("feedback-vectors");
    let (relay_url, relay_hits, relay_task) = spawn_counting_relay().await;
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

    let client = LinkCoreClient::from_token_file(&handle.socket_path, &handle.token_file, None)
        .expect("load 0600 token file");
    for nv in v["negative_vectors"].as_array().unwrap() {
        let name = nv["name"].as_str().unwrap();
        let method = nv["rpc_method"].as_str().unwrap();
        let expected_code = parse_expected_code(nv["expected_response_code"].as_str().unwrap());
        let resp = client.call(method, nv["params"].clone()).await;
        assert_eq!(
            resp.code, expected_code,
            "negative vector '{name}' code mismatch"
        );
        assert_eq!(
            relay_hits.load(Ordering::SeqCst),
            nv["expected_relay_hits"].as_u64().unwrap() as usize,
            "negative vector '{name}' must not transmit to relay"
        );
    }

    // Positive control: Actor::Human + user_consented=true actually hits the real local relay once
    let ok_submit = client
        .call(
            "feedback.submit",
            json!({
                "user_consented": true,
                "channel": "anonymous-relay",
                "kind": "bug",
                "summary": "Human consented feedback parity check"
            }),
        )
        .await;
    assert_eq!(ok_submit.code, ResponseCode::Ok);
    assert_eq!(ok_submit.facts["outbound_sent"], true);
    assert_eq!(relay_hits.load(Ordering::SeqCst), 1);

    relay_task.abort();
    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave33_link_core_uds_reuse_and_compile_time_fallback() {
    assert_eq!(LINK_CORE_API_VERSION, "flx.link.core.v0.1");
    assert_eq!(SCHEMA_TRANSFER_V1, "sovereign.transfer.v1");
    assert_eq!(SCHEMA_ORI_CRDT_SYNC_V1, "ori.crdt.sync.v1");
    assert_eq!(SCHEMA_FEEDBACK_V1, "sovereign.feedback.v1");

    let dir = unique_temp_dir("link-core");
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

    // 1. Refuse world-readable token file (0644) fail-closed
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let bad_tok = dir.join("bad.token");
        fs::write(&bad_tok, "secret-token").unwrap();
        fs::set_permissions(&bad_tok, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(
            read_capability_token_0600(&bad_tok),
            Err(LinkDiscoveryError::UnsafeTokenPermissions(_, 0o644))
        ));
    }

    // 2. Runtime UDS discovery + health probe + L1 sovereign RPCs
    let client = LinkCoreClient::from_token_file(&handle.socket_path, &handle.token_file, None)
        .expect("0600 token discovery");
    let health = client.probe_health().await;
    assert!(health.reachable);
    assert_eq!(health.code, ResponseCode::Ok);
    assert!(health.state_version.is_some());

    assert_eq!(client.mesh_status().await.code, ResponseCode::Ok);
    assert_eq!(client.circle_list().await.code, ResponseCode::Ok);
    assert_eq!(client.transfer_status(None).await.code, ResponseCode::Ok);
    let fb = client
        .feedback_preview("bug", "link-core health check")
        .await;
    assert_eq!(fb.code, ResponseCode::Ok);
    assert_eq!(fb.facts["outbound_sent"], false);

    handle.shutdown().await;

    // 3. Offline daemon -> DAEMON_UNREACHABLE -> compile-time flx_mesh::link_core fallback
    let offline_health = client.probe_health().await;
    assert!(!offline_health.reachable);
    assert_eq!(offline_health.code, ResponseCode::DaemonUnreachable);

    let mgr = circle::CircleManager::default();
    assert_eq!(mgr.list_circles().len(), 1);
    assert_eq!(mgr.list_circles()[0].circle_id, circle::PERSONAL_CIRCLE_ID);
    let _root = transfer::compute_blake3_root(&[[0x11u8; 32]]);
    let key = crdt_sync::OriSyncKey::from_master_secret(&[0x22u8; 32]);
    let _chan = crdt_sync::OriSyncChannel::new("did:flx:owner:jvs-test", key, 1).unwrap();

    let _ = fs::remove_dir_all(&dir);
}
