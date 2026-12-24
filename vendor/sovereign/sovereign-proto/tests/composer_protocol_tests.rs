use sovereign_proto::{
    classify_attachment_kind, fold_long_paste, fold_long_paste_default, scrub_sync_text,
    validate_attachment_path, ComposerAttachment, ComposerAttachmentKind, ComposerDraft,
    ComposerDraftSaveOutcome, ComposerDraftStore, ComposerPendingQueue, ComposerRecallRing,
    ComposerStoreError, PasteFoldResult, ProtoError, COMPOSER_DRAFT_FILENAME, COMPOSER_PROTOCOL,
    DEFAULT_PENDING_QUEUE_CAPACITY, DEFAULT_RECALL_CAPACITY, REDACTED_MARKER,
};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(unix)]
use std::os::unix::fs::{symlink, PermissionsExt};

fn temp_app_dir(tag: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let dir = std::env::temp_dir().join(format!("sovereign-composer-test-{tag}-{pid}-{seq}"));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn synthetic_home_path(user: &str, rel: &str) -> String {
    let prefix = ["/Users", "/"].concat();
    format!("{prefix}{user}/{rel}")
}

#[test]
fn attachment_classification_and_path_safety() {
    // 1. Extension-based classification
    assert_eq!(
        classify_attachment_kind("diagram.PNG", None, false),
        ComposerAttachmentKind::Image
    );
    assert_eq!(
        classify_attachment_kind("release.tar.gz", None, false),
        ComposerAttachmentKind::Archive
    );
    assert_eq!(
        classify_attachment_kind("sample.html", None, false),
        ComposerAttachmentKind::File
    );
    assert_eq!(
        classify_attachment_kind("workspace/docs", None, true),
        ComposerAttachmentKind::Folder
    );

    // 2. MIME-based override for extensionless blobs
    assert_eq!(
        classify_attachment_kind("clipboard_blob", Some("image/webp; charset=binary"), false),
        ComposerAttachmentKind::Image
    );
    assert_eq!(
        classify_attachment_kind("bundle_blob", Some("application/zip"), false),
        ComposerAttachmentKind::Archive
    );

    // 3. Full typed construction
    let img_path = synthetic_home_path("alice", "Desktop/screenshot.png");
    let img = ComposerAttachment::from_path(&img_path, None, false, 48_120, 1, Some((1440, 900)))
        .expect("valid image");
    assert_eq!(img.chip_label(), "图片 #1");
    match &img {
        ComposerAttachment::Image {
            index,
            mime,
            width,
            height,
            bytes,
            ..
        } => {
            assert_eq!(*index, 1);
            assert_eq!(mime, "image/png");
            assert_eq!((*width, *height), (1440, 900));
            assert_eq!(*bytes, 48_120);
        }
        other => panic!("expected Image, got {other:?}"),
    }

    let doc = ComposerAttachment::from_path("notes/report.md", None, false, 2048, 1, None)
        .expect("valid file");
    assert_eq!(doc.chip_label(), "report.md");
    assert!(matches!(
        doc,
        ComposerAttachment::File { ref ext, .. } if ext == "md"
    ));

    let folder = ComposerAttachment::from_path("projects/demo/", None, true, 0, 1, None)
        .expect("valid folder");
    assert_eq!(folder.chip_label(), "demo/");

    let archive = ComposerAttachment::from_path("dist/app.zip", None, false, 90_000, 1, None)
        .expect("valid archive");
    assert_eq!(archive.chip_label(), "app.zip");

    // 4. Path safety rejections
    assert!(matches!(
        validate_attachment_path("   "),
        Err(ProtoError::EmptyField("path"))
    ));
    assert!(matches!(
        validate_attachment_path("bad\0path.png"),
        Err(ProtoError::InvalidArgument(_))
    ));
    assert!(matches!(
        validate_attachment_path("bad\npath.png"),
        Err(ProtoError::InvalidArgument(_))
    ));
    assert!(matches!(
        validate_attachment_path("../../etc/passwd"),
        Err(ProtoError::InvalidArgument(_))
    ));
    assert!(matches!(
        ComposerAttachment::from_path("pic.png", None, false, 100, 0, None),
        Err(ProtoError::InvalidArgument(_))
    ));
}

#[test]
fn sync_summary_never_leaks_user_home_paths_or_secrets() {
    let home_img = synthetic_home_path("alice", "Desktop/secret-sk-live-abcdef12345678.png");
    let home_doc = synthetic_home_path("bob", "Documents/report.html");
    let home_dir = synthetic_home_path("carol", "Workspace/demo");

    let mut draft = ComposerDraft::new("sess_01");
    draft.text =
        format!("请看 {home_doc}，Bearer eyJhbGciOiJIUzI1NiJ9.secret.sig 和 password=topsecret");
    draft
        .add_attachment(
            ComposerAttachment::from_path(&home_img, None, false, 1024, 1, Some((640, 480)))
                .unwrap(),
        )
        .unwrap();
    draft
        .add_attachment(
            ComposerAttachment::from_path(&home_doc, None, false, 512, 2, None).unwrap(),
        )
        .unwrap();
    draft
        .add_attachment(ComposerAttachment::from_path(&home_dir, None, true, 0, 2, None).unwrap())
        .unwrap();

    let summary = draft.to_sync_summary();
    let json = serde_json::to_string(&summary).unwrap();

    let forbidden_prefix = ["/Users", "/"].concat();
    assert!(
        !json.contains(&forbidden_prefix),
        "sync payload leaked user home prefix: {json}"
    );
    assert!(
        !json.contains("alice"),
        "sync payload leaked username: {json}"
    );
    assert!(
        !json.contains("bob"),
        "sync payload leaked username: {json}"
    );
    assert!(
        !json.contains("carol"),
        "sync payload leaked username: {json}"
    );
    assert!(
        !json.contains("eyJhbGci"),
        "sync payload leaked bearer token: {json}"
    );
    assert!(
        !json.contains("topsecret"),
        "sync payload leaked password: {json}"
    );
    assert!(
        !json.contains("sk-live-"),
        "sync payload leaked API key: {json}"
    );

    // Direct scrub helper covers macOS, Linux, and Windows user paths
    let win_path = ["C:\\", "Users\\", "dave\\notes.txt"].concat();
    let scrubbed = scrub_sync_text(&format!(
        "mac={home_doc} linux=/home/eve/a.txt win={win_path}"
    ));
    assert!(!scrubbed.contains(&forbidden_prefix));
    assert!(!scrubbed.contains("/home/eve"));
    assert!(!scrubbed.contains("C:\\Users\\"));
    assert!(scrubbed.contains("~/Documents/report.html"));
    assert!(scrubbed.contains("~/a.txt"));
    assert!(scrubbed.contains("~\\notes.txt"));
}

#[test]
fn fold_long_paste_handles_short_long_chars_multiline_and_secrets() {
    // Short text returns inline verbatim
    let short = "帮我把图片里的表格整理一下";
    assert_eq!(
        fold_long_paste_default(short),
        PasteFoldResult::Inline(short.to_string())
    );

    // Boundary exact threshold (600 chars, 1 line) stays inline
    let exact_600 = "中".repeat(600);
    assert_eq!(
        fold_long_paste_default(&exact_600),
        PasteFoldResult::Inline(exact_600.clone())
    );

    // Over char threshold (1240 chars) folds into FoldedPaste with grouped label
    let long_text = format!("Token sk-prod-1234567890abcdef {}", "文".repeat(1240 - 31));
    let folded = fold_long_paste_default(&long_text);
    assert!(folded.is_folded());
    let att = folded.as_attachment().expect("folded attachment");
    assert_eq!(att.chip_label(), "粘贴文本 · 1,240 字");
    match att {
        ComposerAttachment::FoldedPaste {
            id,
            char_count,
            line_count,
            preview,
            redacted_body,
        } => {
            assert!(id.starts_with("paste_"));
            assert_eq!(id.len(), 18);
            assert_eq!(*char_count, 1240);
            assert_eq!(*line_count, 1);
            assert!(!redacted_body.contains("sk-prod-"));
            assert!(redacted_body.contains(REDACTED_MARKER));
            assert!(!preview.contains("sk-prod-"));
            assert!(preview.ends_with('…'));
        }
        other => panic!("expected FoldedPaste, got {other:?}"),
    }

    // Over line threshold (16 short lines) folds even when char_count < 600
    let multiline = (1..=16)
        .map(|i| format!("line {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(multiline.chars().count() < 600);
    let folded_lines = fold_long_paste(&multiline, 600, 15);
    match folded_lines {
        PasteFoldResult::Folded(ComposerAttachment::FoldedPaste { line_count, .. }) => {
            assert_eq!(line_count, 16);
        }
        other => panic!("expected FoldedPaste for 16 lines, got {other:?}"),
    }
}

#[test]
fn draft_store_atomic_0600_redaction_and_corrupt_quarantine() {
    let dir = temp_app_dir("atomic-0600");
    let store = ComposerDraftStore::new(&dir);
    assert_eq!(store.path(), dir.join(COMPOSER_DRAFT_FILENAME));

    let mut draft = ComposerDraft::new("main_session");
    draft.text = "连接 key=sk-live-0123456789abcdef password=my_secret_pw".to_string();
    draft
        .add_attachment(
            ComposerAttachment::from_path("sample.html", None, false, 4096, 1, None).unwrap(),
        )
        .unwrap();

    let saved = store.save(&draft).expect("save draft");
    assert!(matches!(saved, ComposerDraftSaveOutcome::Saved { .. }));

    // Verify file & dir permissions on Unix
    #[cfg(unix)]
    {
        let file_mode = fs::metadata(store.path()).unwrap().permissions().mode() & 0o7777;
        assert_eq!(file_mode, 0o600, "draft file must be strictly 0600");
        let dir_mode = fs::metadata(&dir).unwrap().permissions().mode() & 0o7777;
        assert_eq!(dir_mode, 0o700, "app dir must be 0700");
    }

    // Raw bytes on disk must be redacted (no plaintext secret ever persisted)
    let disk_raw = fs::read_to_string(store.path()).unwrap();
    assert!(!disk_raw.contains("sk-live-0123456789abcdef"));
    assert!(!disk_raw.contains("my_secret_pw"));
    assert!(disk_raw.contains(REDACTED_MARKER));

    // Clean reload
    let loaded = store.load().expect("load draft");
    assert!(!loaded.recovered_from_corrupt);
    assert!(loaded.quarantined_corrupt_path.is_none());
    let restored = loaded.draft.expect("draft present");
    assert_eq!(restored.protocol, COMPOSER_PROTOCOL);
    assert_eq!(restored.session_id, "main_session");
    assert_eq!(restored.attachments.len(), 1);

    // Corrupt file -> quarantine to composer-draft.json.corrupt.<epoch_ms> (0600) & recover
    fs::write(store.path(), b"{ broken json !!!").unwrap();
    let recovered = store.load().expect("corrupt recovery");
    assert!(recovered.recovered_from_corrupt);
    assert!(recovered.draft.is_none());
    let backup = recovered
        .quarantined_corrupt_path
        .expect("backup path returned");
    assert!(backup.exists());
    assert!(backup
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("composer-draft.json.corrupt."));
    assert!(!store.path().exists(), "primary corrupt file moved aside");

    #[cfg(unix)]
    {
        let backup_mode = fs::metadata(&backup).unwrap().permissions().mode() & 0o7777;
        assert_eq!(backup_mode, 0o600, "quarantined backup must remain 0600");
    }

    // Duplicate keys also trigger corrupt quarantine
    fs::write(
        store.path(),
        br#"{"protocol":"sovereign.composer.v1","protocol":"sovereign.composer.v1","session_id":"s","text":"","updated_at_ms":1}"#,
    )
    .unwrap();
    let dup_recovered = store.load().expect("duplicate key quarantine");
    assert!(dup_recovered.recovered_from_corrupt);
    assert!(dup_recovered.draft.is_none());

    // Symlink target refused fail-closed on both load and save
    #[cfg(unix)]
    {
        let decoy = dir.join("decoy.json");
        fs::write(&decoy, b"{}").unwrap();
        symlink(&decoy, store.path()).unwrap();
        assert!(matches!(
            store.load(),
            Err(ComposerStoreError::SymlinkForbidden(_))
        ));
        assert!(matches!(
            store.save(&draft),
            Err(ComposerStoreError::SymlinkForbidden(_))
        ));
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn draft_store_fail_closed_when_privacy_mask_active() {
    let dir = temp_app_dir("privacy-mask");
    let store = ComposerDraftStore::new(&dir);

    let mut normal_draft = ComposerDraft::new("private_sess");
    normal_draft.text = "敏感草稿绝不落盘".to_string();

    // Explicit privacy_mask=true parameter must skip disk write completely
    let res1 = store
        .save_with_privacy(&normal_draft, true)
        .expect("fail-closed skip");
    assert_eq!(res1, ComposerDraftSaveOutcome::SkippedPrivacyMask);
    assert!(
        !store.path().exists(),
        "draft file must NOT be created when privacy_mask == true"
    );
    assert!(
        !dir.exists(),
        "app dir should not even be created when privacy_mask == true"
    );

    // Draft-level privacy_mask=true flag must also fail-closed on save()
    let mut masked_draft = normal_draft.clone();
    masked_draft.privacy_mask = true;
    let res2 = store.save(&masked_draft).expect("fail-closed skip");
    assert_eq!(res2, ComposerDraftSaveOutcome::SkippedPrivacyMask);
    assert!(!store.path().exists());

    // Sync summary also withholds text preview when privacy_mask == true
    let summary = masked_draft.to_sync_summary();
    assert!(summary.privacy_mask);
    assert!(summary.redacted_text_preview.is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn recall_ring_bounded_32_and_up_down_navigation() {
    let mut ring = ComposerRecallRing::new();
    assert_eq!(ring.capacity(), DEFAULT_RECALL_CAPACITY);
    assert_eq!(ring.capacity(), 32);

    // Push 40 prompts -> keeps latest 32 (#9..=#40)
    for i in 1..=40 {
        ring.push(format!("prompt #{i}"));
    }
    assert_eq!(ring.len(), 32);
    assert_eq!(
        ring.entries().front().map(String::as_str),
        Some("prompt #9")
    );
    assert_eq!(
        ring.entries().back().map(String::as_str),
        Some("prompt #40")
    );

    // Consecutive duplicate is ignored
    ring.push("prompt #40");
    assert_eq!(ring.len(), 32);

    // Blank entry is ignored
    ring.push("   ");
    assert_eq!(ring.len(), 32);

    // Non-empty box pressing ↑ does not hijack editing
    assert_eq!(ring.recall_up("正在编辑中"), None);
    assert!(!ring.is_recalling());

    // Empty box pressing ↑ recalls newest, then older
    assert_eq!(ring.recall_up(""), Some("prompt #40"));
    assert!(ring.is_recalling());
    assert_eq!(ring.recall_up("prompt #40"), Some("prompt #39"));
    assert_eq!(ring.recall_up("prompt #39"), Some("prompt #38"));

    // Pressing ↓ walks forward and exits cleanly back to empty draft
    assert_eq!(ring.recall_down().as_deref(), Some("prompt #39"));
    assert_eq!(ring.recall_down().as_deref(), Some("prompt #40"));
    assert_eq!(ring.recall_down().as_deref(), Some(""));
    assert!(!ring.is_recalling());
    assert_eq!(ring.recall_down(), None);

    // Walk all the way to oldest and clamp
    let mut last = "";
    for _ in 0..40 {
        last = ring.recall_up("").unwrap();
    }
    assert_eq!(last, "prompt #9");
}

#[test]
fn pending_queue_bounded_16_cancel_and_estop_drain() {
    let mut q = ComposerPendingQueue::new();
    assert_eq!(q.capacity(), DEFAULT_PENDING_QUEUE_CAPACITY);
    assert_eq!(q.capacity(), 16);

    // Empty turn rejected
    assert!(matches!(
        q.enqueue("   ", vec![], 100),
        Err(ProtoError::EmptyField("text"))
    ));

    // Fill to capacity 16
    let mut ids = Vec::new();
    for i in 1..=16 {
        let item = q
            .enqueue(format!("queued turn {i}"), vec![], 1000 + i as u64)
            .expect("enqueue within capacity");
        ids.push(item.id);
    }
    assert_eq!(q.len(), 16);

    // 17th item rejected
    assert!(matches!(
        q.enqueue("overflow", vec![], 2000),
        Err(ProtoError::PayloadTooLarge {
            actual: 17,
            max: 16
        })
    ));

    // Peek + dequeue FIFO
    assert_eq!(q.peek().unwrap().text, "queued turn 1");
    let first = q.dequeue().unwrap();
    assert_eq!(first.text, "queued turn 1");
    assert_eq!(q.len(), 15);

    // Cancel a specific middle item
    let canceled = q.cancel(&ids[4]).expect("cancel 5th item");
    assert_eq!(canceled.text, "queued turn 5");
    assert_eq!(q.len(), 14);

    // E-Stop latch immediately drains all remaining pending turns
    let dropped = q.on_estop_latched();
    assert_eq!(dropped, 14);
    assert!(q.is_estop_latched());
    assert!(q.is_empty());
    assert_eq!(q.peek(), None);
    assert_eq!(q.dequeue(), None);

    // While E-Stop is latched, new enqueues fail closed
    assert!(matches!(
        q.enqueue("should fail", vec![], 3000),
        Err(ProtoError::Unauthorized(_))
    ));

    // After releasing E-Stop, queue remains empty until explicit new enqueue
    q.release_estop();
    assert!(!q.is_estop_latched());
    assert!(q.is_empty());
    let fresh = q
        .enqueue("fresh turn after reset", vec![], 4000)
        .expect("enqueue after release");
    assert_eq!(fresh.text, "fresh turn after reset");
    assert_eq!(q.len(), 1);
}

#[test]
fn draft_store_p1_nofollow_fstat_and_dir_0700() {
    // 1. Nested app_dir created with strict 0700 + file with 0600 via FD permissions
    let root = temp_app_dir("p1-nofollow");
    let nested_app_dir = root.join("nested").join("app");
    let store = ComposerDraftStore::new(&nested_app_dir);

    let mut draft = ComposerDraft::new("sess_p1");
    draft.text = "hello atomic fd permissions".to_string();
    assert!(matches!(
        store.save(&draft).unwrap(),
        ComposerDraftSaveOutcome::Saved { .. }
    ));

    #[cfg(unix)]
    {
        let dir_mode = fs::metadata(&nested_app_dir).unwrap().permissions().mode() & 0o7777;
        assert_eq!(dir_mode, 0o700);
        let file_mode = fs::metadata(store.path()).unwrap().permissions().mode() & 0o7777;
        assert_eq!(file_mode, 0o600);
    }

    // 2. Directory at draft path rejected via fstat (NotRegularFile)
    let dir_target_root = temp_app_dir("p1-not-regular");
    fs::create_dir_all(dir_target_root.join(COMPOSER_DRAFT_FILENAME)).unwrap();
    let dir_store = ComposerDraftStore::new(&dir_target_root);
    assert!(matches!(
        dir_store.load(),
        Err(ComposerStoreError::NotRegularFile(_))
    ));

    // 3. Symlink at draft path rejected atomically by O_NOFOLLOW (ELOOP -> SymlinkForbidden)
    #[cfg(unix)]
    {
        let sym_root = temp_app_dir("p1-symlink");
        fs::create_dir_all(&sym_root).unwrap();
        let target = sym_root.join("real.json");
        fs::write(&target, b"{}").unwrap();
        let sym_store = ComposerDraftStore::new(&sym_root);
        symlink(&target, sym_store.path()).unwrap();
        assert!(matches!(
            sym_store.load(),
            Err(ComposerStoreError::SymlinkForbidden(_))
        ));

        // Symlinked app_dir also refused fail-closed on save
        let real_dir = sym_root.join("real_dir");
        fs::create_dir_all(&real_dir).unwrap();
        let link_dir = sym_root.join("link_dir");
        symlink(&real_dir, &link_dir).unwrap();
        let link_store = ComposerDraftStore::new(&link_dir);
        assert!(matches!(
            link_store.save(&draft),
            Err(ComposerStoreError::SymlinkForbidden(_))
        ));

        let _ = fs::remove_dir_all(&sym_root);
    }

    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&dir_target_root);
}

#[test]
fn validate_attachment_path_rejects_leading_and_trailing_control_chars() {
    for bad in [
        "\nfoo.png",
        "foo.png\n",
        "\rfoo.png",
        "foo.png\r",
        "\tfoo.png",
        "foo.png\t",
        "\r\nfoo.png\r\n",
        "\0foo.png",
        "foo.png\0",
        "foo\x1bbar.png",
    ] {
        assert!(
            matches!(
                validate_attachment_path(bad),
                Err(ProtoError::InvalidArgument(_))
            ),
            "expected InvalidArgument for control-char path {bad:?}"
        );
    }

    // Regular spaces still trim cleanly; space-only still yields EmptyField
    assert_eq!(
        validate_attachment_path("  clean.png  ").unwrap(),
        "clean.png"
    );
    assert!(matches!(
        validate_attachment_path("   "),
        Err(ProtoError::EmptyField("path"))
    ));
}

#[test]
fn sync_summary_p1_case_insensitive_home_paths_and_privacy_mask_folded_paste() {
    let upper_prefix = ["/USERS", "/"].concat();
    let mixed_prefix = ["/uSeRs", "//"].concat();
    let double_slash_prefix = ["//Users", "///"].concat();
    let win_upper = ["C:\\\\", "USERS", "\\\\\\\\"].concat();

    let raw = format!(
        "a={upper_prefix}alice/Desktop/a.png b={mixed_prefix}bob///docs/b.md c={double_slash_prefix}carol/c.txt d=/HOME//dave/d.log e={win_upper}eve\\secret.txt"
    );
    let scrubbed = scrub_sync_text(&raw);
    let lower = scrubbed.to_ascii_lowercase();
    let forbidden_lower = ["/users", "/"].concat();
    assert!(
        !lower.contains(&forbidden_lower),
        "leaked /users/: {scrubbed}"
    );
    assert!(!lower.contains("/home/"), "leaked /home/: {scrubbed}");
    assert!(!lower.contains("alice"), "leaked username: {scrubbed}");
    assert!(!lower.contains("bob"), "leaked username: {scrubbed}");
    assert!(!lower.contains("carol"), "leaked username: {scrubbed}");
    assert!(!lower.contains("dave"), "leaked username: {scrubbed}");
    assert!(!lower.contains("eve"), "leaked username: {scrubbed}");
    assert!(scrubbed.contains("~/Desktop/a.png"));
    assert!(scrubbed.contains("///docs/b.md") || scrubbed.contains("~/docs/b.md"));
    assert!(scrubbed.contains("~/c.txt"));
    assert!(scrubbed.contains("~/d.log"));
    assert!(scrubbed.contains("~\\secret.txt"));

    // Privacy mask must ALSO mask FoldedPaste preview inside to_sync_summary()
    let secret_paste = format!("PRIVATE_MEDICAL_NOTE_XYZ {}", "内容".repeat(700));
    let folded = fold_long_paste_default(&secret_paste);
    let paste_att = folded.as_attachment().unwrap().clone();

    let mut masked_draft = ComposerDraft::new("priv_sess");
    masked_draft.privacy_mask = true;
    masked_draft.text = "PRIVATE_PROMPT_ABC".to_string();
    masked_draft.add_attachment(paste_att.clone()).unwrap();

    let masked_summary = masked_draft.to_sync_summary();
    let masked_json = serde_json::to_string(&masked_summary).unwrap();
    assert!(masked_summary.redacted_text_preview.is_empty());
    assert!(!masked_json.contains("PRIVATE_PROMPT_ABC"));
    assert!(!masked_json.contains("PRIVATE_MEDICAL_NOTE_XYZ"));
    assert_eq!(
        masked_summary.attachments[0].preview.as_deref(),
        Some(REDACTED_MARKER)
    );

    // Non-masked summary still carries scrubbed preview
    let unmasked_att = paste_att.redacted_summary_with_privacy(false);
    assert!(unmasked_att
        .preview
        .as_deref()
        .unwrap()
        .contains("PRIVATE_MEDICAL_NOTE_XYZ"));
}
