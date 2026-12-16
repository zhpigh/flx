//! Wave 30A zero-mock security negative-control tests for `flx-core::feedback` (P0-3, P0-4, P1/P2).

use std::fs;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use flx_core::feedback::{MAX_FRICTION_EVENT_BYTES, MAX_FRICTION_LOG_BYTES};
use flx_core::{
    CrashNoticeDraft, CrashNoticeStore, DEFAULT_FRICTION_RING_CAPACITY, FeedbackDraft,
    FeedbackEndpoints, FeedbackError, FeedbackKind, FeedbackProduct, FeedbackSanitizer,
    FeedbackSource, FrictionCategory, FrictionEventDraft, FrictionRing, build_feedback_preview,
    write_local_bundle,
};

fn unique_sec_dir(label: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "flx-w30a-sec-{label}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn p0_3_contact_optional_sanitized_and_verified_fail_closed() {
    let sanitizer = FeedbackSanitizer::new(vec!["edge-contact.myvpn.example".to_string()]);
    let draft = FeedbackDraft {
        source: FeedbackSource::InApp,
        product: FeedbackProduct::Flx,
        kind: FeedbackKind::Bug,
        summary: "Handshake stall".to_string(),
        include_env: false,
        contact_optional: Some(
            "https://sub.c.example/s?token=contact_tok_99 Bearer  contact_auth_88 203.0.113.55 /Users/alice_c/key edge-contact.myvpn.example"
                .to_string(),
        ),
        ..FeedbackDraft::default()
    };
    let preview =
        build_feedback_preview(&draft, &sanitizer, &FeedbackEndpoints::default()).expect("preview");
    assert!(preview.payload.redaction_verified);
    assert!(preview.redaction_report.verified);
    assert!(preview.redaction_report.total_redactions >= 4);

    for needle in [
        "contact_tok_99",
        "contact_auth_88",
        "203.0.113.55",
        "alice_c",
        "edge-contact.myvpn.example",
    ] {
        assert!(!preview.json_plaintext.contains(needle), "leaked {needle}");
        assert!(!preview.markdown_bundle.contains(needle), "leaked {needle}");
        assert!(
            !preview
                .channels
                .anonymous_relay
                .compact_json
                .contains(needle),
            "leaked {needle}"
        );
    }

    // Fail-closed: raw unredacted contact_optional JSON MUST fail verify_clean.
    let raw_contact_json =
        r#"{"schema":"sovereign.feedback.v1","contact_optional":"Bearer raw_contact_leak"}"#;
    assert!(sanitizer.verify_clean(raw_contact_json).is_err());
}

#[test]
fn p0_4_sanitizer_blocks_all_bypass_classes_and_verify_clean_catches_raw() {
    let sanitizer = FeedbackSanitizer::default();
    let unpadded_wg = "YWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWE";
    let unpadded_wg_url = "mK9pL2xQ7vN4wR8tB6yC1zF5jH3dG0sA9eU2iO6kM-Q";
    let draft = FeedbackDraft {
        source: FeedbackSource::InApp,
        product: FeedbackProduct::Flx,
        kind: FeedbackKind::Bug,
        summary: "Bypass suite clash://install-config?url=https://sub.clash.example/s?token=cl_tok_1 \
                  https%3A%2F%2Fsub.enc.example%2Fapi%3Ftoken%3Denc_tok_2 \
                  https://m1.multi.example/a,https://m2.multi.example/sub?token=multi_tok_3"
            .to_string(),
        repro_steps: vec![
            "Auth Bearer   multi_sp_tok_4 and Bearer\ttab_tok_5 and Basic\t\tdXNlcjpwYXNz".into(),
            "KV key=raw_key_66 jwt=eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJ1MSJ9.sig_kv_77 dst=secret-dst.internal".into(),
            format!("Net 10.42.0.0/16 192.168.88.0/24 2001:db8:feed::/48 203.0.113.77. edge-dot.proxyfarm.org.:10443 bare-dot.myvpn.example. {unpadded_wg} {unpadded_wg_url}"),
            r"Paths /users/mac_lower/cfg /USERS/MAC_UPPER/cfg /HOME/LIN_UPPER/.ssh c:\users\win_lower\sec.txt D:\USERS\win_d\key C:\\Users\\win_dbl\\cfg".into(),
        ],
        include_env: false,
        ..FeedbackDraft::default()
    };

    let preview =
        build_feedback_preview(&draft, &sanitizer, &FeedbackEndpoints::default()).expect("preview");
    assert!(preview.payload.redaction_verified);

    let forbidden = [
        "clash://",
        "cl_tok_1",
        "sub.enc.example",
        "enc_tok_2",
        "m1.multi.example",
        "m2.multi.example",
        "multi_tok_3",
        "multi_sp_tok_4",
        "tab_tok_5",
        "dXNlcjpwYXNz",
        "raw_key_66",
        "sig_kv_77",
        "secret-dst.internal",
        "10.42.0.0/16",
        "192.168.88.0/24",
        "2001:db8:feed::/48",
        "203.0.113.77",
        "edge-dot.proxyfarm.org",
        "bare-dot.myvpn.example",
        unpadded_wg,
        unpadded_wg_url,
        "mac_lower",
        "MAC_UPPER",
        "LIN_UPPER",
        "win_lower",
        "win_d",
        "win_dbl",
    ];
    for needle in forbidden {
        assert!(
            !preview.json_plaintext.contains(needle),
            "bypass needle survived redaction: {needle}"
        );
    }

    // Independent verify_clean negative controls (raw bypass attempts without sanitize_text)
    let raw_bypasses = [
        r#"{"s":"clash://install-config?url=foo"}"#,
        r#"{"s":"https%3A%2F%2Fevil.example%2Fsub%3Ftoken%3Dabc"}"#,
        r#"{"s":"Bearer   multi_space_raw"}"#,
        r#"{"s":"Bearer\traw_tab_tok"}"#,
        r#"{"s":"[REDACTED_AUTH] Bearer raw_second_tok"}"#,
        r#"{"s":"key=raw_secret_val"}"#,
        r#"{"s":"jwt=raw_jwt_val"}"#,
        r#"{"s":"dst=hidden.node.local"}"#,
        r#"{"s":"10.99.0.0/16"}"#,
        r#"{"s":"2001:db8:1234::/48"}"#,
        r#"{"s":"203.0.113.9."}"#,
        r#"{"s":"secret-node.myvpn.example."}"#,
        r#"{"s":"YWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWE"}"#,
        r#"{"s":"C:\\Users\\win_json_leak\\Desktop\\secret.txt"}"#,
        r#"{"s":"c:\\users\\win_case_leak\\file"}"#,
        r#"{"s":"D:\\USERS\\win_d_leak\\file"}"#,
        r#"{"s":"/users/mac_lower_leak/cfg"}"#,
        r#"{"s":"/HOME/lin_upper_leak/.config"}"#,
    ];
    for raw in raw_bypasses {
        assert!(
            sanitizer.verify_clean(raw).is_err(),
            "verify_clean failed to reject raw bypass: {raw}"
        );
    }
}

#[test]
fn p0_4_sanitize_text_truncates_before_scan_preventing_cpu_ram_amplification() {
    let sanitizer = FeedbackSanitizer::default();
    let huge = "a ".repeat(1_000_000); // ~2 MiB input
    let started = Instant::now();
    let (out, _report) = sanitizer.sanitize_text(&huge, 500);
    let elapsed = started.elapsed();
    assert!(out.chars().count() <= 500);
    assert!(
        elapsed.as_millis() < 500,
        "sanitize_text took too long ({} ms) on 2 MiB input",
        elapsed.as_millis()
    );
}

#[test]
fn p1_p2_friction_ring_worst_case_256_cjk_entries_strictly_within_512k_and_reloads() {
    let dir = unique_sec_dir("friction-dos");
    let path = dir.join("feedback-friction-ring.jsonl");
    let mut ring = FrictionRing::new(DEFAULT_FRICTION_RING_CAPACITY, Some(path.clone()));
    let sanitizer = FeedbackSanitizer::default();
    let big_cjk = "中".repeat(400); // 400 CJK chars = 1200 UTF-8 bytes
    let big_emoji = "🔥".repeat(400); // 400 4-byte emoji = 1600 UTF-8 bytes
    let keys: Vec<String> = (0..20)
        .map(|i| format!("param_skeleton_key_long_{i:02}"))
        .collect();

    for i in 0..DEFAULT_FRICTION_RING_CAPACITY {
        let draft = FrictionEventDraft {
            source: FeedbackSource::AiAgent,
            tool_or_cmd: format!("工具_{big_cjk}"),
            category: FrictionCategory::Timeout,
            error_code: Some(format!("错误_{big_cjk}")),
            latency_ms: Some(9999 + i as u64),
            retry_count: 9,
            summary: format!("事件#{i} {big_emoji}"),
            param_skeleton: keys.clone(),
        };
        let ev = ring
            .record(&draft, &sanitizer)
            .expect("record worst-case event");
        let line_len = serde_json::to_string(&ev).unwrap().len() + 1;
        assert!(
            line_len <= MAX_FRICTION_EVENT_BYTES,
            "single event {line_len} > {MAX_FRICTION_EVENT_BYTES}"
        );
    }

    let disk_bytes = fs::metadata(&path).unwrap().len();
    assert!(
        disk_bytes <= MAX_FRICTION_LOG_BYTES,
        "worst-case 256-entry log ({disk_bytes} bytes) exceeded MAX_FRICTION_LOG_BYTES ({MAX_FRICTION_LOG_BYTES})"
    );

    let mut reloaded = FrictionRing::new(DEFAULT_FRICTION_RING_CAPACITY, Some(path));
    let count = reloaded
        .load_from_disk()
        .expect("worst-case persisted log MUST reload without self-DoS");
    assert_eq!(count, DEFAULT_FRICTION_RING_CAPACITY);
    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn p1_p2_symlink_parent_blocked_and_0700_0600_permissions_enforced() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let dir = unique_sec_dir("symlink-perm");
    let outside = unique_sec_dir("outside-target");
    let sym_dir = dir.join("sym-escape");
    symlink(&outside, &sym_dir).unwrap();

    let draft = FeedbackDraft {
        summary: "Symlink guard check".to_string(),
        ..FeedbackDraft::default()
    };
    let preview = build_feedback_preview(
        &draft,
        &FeedbackSanitizer::default(),
        &FeedbackEndpoints::default(),
    )
    .unwrap();

    // Direct symlink dir & nested under symlink parent MUST be refused.
    for bad_dir in [sym_dir.clone(), sym_dir.join("nested")] {
        let err = write_local_bundle(&bad_dir, &preview, true).unwrap_err();
        assert!(
            matches!(err, FeedbackError::Io(_)),
            "expected Io refusal, got {err:?}"
        );
    }
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);

    // CrashNoticeStore & FrictionRing refuse symlinked parent directory.
    let crash_err = CrashNoticeStore::new(sym_dir.join("pending-crash.json"))
        .record_crash(
            &CrashNoticeDraft {
                module: "flx-daemon".into(),
                error_code: "E_TEST".into(),
                ..CrashNoticeDraft::default()
            },
            &FeedbackSanitizer::default(),
        )
        .unwrap_err();
    assert!(matches!(crash_err, FeedbackError::Io(_)));

    let mut ring = FrictionRing::new(16, Some(sym_dir.join("ring.jsonl")));
    let ring_err = ring
        .record(
            &FrictionEventDraft {
                tool_or_cmd: "flxctl".into(),
                summary: "symlink parent refusal".into(),
                ..FrictionEventDraft::default()
            },
            &FeedbackSanitizer::default(),
        )
        .unwrap_err();
    assert!(matches!(ring_err, FeedbackError::Io(_)));
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);

    // Positive control: real nested directory gets 0700 and files get 0600.
    let safe_dir = dir.join("safe-bundles");
    let files = write_local_bundle(&safe_dir, &preview, true).expect("safe bundle");
    assert_eq!(
        fs::metadata(&safe_dir).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(&files.json_path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        fs::metadata(&files.markdown_path)
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&outside);
}
