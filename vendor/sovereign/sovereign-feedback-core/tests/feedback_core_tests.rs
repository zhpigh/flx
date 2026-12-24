use sovereign_feedback_core::{
    build_sanitized_preview, percent_encode, prepare_submission, sanitize_text,
    verify_sanitized_clean, BundleFormat, FeedbackCategory, FeedbackDraft, FeedbackError,
    HumanConfirmation, RsiFeedbackQueue, SubmissionArtifact, SubmissionChannel,
    RSI_FEEDBACK_SCHEMA,
};
use sovereign_proto::{FEEDBACK_PROTOCOL, MAX_GITHUB_URL_LEN, MAX_MAILTO_URL_LEN};
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

fn unique_tmp_dir(tag: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "sovereign-feedback-test-{tag}-{}-{n}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp test dir");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).expect("chmod 0700");
    dir
}

#[test]
fn redacts_secrets_tokens_bearer_paths_emails_ips_and_preserves_timestamps() {
    let draft = FeedbackDraft {
        app_id: "jvs".to_string(),
        app_version: "0.8.0".to_string(),
        os_version: "macOS 15.2".to_string(),
        category: FeedbackCategory::BugReport,
        title: "Crash at 14:32:08 opening /Users/alice/Documents/notes.md".to_string(),
        description: concat!(
            "Contact me at alice.smith@example.com from 203.0.113.42:8443 or 2001:db8::1.\n",
            "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.payload.sig\n",
            "Keys: sk-proj-1234567890abcdef ghp_1234567890abcdef AIzaSyD-1234567890abcdefGHIJ\n",
            "github_pat_11AAAAAA0123456789_secret password=superSecret99 api_key=raw_key_888\n",
            "-----BEGIN RSA PRIVATE KEY-----\nMIIEowIBAAKCAQEAtest\n-----END RSA PRIVATE KEY-----\n",
            "Windows path C:\\Users\\bob\\app.log and linux /home/carol/.config/jvs"
        )
        .to_string(),
        include_diagnostics: true,
        sanitized_log_excerpt: Some(
            "14:32:08 ERROR reading /Users/alice/.config/sovereign/vault.enc via secret-node.internal"
                .to_string(),
        ),
        sanitized_config_diff: Some("token=tok_secret_value_12345".to_string()),
        repro_steps: vec!["Open /Users/alice/Projects/demo".to_string()],
        known_terms: vec!["secret-node.internal".to_string()],
    };

    let preview = build_sanitized_preview(&draft).expect("build sanitized preview");
    assert_eq!(preview.schema, FEEDBACK_PROTOCOL);
    assert!(preview.redaction_verified);
    assert!(
        preview.redacted_count >= 12,
        "expected >= 12 redactions, got {}",
        preview.redacted_count
    );

    // Home paths stripped cleanly to `~/`
    assert!(
        preview.title.contains("~/Documents/notes.md"),
        "title should replace /Users/alice/ with ~/: {}",
        preview.title
    );
    // HH:MM:SS timestamps must NOT be mistaken for IPv6
    assert!(preview.title.contains("14:32:08"));
    assert!(preview
        .sanitized_log_excerpt
        .as_deref()
        .unwrap()
        .contains("14:32:08"));
    assert!(preview
        .sanitized_log_excerpt
        .as_deref()
        .unwrap()
        .contains("~/.config/sovereign/vault.enc"));
    assert!(preview.description.contains("~/app.log"));
    assert!(preview.description.contains("~/.config/jvs"));

    // Zero plaintext secrets, paths, emails, IPs, PEM keys, or known terms in either preview or JSON
    for haystack in [&preview.human_readable_preview, &preview.json_plaintext] {
        for forbidden in [
            "/Users/alice",
            "/home/carol",
            "C:\\Users\\bob",
            "alice.smith@example.com",
            "203.0.113.42",
            "2001:db8::1",
            "eyJhbGci",
            "sk-proj-",
            "ghp_1234",
            "AIzaSyD",
            "github_pat_",
            "superSecret99",
            "raw_key_888",
            "MIIEowIBAAKCAQEAtest",
            "secret-node.internal",
            "tok_secret_value_12345",
        ] {
            assert!(
                !haystack.contains(forbidden),
                "leaked forbidden value {forbidden:?} in output:\n{haystack}"
            );
        }
    }

    // Seamless interop with sovereign-proto FeedbackPayload
    let proto_payload = preview
        .to_proto_payload()
        .expect("convert to sovereign_proto::FeedbackPayload");
    assert!(proto_payload.redaction_verified);
}

#[test]
fn include_diagnostics_false_strips_log_and_config_diff() {
    let draft = FeedbackDraft {
        app_id: "flx".to_string(),
        app_version: "0.8.0".to_string(),
        os_version: "macOS 15.2".to_string(),
        category: FeedbackCategory::FeatureIdea,
        title: "Add quick route toggle".to_string(),
        description: "Would love a compact toggle in settings.".to_string(),
        include_diagnostics: false,
        sanitized_log_excerpt: Some("should not appear".to_string()),
        sanitized_config_diff: Some("should also not appear".to_string()),
        repro_steps: vec![],
        known_terms: vec![],
    };

    let preview = build_sanitized_preview(&draft).expect("build preview");
    assert_eq!(preview.sanitized_log_excerpt, None);
    assert_eq!(preview.sanitized_config_diff, None);
    assert!(!preview.human_readable_preview.contains("should not appear"));
}

#[test]
fn three_channels_enforce_explicit_human_confirmation_url_encoding_truncation_and_0600_export() {
    let long_desc = "Repeated friction note with 中文 & spaces ?#= ".repeat(80);
    let draft = FeedbackDraft {
        app_id: "mgo".to_string(),
        app_version: "0.8.0".to_string(),
        os_version: "macOS 15.2".to_string(),
        category: FeedbackCategory::ExperienceFriction,
        title: "Window focus lag after sleep".to_string(),
        description: long_desc,
        include_diagnostics: true,
        sanitized_log_excerpt: Some("trace at /Users/bob/dev/app.rs".to_string()),
        sanitized_config_diff: None,
        repro_steps: vec![],
        known_terms: vec![],
    };
    let preview = build_sanitized_preview(&draft).expect("build preview");

    let out_dir = unique_tmp_dir("bundle");

    // 1. Default / unconfirmed MUST fail closed across ALL 3 channels (0 silent upload!)
    for chan in [
        SubmissionChannel::GitHubIssue {
            repo: "zhpigh/jvs".to_string(),
        },
        SubmissionChannel::Mailto {
            recipient: "feedback@example.org".to_string(),
        },
        SubmissionChannel::LocalBundle {
            output_dir: out_dir.clone(),
            format: BundleFormat::Both,
        },
    ] {
        let err = prepare_submission(&preview, &chan, HumanConfirmation::none()).unwrap_err();
        assert!(
            matches!(err, FeedbackError::SilentSubmissionForbidden),
            "expected SilentSubmissionForbidden, got {err:?}"
        );
    }

    // 2. GitHubIssue: strictly URL-encoded and capped safely (no broken `%XX` tail!)
    let gh = prepare_submission(
        &preview,
        &SubmissionChannel::GitHubIssue {
            repo: "zhpigh/jvs".to_string(),
        },
        HumanConfirmation::explicit_human_trigger(),
    )
    .expect("github url");
    match gh {
        SubmissionArtifact::GitHubIssueUrl {
            url,
            truncated,
            max_len,
        } => {
            assert_eq!(max_len, MAX_GITHUB_URL_LEN);
            assert!(url.starts_with("https://github.com/zhpigh/jvs/issues/new?"));
            assert!(url.len() <= MAX_GITHUB_URL_LEN);
            assert!(truncated);
            assert!(!url.contains(' '));
            assert!(!url.ends_with('%'));
            assert!(
                !url.as_bytes()[url.len().saturating_sub(2)..].starts_with(b"%"),
                "must not truncate inside a %XX sequence"
            );
            assert!(!url.contains("bob"));
        }
        other => panic!("expected GitHubIssueUrl, got {other:?}"),
    }

    // 3. Mailto: strictly URL-encoded and capped safely
    let mail = prepare_submission(
        &preview,
        &SubmissionChannel::Mailto {
            recipient: "feedback@example.org".to_string(),
        },
        HumanConfirmation::explicit_human_trigger(),
    )
    .expect("mailto url");
    match mail {
        SubmissionArtifact::MailtoUrl {
            url,
            truncated,
            max_len,
        } => {
            assert_eq!(max_len, MAX_MAILTO_URL_LEN);
            assert!(url.starts_with("mailto:feedback@example.org?subject="));
            assert!(url.len() <= MAX_MAILTO_URL_LEN);
            assert!(truncated);
            assert!(!url.contains(' '));
        }
        other => panic!("expected MailtoUrl, got {other:?}"),
    }

    // 4. LocalBundle: atomic `0600` `.json` + `.md` export
    let local = prepare_submission(
        &preview,
        &SubmissionChannel::LocalBundle {
            output_dir: out_dir.clone(),
            format: BundleFormat::Both,
        },
        HumanConfirmation::explicit_human_trigger(),
    )
    .expect("local bundle export");
    match local {
        SubmissionArtifact::LocalBundleFiles {
            json_path,
            markdown_path,
        } => {
            let jp = json_path.expect("json path");
            let mp = markdown_path.expect("markdown path");
            let j_mode = fs::metadata(&jp).unwrap().permissions().mode() & 0o777;
            let m_mode = fs::metadata(&mp).unwrap().permissions().mode() & 0o777;
            assert_eq!(j_mode, 0o600, "json bundle must be 0600");
            assert_eq!(m_mode, 0o600, "markdown bundle must be 0600");

            let j_content = fs::read_to_string(&jp).unwrap();
            let m_content = fs::read_to_string(&mp).unwrap();
            assert!(!j_content.contains("bob"));
            assert!(!m_content.contains("bob"));
            assert!(m_content.contains("~/dev/app.rs"));
        }
        other => panic!("expected LocalBundleFiles, got {other:?}"),
    }

    // 5. Symlink directory attack is rejected fail-closed!
    let symlink_dir = out_dir.join("evil-link");
    symlink(&out_dir, &symlink_dir).expect("create symlink");
    let sym_err = prepare_submission(
        &preview,
        &SubmissionChannel::LocalBundle {
            output_dir: symlink_dir,
            format: BundleFormat::Json,
        },
        HumanConfirmation::explicit_human_trigger(),
    )
    .unwrap_err();
    assert!(matches!(sym_err, FeedbackError::InsecurePermissions(_)));

    // 6. Tampered preview with raw secret fails closed inside prepare_submission
    let mut tampered = preview.clone();
    tampered
        .human_readable_preview
        .push_str("\nsk-live-leaked123456789");
    let leak_err = prepare_submission(
        &tampered,
        &SubmissionChannel::GitHubIssue {
            repo: "zhpigh/jvs".to_string(),
        },
        HumanConfirmation::explicit_human_trigger(),
    )
    .unwrap_err();
    assert!(matches!(leak_err, FeedbackError::RedactionFailed(_)));

    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn rsi_local_feedback_queue_is_app_isolated_0600_and_zero_network() {
    let root = unique_tmp_dir("rsi-queue");

    let draft = FeedbackDraft {
        app_id: "ori".to_string(),
        app_version: "0.8.0".to_string(),
        os_version: "macOS 15.2".to_string(),
        category: FeedbackCategory::ExperienceFriction,
        title: "Shortcut conflict on /Users/alice/app".to_string(),
        description: "Hotkey hint was slightly delayed.".to_string(),
        include_diagnostics: false,
        sanitized_log_excerpt: None,
        sanitized_config_diff: None,
        repro_steps: vec![],
        known_terms: vec![],
    };
    let preview = build_sanitized_preview(&draft).expect("build preview");

    let ori_queue = RsiFeedbackQueue::in_root("ori", root.clone()).expect("open ori queue");
    let entry = ori_queue
        .record_local_summary(&preview, "local_bundle")
        .expect("record local summary");
    assert_eq!(entry.schema, RSI_FEEDBACK_SCHEMA);
    assert_eq!(entry.app_id, "ori");
    assert!(!entry.silent_network_upload);
    assert!(entry.title.contains("~/app"));

    // Verify on-disk path & strict 0600 permissions under apps/ori/
    assert_eq!(
        ori_queue.queue_path(),
        root.join("apps/ori/feedback-queue.jsonl")
    );
    let mode = fs::metadata(ori_queue.queue_path())
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);

    let items = ori_queue.list_entries().expect("read back queue");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, preview.id);

    // Cross-app write into sibling queue is rejected!
    let flx_queue = RsiFeedbackQueue::in_root("flx", root.clone()).expect("open flx queue");
    assert!(matches!(
        flx_queue.record_local_summary(&preview, "local_bundle"),
        Err(FeedbackError::InvalidAppId(_))
    ));
    assert!(flx_queue.list_entries().unwrap().is_empty());

    // Helper sanity checks
    assert_eq!(percent_encode("a b+c"), "a%20b%2Bc");
    let out = sanitize_text("email test@foo.bar", &[], 200);
    assert_eq!(out.text, "email [REDACTED_EMAIL]");
    assert!(verify_sanitized_clean(&out.text, &[]).is_ok());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn rejects_empty_fields_invalid_channels_and_scrubs_proxy_uris() {
    let empty_draft = FeedbackDraft {
        app_id: "jvs".to_string(),
        app_version: "0.8.0".to_string(),
        os_version: "macOS 15.2".to_string(),
        category: FeedbackCategory::BugReport,
        title: "   ".to_string(),
        description: "desc".to_string(),
        include_diagnostics: false,
        sanitized_log_excerpt: None,
        sanitized_config_diff: None,
        repro_steps: vec![],
        known_terms: vec![],
    };
    assert!(matches!(
        build_sanitized_preview(&empty_draft),
        Err(FeedbackError::EmptyField("title"))
    ));

    let proxy_draft = FeedbackDraft {
        app_id: "flx".to_string(),
        app_version: "0.8.0".to_string(),
        os_version: "macOS 15.2".to_string(),
        category: FeedbackCategory::BugReport,
        title: "Node connect error".to_string(),
        description: "Failed on vless://uuid-123@node.example:443?security=reality".to_string(),
        include_diagnostics: false,
        sanitized_log_excerpt: None,
        sanitized_config_diff: None,
        repro_steps: vec![],
        known_terms: vec![],
    };
    let preview = build_sanitized_preview(&proxy_draft).expect("sanitize proxy uri");
    assert!(!preview.description.contains("vless://"));
    assert!(preview.redacted_count >= 1);

    assert!(matches!(
        prepare_submission(
            &preview,
            &SubmissionChannel::GitHubIssue {
                repo: "bad repo/with space".to_string(),
            },
            HumanConfirmation::explicit_human_trigger(),
        ),
        Err(FeedbackError::InvalidPath(_))
    ));
    assert!(matches!(
        prepare_submission(
            &preview,
            &SubmissionChannel::Mailto {
                recipient: "not-an-email".to_string(),
            },
            HumanConfirmation::explicit_human_trigger(),
        ),
        Err(FeedbackError::InvalidPath(_))
    ));
}
