//! Per-app isolated local RSI friction queue (`sovereign.rsi.v1`) stored strictly under
//! `~/.config/sovereign/apps/<app>/feedback-queue.jsonl` (`0700` dir, `0600` atomic file,
//! default 0 network, 0 silent upload).

use crate::error::FeedbackError;
use crate::preview::{FeedbackCategory, SanitizedFeedbackPreview};
use crate::sanitize::verify_sanitized_clean;
use serde::{Deserialize, Serialize};
use sovereign_brain_core::{
    ensure_dir_0700, epoch_now_ms, read_file_0600, resolve_sovereign_config_dir, validate_app_id,
    write_atomic_0600,
};
use std::path::{Path, PathBuf};

/// Authoritative schema identifier for local product RSI friction review records.
pub const RSI_FEEDBACK_SCHEMA: &str = "sovereign.rsi.v1";

/// Maximum entries retained in `apps/<app>/feedback-queue.jsonl`.
pub const MAX_RSI_QUEUE_ENTRIES: usize = 256;

/// Maximum total byte size of `apps/<app>/feedback-queue.jsonl` (256 KiB).
pub const MAX_RSI_QUEUE_BYTES: u64 = 256 * 1024;

/// Sanitized local-only RSI friction summary written to `apps/<app>/feedback-queue.jsonl`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RsiFeedbackEntry {
    pub schema: String,
    pub id: String,
    pub app_id: String,
    pub category: FeedbackCategory,
    pub title: String,
    pub redacted_count: usize,
    pub channel_label: String,
    pub recorded_at_ms: u64,
    /// Strictly `false` for local queue persistence (0 background upload).
    pub silent_network_upload: bool,
}

/// Strictly app-scoped local RSI feedback queue (`<root>/apps/<app>/feedback-queue.jsonl`).
#[derive(Debug, Clone)]
pub struct RsiFeedbackQueue {
    app_id: &'static str,
    queue_path: PathBuf,
}

impl RsiFeedbackQueue {
    /// Opens the queue under `~/.config/sovereign/apps/<app>/feedback-queue.jsonl`.
    pub fn open_default(app_id: &str) -> Result<Self, FeedbackError> {
        let root = resolve_sovereign_config_dir()?;
        Self::in_root(app_id, root)
    }

    /// Opens the queue under an explicit sovereign config root (e.g. isolated unit tests).
    pub fn in_root(app_id: &str, sovereign_root: PathBuf) -> Result<Self, FeedbackError> {
        let canonical =
            validate_app_id(app_id).map_err(|_| FeedbackError::InvalidAppId(app_id.to_string()))?;
        let queue_path = sovereign_root
            .join("apps")
            .join(canonical)
            .join("feedback-queue.jsonl");
        Ok(Self {
            app_id: canonical,
            queue_path,
        })
    }

    pub const fn app_id(&self) -> &'static str {
        self.app_id
    }

    pub fn queue_path(&self) -> &Path {
        &self.queue_path
    }

    /// Records a sanitized feedback preview summary locally for future RSI review.
    ///
    /// Guarantees:
    /// - Zero networking and zero silent upload (`silent_network_upload == false`).
    /// - Re-verifies the preview is clean and matches this queue's `app_id`.
    /// - Enforces `0700` parent directory and atomic `0600` file persistence with bounded ring cap.
    pub fn record_local_summary(
        &self,
        preview: &SanitizedFeedbackPreview,
        channel_label: &str,
    ) -> Result<RsiFeedbackEntry, FeedbackError> {
        if preview.app_id != self.app_id {
            return Err(FeedbackError::InvalidAppId(format!(
                "preview app_id {:?} does not match queue owner {:?}",
                preview.app_id, self.app_id
            )));
        }
        if !preview.redaction_verified {
            return Err(FeedbackError::RedactionFailed(
                "cannot record unverified preview into RSI queue".to_string(),
            ));
        }
        verify_sanitized_clean(&preview.title, &[])?;

        let entry = RsiFeedbackEntry {
            schema: RSI_FEEDBACK_SCHEMA.to_string(),
            id: preview.id.clone(),
            app_id: self.app_id.to_string(),
            category: preview.category,
            title: preview.title.clone(),
            redacted_count: preview.redacted_count,
            channel_label: channel_label.trim().to_string(),
            recorded_at_ms: epoch_now_ms(),
            silent_network_upload: false,
        };

        let mut entries = self.list_entries()?;
        entries.push(entry.clone());
        while entries.len() > MAX_RSI_QUEUE_ENTRIES {
            entries.remove(0);
        }

        let mut lines = Vec::with_capacity(entries.len());
        for item in &entries {
            let line = serde_json::to_string(item)
                .map_err(|e| FeedbackError::Serialization(e.to_string()))?;
            lines.push(format!("{line}\n"));
        }

        // Enforce byte ceiling by keeping newest lines.
        let mut kept = Vec::new();
        let mut total_bytes = 0usize;
        for line in lines.iter().rev() {
            if total_bytes.saturating_add(line.len()) > MAX_RSI_QUEUE_BYTES as usize {
                break;
            }
            total_bytes += line.len();
            kept.push(line.as_str());
        }
        kept.reverse();

        if let Some(parent) = self.queue_path.parent() {
            ensure_dir_0700(parent)?;
        }
        write_atomic_0600(&self.queue_path, kept.concat().as_bytes())?;
        Ok(entry)
    }

    /// Reads all sanitized local RSI feedback entries for this app (strictly read-only).
    pub fn list_entries(&self) -> Result<Vec<RsiFeedbackEntry>, FeedbackError> {
        let Some(raw) = read_file_0600(&self.queue_path, MAX_RSI_QUEUE_BYTES)? else {
            return Ok(Vec::new());
        };
        let text = std::str::from_utf8(&raw).map_err(|e| {
            FeedbackError::Serialization(format!("invalid UTF-8 in RSI queue: {e}"))
        })?;
        let mut out = Vec::new();
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let entry: RsiFeedbackEntry = serde_json::from_str(trimmed)
                .map_err(|e| FeedbackError::Serialization(e.to_string()))?;
            out.push(entry);
        }
        Ok(out)
    }
}
