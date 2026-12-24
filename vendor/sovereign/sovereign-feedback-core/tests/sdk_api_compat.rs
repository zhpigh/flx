//! v1.5 Public SDK API compatibility lock for `sovereign-feedback-core`.
//! Guarantees zero accidental breaking changes for all 5 sibling apps (`ori/emo/flx/mgo/sen`).

use sovereign_feedback_core::{
    build_sanitized_preview, percent_encode, prepare_submission, sanitize_text,
    verify_sanitized_clean, FeedbackCategory, FeedbackDraft, HumanConfirmation, RsiFeedbackQueue,
    SubmissionChannel, RSI_FEEDBACK_SCHEMA,
};

#[test]
fn sdk_api_compat_feedback_core_contract() {
    assert_eq!(RSI_FEEDBACK_SCHEMA, "sovereign.rsi.v1");
    assert_eq!(percent_encode("a b"), "a%20b");

    let sample = format!(
        "leak sk-abc12345678901234567890 at {}/alice/secret.txt",
        "/Users"
    );
    let sanitized = sanitize_text(&sample, &[], 512);
    assert!(!sanitized.text.contains("sk-abc12345678901234567890"));
    assert!(!sanitized.text.contains("alice/secret.txt"));
    assert!(verify_sanitized_clean(&sanitized.text, &[]).is_ok());

    let draft = FeedbackDraft {
        app_id: "jvs".to_string(),
        app_version: "1.0.0".to_string(),
        os_version: "macOS".to_string(),
        category: FeedbackCategory::BugReport,
        title: "Compact check".to_string(),
        description: "Test description without secrets".to_string(),
        include_diagnostics: false,
        sanitized_log_excerpt: None,
        sanitized_config_diff: None,
        repro_steps: vec![],
        known_terms: vec![],
    };
    let preview = build_sanitized_preview(&draft).expect("sanitized preview");
    assert!(preview.redaction_verified);

    // Default zero silent upload: unconfirmed submission MUST fail.
    let unconfirmed = prepare_submission(
        &preview,
        &SubmissionChannel::GitHubIssue {
            repo: "zhpigh/jvs".to_string(),
        },
        HumanConfirmation::none(),
    );
    assert!(unconfirmed.is_err());

    // Local isolated RSI friction queue accepts verified previews.
    let tmp = std::env::temp_dir().join(format!("jvs-fb-sdk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let q = RsiFeedbackQueue::in_root("jvs", tmp.clone()).expect("queue");
    let rec = q
        .record_local_summary(&preview, "local_only")
        .expect("record");
    assert!(!rec.silent_network_upload);
    let _ = std::fs::remove_dir_all(&tmp);
}
