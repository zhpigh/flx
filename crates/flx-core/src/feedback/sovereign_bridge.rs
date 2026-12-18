//! Thin bridge projecting verified `flx` feedback previews onto `sovereign-feedback-core`
//! (`SanitizedFeedbackPreview`, 3-way `prepare_submission` `0600` local bundle, and
//! per-app `sovereign.rsi.v1` local queue).

use std::path::Path;

use crate::feedback::schema::{
    BundleFormat, FeedbackError, FeedbackPreview, HumanConfirmation, SanitizedFeedbackPreview,
    SovereignFeedbackDraft, SovereignSubmissionArtifact, SovereignSubmissionChannel,
    build_sanitized_preview, prepare_submission,
};

/// Project an already-verified `flx` [`FeedbackPreview`] into a unified
/// `sovereign_feedback_core::SanitizedFeedbackPreview` (combining `flx` VPN redaction
/// with `sovereign-feedback-core` fail-closed preview & `sovereign.rsi.v1` compatibility).
pub fn to_sovereign_feedback_preview(
    preview: &FeedbackPreview,
) -> Result<SanitizedFeedbackPreview, FeedbackError> {
    let summary = preview.payload.summary.as_str();
    let title = if summary.chars().count() <= 140 {
        summary.to_string()
    } else {
        let mut out: String = summary.chars().take(137).collect();
        out.push_str("...");
        out
    };
    let draft = SovereignFeedbackDraft {
        app_id: preview.payload.product.as_str().to_string(),
        app_version: preview.payload.env.app_version.clone(),
        os_version: preview.payload.env.os.clone(),
        category: preview.payload.kind.to_sovereign_category(),
        title,
        description: preview.payload.summary.clone(),
        include_diagnostics: preview.payload.diagnostics.stack_summary.is_some()
            || !preview.payload.diagnostics.recent_events.is_empty(),
        sanitized_log_excerpt: preview.payload.diagnostics.stack_summary.clone(),
        sanitized_config_diff: (!preview.payload.diagnostics.recent_events.is_empty())
            .then(|| preview.payload.diagnostics.recent_events.join("; ")),
        repro_steps: preview.payload.repro_steps.clone(),
        known_terms: Vec::new(),
    };
    build_sanitized_preview(&draft)
        .map_err(|e| FeedbackError::RedactionVerificationFailed(e.to_string()))
}

/// Export a `0600` local bundle directly via `sovereign_feedback_core::prepare_submission`.
pub fn export_sovereign_local_bundle(
    dir: &Path,
    preview: &FeedbackPreview,
    user_consented: bool,
) -> Result<SovereignSubmissionArtifact, FeedbackError> {
    let confirmation = if user_consented {
        HumanConfirmation::explicit_human_trigger()
    } else {
        HumanConfirmation::none()
    };
    let sov_preview = to_sovereign_feedback_preview(preview)?;
    let channel = SovereignSubmissionChannel::LocalBundle {
        output_dir: dir.to_path_buf(),
        format: BundleFormat::Both,
    };
    prepare_submission(&sov_preview, &channel, confirmation).map_err(|e| match e {
        sovereign_feedback_core::FeedbackError::SilentSubmissionForbidden => {
            FeedbackError::ConsentRequired
        }
        other => FeedbackError::RedactionVerificationFailed(other.to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feedback::{
        FeedbackDraft, FeedbackEndpoints, FeedbackKind, FeedbackProduct, FeedbackSanitizer,
        FeedbackSource, RsiFeedbackQueue, build_feedback_preview,
    };

    #[test]
    fn sovereign_feedback_bundle_and_rsi_queue_enforce_consent_and_0600() {
        let dir = std::env::temp_dir().join(format!(
            "flx-sovereign-fb-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let draft = FeedbackDraft {
            source: FeedbackSource::InApp,
            product: FeedbackProduct::Flx,
            kind: FeedbackKind::Bug,
            summary: "Tunnel reconnect slowed after sleep".to_string(),
            include_env: true,
            ..FeedbackDraft::default()
        };
        let preview = build_feedback_preview(
            &draft,
            &FeedbackSanitizer::default(),
            &FeedbackEndpoints::default(),
        )
        .expect("build preview");

        // Unconsented export MUST be rejected fail-closed
        assert!(matches!(
            export_sovereign_local_bundle(&dir.join("bundles"), &preview, false),
            Err(FeedbackError::ConsentRequired)
        ));

        // Consented export produces 0600 JSON + Markdown bundle
        let artifact = export_sovereign_local_bundle(&dir.join("bundles"), &preview, true)
            .expect("consented export");
        match artifact {
            SovereignSubmissionArtifact::LocalBundleFiles {
                json_path: Some(jp),
                markdown_path: Some(mp),
            } => {
                assert!(jp.is_file() && mp.is_file());
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    assert_eq!(
                        std::fs::metadata(&jp).unwrap().permissions().mode() & 0o777,
                        0o600
                    );
                    assert_eq!(
                        std::fs::metadata(&mp).unwrap().permissions().mode() & 0o777,
                        0o600
                    );
                }
            }
            other => panic!("unexpected artifact: {other:?}"),
        }

        // Per-app sovereign.rsi.v1 local queue writes strictly to apps/flx/feedback-queue.jsonl (0600)
        let queue = RsiFeedbackQueue::in_root("flx", dir.clone()).expect("open rsi queue");
        let sov_preview = to_sovereign_feedback_preview(&preview).expect("sovereign preview");
        let entry = queue
            .record_local_summary(&sov_preview, "local-bundle")
            .expect("record rsi summary");
        assert!(!entry.silent_network_upload);
        assert_eq!(entry.app_id, "flx");
        assert_eq!(queue.list_entries().unwrap().len(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(queue.queue_path())
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
