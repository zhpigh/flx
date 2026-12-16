//! Wave 30A zero-mock negative-control & contract tests for `flx-core::feedback`.

mod wave30a_core_sec;

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use flx_core::{
    CrashNoticeDraft, CrashNoticeStore, DEFAULT_FRICTION_RING_CAPACITY, FEEDBACK_SCHEMA_VERSION,
    FeedbackDiagnostics, FeedbackDraft, FeedbackEndpoints, FeedbackEnv, FeedbackError,
    FeedbackKind, FeedbackPayload, FeedbackProduct, FeedbackSanitizer, FeedbackSource,
    FrictionCategory, FrictionEventDraft, FrictionRing, MAX_GITHUB_URL_LEN, MAX_MAILTO_URL_LEN,
    build_feedback_preview, validate_submit_gate, write_local_bundle,
};

fn unique_temp_dir(label: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "flx-wave30a-{label}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn redaction_negative_control_strips_all_secret_classes_100_percent() {
    let sub_url = "https://sub.secret-airport.example/api/v1/subscribe?token=super_secret_sub_99";
    let vless_uri =
        "vless://550e8400-e29b-41d4-a716-446655440000@hk-edge-01.myvpn.example:443?security=tls";
    let trojan_uri = "trojan://my_trojan_pass@jp-02.myvpn.example:8443#JP";
    let known_node = "sg-node-99.internal-edge.net";
    let host_port = "de-node.proxyfarm.org:10443";
    let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJ1c2VyMTIzNDUifQ.sig_secret_xyz99";
    let wg_key = "YWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWE=";
    let pem_key =
        "-----BEGIN PRIVATE KEY-----\nMIIEvAIBADANBgkqhkiG9w0BAQEF\n-----END PRIVATE KEY-----";
    let gh_tok = "ghp_1234567890abcdefghij123456";
    let sk_tok = "sk-live9876543210abcdef";
    let mac_path = "/Users/alice_dev/Documents/my-subs.yaml";
    let linux_path = "/home/bob_ops/.config/flx/profile.json";
    let win_path = r"C:\Users\charlie_win\Desktop\secret.txt";
    let ipv4_pub = "203.0.113.42";
    let ipv4_lan = "192.168.50.19";
    let ipv6_pub = "2001:db8:abcd::42";

    let sanitizer = FeedbackSanitizer::new(vec![
        known_node.to_string(),
        "sub.secret-airport.example".to_string(),
    ]);
    let draft = FeedbackDraft {
        source: FeedbackSource::InApp,
        product: FeedbackProduct::Flx,
        kind: FeedbackKind::Bug,
        summary: format!(
            "Sub failed for {sub_url} via {known_node} ({ipv4_pub}) from {mac_path} password=TopSecretPass42"
        ),
        repro_steps: vec![
            format!("Imported {vless_uri} and {trojan_uri}"),
            format!("Connected to {host_port} and [{ipv6_pub}]:443 with Bearer {jwt}"),
            format!("Config at {linux_path} and {win_path} from LAN {ipv4_lan}"),
        ],
        env: Some(FeedbackEnv {
            app_version: "0.14.2".to_string(),
            commit: "dde5f68".to_string(),
            os: "macOS 15.3 (arm64)".to_string(),
            locale: "zh-CN".to_string(),
            theme: "dark".to_string(),
        }),
        diagnostics: FeedbackDiagnostics {
            error_code: Some("SUB_FETCH_FAILED".to_string()),
            latency_ms: Some(1820),
            recent_events: vec![
                format!("wg PrivateKey={wg_key} api_key={sk_tok}"),
                format!("github token {gh_tok}"),
            ],
            stack_summary: Some(format!("panic loading {pem_key} at {mac_path}")),
        },
        include_env: true,
        contact_optional: None,
    };

    let preview =
        build_feedback_preview(&draft, &sanitizer, &FeedbackEndpoints::default()).expect("preview");
    assert_eq!(preview.payload.schema, FEEDBACK_SCHEMA_VERSION);
    assert!(preview.payload.redaction_verified);
    assert!(preview.redaction_report.verified);
    assert!(preview.redaction_report.total_redactions >= 12);

    let forbidden_needles = [
        "secret-airport.example",
        "super_secret_sub_99",
        "550e8400-e29b-41d4-a716-446655440000",
        "hk-edge-01.myvpn.example",
        "my_trojan_pass",
        "jp-02.myvpn.example",
        known_node,
        "de-node.proxyfarm.org",
        "sig_secret_xyz99",
        wg_key,
        "MIIEvAIBADANBgkqhkiG9w0BAQEF",
        gh_tok,
        sk_tok,
        "TopSecretPass42",
        "alice_dev",
        "bob_ops",
        "charlie_win",
        ipv4_pub,
        ipv4_lan,
        ipv6_pub,
    ];

    let surfaces = [
        ("json_plaintext", preview.json_plaintext.as_str()),
        ("markdown_bundle", preview.markdown_bundle.as_str()),
        (
            "anonymous_relay.compact_json",
            preview.channels.anonymous_relay.compact_json.as_str(),
        ),
        (
            "github.issue_url",
            preview.channels.github.issue_url.as_str(),
        ),
        (
            "github.discussion_url",
            preview.channels.github.discussion_url.as_str(),
        ),
        (
            "mailto.mailto_url",
            preview.channels.mailto.mailto_url.as_str(),
        ),
    ];

    for (surface_name, content) in surfaces {
        for needle in forbidden_needles {
            assert!(
                !content.contains(needle),
                "LEAK DETECTED in {surface_name}: forbidden secret '{needle}' survived redaction"
            );
        }
    }
}

#[test]
fn consent_gate_hard_rejects_when_user_consented_is_false() {
    let draft = FeedbackDraft {
        source: FeedbackSource::InApp,
        product: FeedbackProduct::Flx,
        kind: FeedbackKind::Friction,
        summary: "Routing switch took 2 seconds".to_string(),
        include_env: true,
        ..FeedbackDraft::default()
    };
    let preview = build_feedback_preview(
        &draft,
        &FeedbackSanitizer::default(),
        &FeedbackEndpoints::default(),
    )
    .expect("preview");

    assert!(matches!(
        validate_submit_gate(&preview, false, true),
        Err(FeedbackError::ConsentRequired)
    ));
    assert!(matches!(
        validate_submit_gate(&preview, false, false),
        Err(FeedbackError::ConsentRequired)
    ));

    let dir = unique_temp_dir("consent-deny");
    let err = write_local_bundle(&dir, &preview, false).unwrap_err();
    assert!(matches!(err, FeedbackError::ConsentRequired));
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);

    // Positive control with explicit consent writes atomic JSON + Markdown files
    validate_submit_gate(&preview, true, true).expect("consented gate passes");
    let files = write_local_bundle(&dir, &preview, true).expect("consented bundle write");
    assert!(std::path::Path::new(&files.json_path).is_file());
    assert!(std::path::Path::new(&files.markdown_path).is_file());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn three_routes_enforce_url_caps_and_schema_roundtrip() {
    let long_step = "Repeated TLS handshake reset on reconnect after waking from sleep. ".repeat(5);
    let draft = FeedbackDraft {
        source: FeedbackSource::InApp,
        product: FeedbackProduct::Flx,
        kind: FeedbackKind::Feature,
        summary: "Add per-app latency badge".to_string(),
        repro_steps: (0..8).map(|_| long_step.clone()).collect(),
        include_env: true,
        ..FeedbackDraft::default()
    };
    let preview = build_feedback_preview(
        &draft,
        &FeedbackSanitizer::default(),
        &FeedbackEndpoints::default(),
    )
    .expect("preview");

    // Route 1: compact JSON round-trips cleanly
    assert!(preview.channels.anonymous_relay.within_limit);
    assert!(preview.channels.anonymous_relay.requires_consent);
    let parsed: FeedbackPayload =
        serde_json::from_str(&preview.channels.anonymous_relay.compact_json).unwrap();
    assert_eq!(parsed.schema, FEEDBACK_SCHEMA_VERSION);
    assert!(parsed.redaction_verified);

    // Route 2: GitHub Issue & Discussion URLs bounded strictly <= MAX_GITHUB_URL_LEN
    assert!(
        preview
            .channels
            .github
            .issue_url
            .starts_with("https://github.com/flx-network/flx/issues/new?")
    );
    assert!(
        preview
            .channels
            .github
            .discussion_url
            .starts_with("https://github.com/flx-network/flx/discussions/new?")
    );
    assert!(preview.channels.github.issue_url.len() <= MAX_GITHUB_URL_LEN);
    assert!(preview.channels.github.discussion_url.len() <= MAX_GITHUB_URL_LEN);
    assert!(preview.channels.github.truncated);

    // Route 3: mailto URL bounded strictly <= MAX_MAILTO_URL_LEN
    assert!(
        preview
            .channels
            .mailto
            .mailto_url
            .starts_with("mailto:feedback@flx.network?subject=")
    );
    assert!(preview.channels.mailto.mailto_url.len() <= MAX_MAILTO_URL_LEN);
    assert!(preview.channels.mailto.truncated);
}

#[test]
fn crash_notice_store_atomic_write_redaction_and_dismiss() {
    let dir = unique_temp_dir("crash-store");
    let path = dir.join("pending-crash-notice.json");
    let store = CrashNoticeStore::new(&path);
    assert!(store.load_pending().unwrap().is_none());

    let draft = CrashNoticeDraft {
        app_version: "0.14.2".to_string(),
        commit: "dde5f68".to_string(),
        os: "macOS 15.3 (arm64)".to_string(),
        module: "flx-daemon::mixed".to_string(),
        error_code: "PANIC_E_BROKEN_PIPE".to_string(),
        exit_code: Some(101),
        stack_summary: "at /Users/alice_dev/src/flx/main.rs:42 peer 203.0.113.99 Bearer secret_xyz"
            .to_string(),
    };
    let notice = store
        .record_crash(&draft, &FeedbackSanitizer::default())
        .expect("record crash");
    assert!(notice.redaction_verified);

    let disk_raw = fs::read_to_string(&path).unwrap();
    assert!(!disk_raw.contains("alice_dev"));
    assert!(!disk_raw.contains("203.0.113.99"));
    assert!(!disk_raw.contains("secret_xyz"));
    // No lingering .tmp.* files after atomic rename
    for entry in fs::read_dir(&dir).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().to_string();
        assert!(!name.contains(".tmp."), "lingering temp file: {name}");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    let loaded = store.load_pending().unwrap().expect("pending crash");
    assert_eq!(loaded.id, notice.id);
    assert!(store.dismiss().unwrap());
    assert!(store.load_pending().unwrap().is_none());
    assert!(!store.dismiss().unwrap());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn friction_ring_enforces_256_bound_redaction_and_local_persistence() {
    let dir = unique_temp_dir("friction-ring");
    let path = dir.join("feedback-friction-ring.jsonl");
    let mut ring = FrictionRing::new(DEFAULT_FRICTION_RING_CAPACITY, Some(path.clone()));
    let sanitizer = FeedbackSanitizer::default();

    for i in 0..300u32 {
        let draft = FrictionEventDraft {
            source: FeedbackSource::AiAgent,
            tool_or_cmd: if i % 2 == 0 {
                "flx_heal".to_string()
            } else {
                "flx_diagnose".to_string()
            },
            category: if i % 2 == 0 {
                FrictionCategory::Timeout
            } else {
                FrictionCategory::RouteFailure
            },
            error_code: Some("E_TIMEOUT".to_string()),
            latency_ms: Some(1000 + u64::from(i)),
            retry_count: 2,
            summary: format!("attempt #{i} failed via 203.0.113.77 for /Users/alice_dev/sub"),
            param_skeleton: vec![
                "target=https://evil.example?token=secret".to_string(),
                "timeout_ms".to_string(),
            ],
        };
        let ev = ring.record(&draft, &sanitizer).expect("record friction");
        assert!(ev.redaction_verified);
    }

    assert_eq!(ring.len(), 256);
    let events = ring.list_events();
    assert!(events.first().unwrap().summary.contains("attempt #44"));
    assert!(events.last().unwrap().summary.contains("attempt #299"));

    let disk_raw = fs::read_to_string(&path).unwrap();
    assert!(!disk_raw.contains("203.0.113.77"));
    assert!(!disk_raw.contains("alice_dev"));
    assert!(!disk_raw.contains("token=secret"));

    let clusters = ring.cluster_summary();
    assert_eq!(clusters.len(), 2);
    assert_eq!(clusters[0].hits, 128);
    assert_eq!(clusters[1].hits, 128);

    // Reload from disk preserves exact bounded ring
    let mut reloaded = FrictionRing::new(DEFAULT_FRICTION_RING_CAPACITY, Some(path));
    assert_eq!(reloaded.load_from_disk().unwrap(), 256);
    assert_eq!(reloaded.len(), 256);

    let _ = fs::remove_dir_all(&dir);
}
