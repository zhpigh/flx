//! `sovereign.composer.v1`: cross-product reusable flagship composer protocol,
//! attachment classifier, long-paste folder, fail-closed `0600` draft store,
//! bounded recall ring, and E-Stop-safe pending execution queue.
//!
//! Pure Rust with zero external crates beyond `sovereign-proto`'s existing baseline
//! (`serde`, `serde_json`, `sha2`, `hex`, `thiserror`) so all 6 Sovereign apps
//! (`jvs`, `emo`, `ori`, `flx`, `mgo`, `sen`) can share one authoritative state core.

use crate::error::ProtoError;
use crate::redactor::{Redactor, REDACTED_MARKER};
use crate::strict_json::validate_no_duplicate_keys;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;

#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};

#[cfg(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
const UNIX_O_NOFOLLOW: i32 = 0x0100;

#[cfg(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
const UNIX_O_NONBLOCK: i32 = 0x0004;

#[cfg(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
const UNIX_ELOOP: i32 = 62;

#[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
const UNIX_O_NOFOLLOW: i32 = 0o100_000;

#[cfg(all(
    target_os = "linux",
    not(any(target_arch = "aarch64", target_arch = "arm"))
))]
const UNIX_O_NOFOLLOW: i32 = 0o400_000;

#[cfg(target_os = "linux")]
const UNIX_O_NONBLOCK: i32 = 0o4_000;

#[cfg(target_os = "linux")]
const UNIX_ELOOP: i32 = 40;

#[cfg(all(
    unix,
    not(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly",
        target_os = "linux"
    ))
))]
const UNIX_O_NOFOLLOW: i32 = 0;

#[cfg(all(
    unix,
    not(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly",
        target_os = "linux"
    ))
))]
const UNIX_O_NONBLOCK: i32 = 0;

#[cfg(all(
    unix,
    not(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly",
        target_os = "linux"
    ))
))]
const UNIX_ELOOP: i32 = 40;

/// Authoritative protocol identifier for the shared Sovereign flagship composer.
pub const COMPOSER_PROTOCOL: &str = "sovereign.composer.v1";

/// Default filename inside `<app_dir>` for atomic `0600` draft persistence.
pub const COMPOSER_DRAFT_FILENAME: &str = "composer-draft.json";

/// Default character count threshold above which pasted text folds into a chip.
pub const DEFAULT_FOLD_CHAR_THRESHOLD: usize = 600;

/// Default line count threshold above which pasted text folds into a chip.
pub const DEFAULT_FOLD_LINE_THRESHOLD: usize = 15;

/// Default bounded capacity for sent-prompt recall (`↑` / `↓`).
pub const DEFAULT_RECALL_CAPACITY: usize = 32;

/// Default bounded capacity for queued prompts submitted during active execution.
pub const DEFAULT_PENDING_QUEUE_CAPACITY: usize = 16;

/// Maximum allowed size (2 MiB) when reading or writing `composer-draft.json`.
pub const MAX_DRAFT_FILE_BYTES: usize = 2 * 1024 * 1024;

/// Maximum number of attachments allowed on a single composer draft or queued turn.
pub const MAX_ATTACHMENTS_PER_DRAFT: usize = 64;

/// Maximum preview character length for a folded paste chip.
pub const MAX_FOLDED_PREVIEW_CHARS: usize = 96;

/// Attachment category derived automatically from filesystem kind, MIME, or extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComposerAttachmentKind {
    Image,
    File,
    Folder,
    Archive,
    FoldedPaste,
}

/// Typed attachment carried by a `sovereign.composer.v1` draft or queued prompt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ComposerAttachment {
    Image {
        index: u32,
        path: String,
        mime: String,
        width: u32,
        height: u32,
        bytes: u64,
    },
    File {
        path: String,
        filename: String,
        ext: String,
        bytes: u64,
    },
    Folder {
        path: String,
        name: String,
    },
    Archive {
        path: String,
        filename: String,
        bytes: u64,
    },
    FoldedPaste {
        id: String,
        char_count: usize,
        line_count: usize,
        preview: String,
        redacted_body: String,
    },
}

/// Sync-safe, path-free, secret-redacted attachment summary safe for telemetry or cross-device sync.
///
/// Guarantees that no local filesystem path or home-directory prefix is ever leaked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposerAttachmentSummary {
    pub kind: ComposerAttachmentKind,
    pub chip_label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ext: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub char_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
}

/// Validates an attachment path: rejects control characters (including leading/trailing CR, LF,
/// TAB, NUL), empty strings, and parent-directory traversal (`..`) segments.
pub fn validate_attachment_path(raw: &str) -> Result<String, ProtoError> {
    if raw.chars().any(|c| c.is_control()) {
        return Err(ProtoError::InvalidArgument(
            "attachment path must not contain control characters".to_string(),
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ProtoError::EmptyField("path"));
    }
    for comp in Path::new(trimmed).components() {
        if matches!(comp, Component::ParentDir) {
            return Err(ProtoError::InvalidArgument(
                "attachment path must not contain parent-directory traversal ('..')".to_string(),
            ));
        }
    }
    Ok(trimmed.to_string())
}

/// Infers a canonical MIME type from a lowercased file extension (without leading dot).
pub fn infer_mime_from_ext(ext: &str) -> &'static str {
    match ext
        .trim()
        .trim_start_matches('.')
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "heif" => "image/heif",
        "bmp" => "image/bmp",
        "tif" | "tiff" => "image/tiff",
        "svg" => "image/svg+xml",
        "avif" => "image/avif",
        "ico" => "image/x-icon",
        "zip" => "application/zip",
        "tar" => "application/x-tar",
        "gz" | "tgz" | "tar.gz" => "application/gzip",
        "bz2" | "tbz2" | "tar.bz2" => "application/x-bzip2",
        "xz" | "txz" | "tar.xz" => "application/x-xz",
        "7z" => "application/x-7z-compressed",
        "rar" => "application/vnd.rar",
        "zst" | "tar.zst" => "application/zstd",
        "dmg" => "application/x-apple-diskimage",
        "pdf" => "application/pdf",
        "json" => "application/json",
        "md" => "text/markdown",
        "html" | "htm" => "text/html",
        "txt" | "log" => "text/plain",
        "csv" => "text/csv",
        _ => "application/octet-stream",
    }
}

/// Classifies an attachment using `is_dir`, optional MIME type, and file extension.
pub fn classify_attachment_kind(
    path: &str,
    mime: Option<&str>,
    is_dir: bool,
) -> ComposerAttachmentKind {
    if is_dir {
        return ComposerAttachmentKind::Folder;
    }

    if let Some(raw_mime) = mime {
        let m = raw_mime
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if m.starts_with("image/") {
            return ComposerAttachmentKind::Image;
        }
        if matches!(
            m.as_str(),
            "application/zip"
                | "application/x-zip-compressed"
                | "application/x-tar"
                | "application/gzip"
                | "application/x-gzip"
                | "application/x-bzip2"
                | "application/x-xz"
                | "application/x-7z-compressed"
                | "application/vnd.rar"
                | "application/x-rar-compressed"
                | "application/zstd"
                | "application/x-apple-diskimage"
                | "application/java-archive"
        ) {
            return ComposerAttachmentKind::Archive;
        }
    }

    let ext = extract_extension(path);
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "heif" | "bmp" | "tif" | "tiff"
        | "svg" | "avif" | "ico" => ComposerAttachmentKind::Image,
        "zip" | "tar" | "gz" | "tgz" | "tar.gz" | "bz2" | "tbz2" | "tar.bz2" | "xz" | "txz"
        | "tar.xz" | "7z" | "rar" | "zst" | "tar.zst" | "dmg" | "pkg" | "jar" | "war" | "ipa"
        | "apk" => ComposerAttachmentKind::Archive,
        _ => ComposerAttachmentKind::File,
    }
}

/// Scrubs secrets AND strips user home-directory path prefixes so sync payloads
/// never leak `/Users/...`, `/home/...`, or Windows user profile paths.
pub fn scrub_sync_text(input: &str) -> String {
    let redacted = Redactor::new().redact_str(input);
    strip_home_path_prefixes(&redacted)
}

fn is_path_segment_boundary(b: u8, sep: u8) -> bool {
    b == sep
        || b.is_ascii_whitespace()
        || matches!(b, b'"' | b'\'' | b',' | b';' | b')' | b']' | b'}')
}

fn match_home_prefix_at(bytes: &[u8], start: usize) -> Option<usize> {
    // Unix: one or more `/` + case-insensitive `users` or `home` + one or more `/` + username segment
    if bytes[start] == b'/' {
        let mut p = start;
        while p < bytes.len() && bytes[p] == b'/' {
            p += 1;
        }
        let dir_len = if bytes.len().saturating_sub(p) >= 5
            && bytes[p..p + 5].eq_ignore_ascii_case(b"users")
        {
            5
        } else if bytes.len().saturating_sub(p) >= 4
            && bytes[p..p + 4].eq_ignore_ascii_case(b"home")
        {
            4
        } else {
            0
        };
        if dir_len > 0 {
            let after_dir = p + dir_len;
            if after_dir < bytes.len() && bytes[after_dir] == b'/' {
                let mut user_start = after_dir;
                while user_start < bytes.len() && bytes[user_start] == b'/' {
                    user_start += 1;
                }
                let mut j = user_start;
                while j < bytes.len() && !is_path_segment_boundary(bytes[j], b'/') {
                    j += 1;
                }
                if j > user_start {
                    return Some(j);
                }
            }
        }
    }

    // Windows: `<drive>:\+` + case-insensitive `users` + `\+` + username segment
    if bytes[start].is_ascii_alphabetic()
        && start + 2 < bytes.len()
        && bytes[start + 1] == b':'
        && bytes[start + 2] == b'\\'
    {
        let mut p = start + 2;
        while p < bytes.len() && bytes[p] == b'\\' {
            p += 1;
        }
        if bytes.len().saturating_sub(p) >= 5 && bytes[p..p + 5].eq_ignore_ascii_case(b"users") {
            let after_dir = p + 5;
            if after_dir < bytes.len() && bytes[after_dir] == b'\\' {
                let mut user_start = after_dir;
                while user_start < bytes.len() && bytes[user_start] == b'\\' {
                    user_start += 1;
                }
                let mut j = user_start;
                while j < bytes.len() && !is_path_segment_boundary(bytes[j], b'\\') {
                    j += 1;
                }
                if j > user_start {
                    return Some(j);
                }
            }
        }
    }

    None
}

fn strip_home_path_prefixes(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < bytes.len() {
        if let Some(end) = match_home_prefix_at(bytes, i) {
            out.push('~');
            i = end;
            continue;
        }
        let ch = input[i..].chars().next().expect("valid utf8 boundary");
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

fn extract_basename(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        return "untitled".to_string();
    }
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("untitled")
        .to_string()
}

fn extract_extension(path: &str) -> String {
    let base = extract_basename(path);
    let lower = base.to_ascii_lowercase();
    for compound in [".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst"] {
        if lower.ends_with(compound) {
            return compound.trim_start_matches('.').to_string();
        }
    }
    Path::new(&base)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default()
}

fn format_thousands(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (idx, ch) in digits.chars().enumerate() {
        let remaining = digits.len() - idx;
        if idx > 0 && remaining.is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

impl ComposerAttachment {
    /// Automatically classifies a local path (with optional MIME hint & directory flag)
    /// into `Image`, `Folder`, `Archive`, or `File`, validating path safety.
    pub fn from_path(
        path: &str,
        mime: Option<&str>,
        is_dir: bool,
        bytes: u64,
        image_index: u32,
        image_dims: Option<(u32, u32)>,
    ) -> Result<Self, ProtoError> {
        let clean_path = validate_attachment_path(path)?;
        let kind = classify_attachment_kind(&clean_path, mime, is_dir);
        let base = extract_basename(&clean_path);
        let ext = extract_extension(&clean_path);

        match kind {
            ComposerAttachmentKind::Image => {
                if image_index == 0 {
                    return Err(ProtoError::InvalidArgument(
                        "image attachment index must be >= 1".to_string(),
                    ));
                }
                let resolved_mime = mime
                    .map(|m| {
                        m.split(';')
                            .next()
                            .unwrap_or("")
                            .trim()
                            .to_ascii_lowercase()
                    })
                    .filter(|m| !m.is_empty())
                    .unwrap_or_else(|| infer_mime_from_ext(&ext).to_string());
                let (width, height) = image_dims.unwrap_or((0, 0));
                Ok(Self::Image {
                    index: image_index,
                    path: clean_path,
                    mime: resolved_mime,
                    width,
                    height,
                    bytes,
                })
            }
            ComposerAttachmentKind::Folder => Ok(Self::Folder {
                path: clean_path,
                name: base,
            }),
            ComposerAttachmentKind::Archive => Ok(Self::Archive {
                path: clean_path,
                filename: base,
                bytes,
            }),
            ComposerAttachmentKind::File => Ok(Self::File {
                path: clean_path,
                filename: base,
                ext,
                bytes,
            }),
            ComposerAttachmentKind::FoldedPaste => unreachable!("from_path never creates paste"),
        }
    }

    pub const fn kind(&self) -> ComposerAttachmentKind {
        match self {
            Self::Image { .. } => ComposerAttachmentKind::Image,
            Self::File { .. } => ComposerAttachmentKind::File,
            Self::Folder { .. } => ComposerAttachmentKind::Folder,
            Self::Archive { .. } => ComposerAttachmentKind::Archive,
            Self::FoldedPaste { .. } => ComposerAttachmentKind::FoldedPaste,
        }
    }

    /// Validates all structural and path-safety invariants on the attachment.
    pub fn validate(&self) -> Result<(), ProtoError> {
        match self {
            Self::Image {
                index, path, mime, ..
            } => {
                if *index == 0 {
                    return Err(ProtoError::InvalidArgument(
                        "image attachment index must be >= 1".to_string(),
                    ));
                }
                validate_attachment_path(path)?;
                if mime.trim().is_empty() {
                    return Err(ProtoError::EmptyField("mime"));
                }
                Ok(())
            }
            Self::File { path, filename, .. } => {
                validate_attachment_path(path)?;
                if filename.trim().is_empty() || filename.chars().any(|c| c.is_control()) {
                    return Err(ProtoError::InvalidArgument(
                        "file attachment filename must be non-empty without control characters"
                            .to_string(),
                    ));
                }
                Ok(())
            }
            Self::Folder { path, name } => {
                validate_attachment_path(path)?;
                if name.trim().is_empty() || name.chars().any(|c| c.is_control()) {
                    return Err(ProtoError::InvalidArgument(
                        "folder attachment name must be non-empty without control characters"
                            .to_string(),
                    ));
                }
                Ok(())
            }
            Self::Archive { path, filename, .. } => {
                validate_attachment_path(path)?;
                if filename.trim().is_empty() || filename.chars().any(|c| c.is_control()) {
                    return Err(ProtoError::InvalidArgument(
                        "archive attachment filename must be non-empty without control characters"
                            .to_string(),
                    ));
                }
                Ok(())
            }
            Self::FoldedPaste {
                id,
                char_count,
                line_count,
                ..
            } => {
                if id.trim().is_empty() || id.chars().any(|c| c.is_control()) {
                    return Err(ProtoError::EmptyField("folded_paste.id"));
                }
                if *char_count == 0 || *line_count == 0 {
                    return Err(ProtoError::InvalidArgument(
                        "folded paste must have non-zero char_count and line_count".to_string(),
                    ));
                }
                Ok(())
            }
        }
    }

    /// Compact user-facing inline chip label (aligned with Lux UI inline chip spec).
    pub fn chip_label(&self) -> String {
        match self {
            Self::Image { index, .. } => format!("图片 #{index}"),
            Self::File { filename, .. } => filename.clone(),
            Self::Folder { name, .. } => format!("{name}/"),
            Self::Archive { filename, .. } => filename.clone(),
            Self::FoldedPaste { char_count, .. } => {
                format!("粘贴文本 · {} 字", format_thousands(*char_count))
            }
        }
    }

    /// Returns a copy with all secret material redacted for local `0600` persistence.
    pub fn redacted(&self, redactor: &Redactor) -> Self {
        match self {
            Self::Image {
                index,
                path,
                mime,
                width,
                height,
                bytes,
            } => Self::Image {
                index: *index,
                path: path.clone(),
                mime: mime.clone(),
                width: *width,
                height: *height,
                bytes: *bytes,
            },
            Self::File {
                path,
                filename,
                ext,
                bytes,
            } => Self::File {
                path: path.clone(),
                filename: redactor.redact_str(filename),
                ext: ext.clone(),
                bytes: *bytes,
            },
            Self::Folder { path, name } => Self::Folder {
                path: path.clone(),
                name: redactor.redact_str(name),
            },
            Self::Archive {
                path,
                filename,
                bytes,
            } => Self::Archive {
                path: path.clone(),
                filename: redactor.redact_str(filename),
                bytes: *bytes,
            },
            Self::FoldedPaste {
                id,
                char_count,
                line_count,
                preview,
                redacted_body,
            } => Self::FoldedPaste {
                id: id.clone(),
                char_count: *char_count,
                line_count: *line_count,
                preview: redactor.redact_str(preview),
                redacted_body: redactor.redact_str(redacted_body),
            },
        }
    }

    /// Exports a redacted, path-free summary safe for cross-device sync payloads.
    ///
    /// Never contains local filesystem paths or user home prefixes.
    pub fn redacted_summary(&self) -> ComposerAttachmentSummary {
        self.redacted_summary_with_privacy(false)
    }

    /// Exports a redacted, path-free summary honoring `privacy_mask`.
    ///
    /// When `privacy_mask` is `true`, `FoldedPaste` preview text is masked as `[REDACTED]`
    /// so pasted snippets can never leak into sync payloads.
    pub fn redacted_summary_with_privacy(&self, privacy_mask: bool) -> ComposerAttachmentSummary {
        let chip_label = scrub_sync_text(&self.chip_label());
        match self {
            Self::Image {
                index,
                mime,
                width,
                height,
                bytes,
                ..
            } => ComposerAttachmentSummary {
                kind: ComposerAttachmentKind::Image,
                chip_label,
                index: Some(*index),
                ext: None,
                mime: Some(mime.clone()),
                width: Some(*width),
                height: Some(*height),
                bytes: Some(*bytes),
                char_count: None,
                line_count: None,
                preview: None,
            },
            Self::File { ext, bytes, .. } => ComposerAttachmentSummary {
                kind: ComposerAttachmentKind::File,
                chip_label,
                index: None,
                ext: if ext.is_empty() {
                    None
                } else {
                    Some(ext.clone())
                },
                mime: None,
                width: None,
                height: None,
                bytes: Some(*bytes),
                char_count: None,
                line_count: None,
                preview: None,
            },
            Self::Folder { .. } => ComposerAttachmentSummary {
                kind: ComposerAttachmentKind::Folder,
                chip_label,
                index: None,
                ext: None,
                mime: None,
                width: None,
                height: None,
                bytes: None,
                char_count: None,
                line_count: None,
                preview: None,
            },
            Self::Archive { bytes, .. } => ComposerAttachmentSummary {
                kind: ComposerAttachmentKind::Archive,
                chip_label,
                index: None,
                ext: None,
                mime: None,
                width: None,
                height: None,
                bytes: Some(*bytes),
                char_count: None,
                line_count: None,
                preview: None,
            },
            Self::FoldedPaste {
                char_count,
                line_count,
                preview,
                ..
            } => ComposerAttachmentSummary {
                kind: ComposerAttachmentKind::FoldedPaste,
                chip_label,
                index: None,
                ext: None,
                mime: None,
                width: None,
                height: None,
                bytes: None,
                char_count: Some(*char_count),
                line_count: Some(*line_count),
                preview: Some(if privacy_mask {
                    REDACTED_MARKER.to_string()
                } else {
                    scrub_sync_text(preview)
                }),
            },
        }
    }
}

/// Outcome of [`fold_long_paste`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", content = "value", rename_all = "snake_case")]
pub enum PasteFoldResult {
    Inline(String),
    Folded(ComposerAttachment),
}

impl PasteFoldResult {
    pub fn is_folded(&self) -> bool {
        matches!(self, Self::Folded(_))
    }

    pub fn as_inline(&self) -> Option<&str> {
        match self {
            Self::Inline(s) => Some(s.as_str()),
            Self::Folded(_) => None,
        }
    }

    pub fn as_attachment(&self) -> Option<&ComposerAttachment> {
        match self {
            Self::Folded(a) => Some(a),
            Self::Inline(_) => None,
        }
    }
}

/// Automatically folds long pasted text into a [`ComposerAttachment::FoldedPaste`] chip
/// when `char_count > char_threshold` OR `line_count > line_threshold`.
/// Short text is returned unchanged as [`PasteFoldResult::Inline`].
pub fn fold_long_paste(
    text: &str,
    char_threshold: usize,
    line_threshold: usize,
) -> PasteFoldResult {
    let char_count = text.chars().count();
    let line_count = if text.is_empty() {
        0
    } else {
        text.lines().count().max(1)
    };

    if char_count <= char_threshold && line_count <= line_threshold {
        return PasteFoldResult::Inline(text.to_string());
    }

    let redactor = Redactor::new();
    let redacted_body = redactor.redact_str(text);
    let preview = build_folded_preview(&redacted_body, MAX_FOLDED_PREVIEW_CHARS);

    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    let digest = hex::encode(hasher.finalize());
    let id = format!("paste_{}", &digest[..12]);

    PasteFoldResult::Folded(ComposerAttachment::FoldedPaste {
        id,
        char_count,
        line_count,
        preview,
        redacted_body,
    })
}

/// Convenience wrapper for [`fold_long_paste`] using the canonical defaults
/// (`char_threshold = 600`, `line_threshold = 15`).
pub fn fold_long_paste_default(text: &str) -> PasteFoldResult {
    fold_long_paste(
        text,
        DEFAULT_FOLD_CHAR_THRESHOLD,
        DEFAULT_FOLD_LINE_THRESHOLD,
    )
}

fn build_folded_preview(text: &str, max_chars: usize) -> String {
    let mut collapsed = String::new();
    let mut prev_space = true;
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !prev_space {
                collapsed.push(' ');
                prev_space = true;
            }
        } else {
            collapsed.push(ch);
            prev_space = false;
        }
    }
    let trimmed = collapsed.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let prefix: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
    format!("{prefix}…")
}

/// Persistent draft state for a composer session (`sovereign.composer.v1`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposerDraft {
    pub protocol: String,
    pub session_id: String,
    pub text: String,
    #[serde(default)]
    pub attachments: Vec<ComposerAttachment>,
    pub updated_at_ms: u64,
    #[serde(default)]
    pub privacy_mask: bool,
}

/// Sync-safe redacted draft summary (never exposes local paths or secrets).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposerDraftSyncSummary {
    pub protocol: String,
    pub session_id: String,
    pub redacted_text_preview: String,
    pub text_char_count: usize,
    pub attachments: Vec<ComposerAttachmentSummary>,
    pub updated_at_ms: u64,
    pub privacy_mask: bool,
}

impl ComposerDraft {
    pub fn new(session_id: impl Into<String>) -> Self {
        Self {
            protocol: COMPOSER_PROTOCOL.to_string(),
            session_id: session_id.into(),
            text: String::new(),
            attachments: Vec::new(),
            updated_at_ms: epoch_now_ms(),
            privacy_mask: false,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.attachments.is_empty()
    }

    /// Returns the next 1-based `#N` image badge index for this draft.
    pub fn next_image_index(&self) -> u32 {
        let max_idx = self
            .attachments
            .iter()
            .filter_map(|att| match att {
                ComposerAttachment::Image { index, .. } => Some(*index),
                _ => None,
            })
            .max()
            .unwrap_or(0);
        max_idx.saturating_add(1)
    }

    pub fn add_attachment(&mut self, attachment: ComposerAttachment) -> Result<(), ProtoError> {
        if self.attachments.len() >= MAX_ATTACHMENTS_PER_DRAFT {
            return Err(ProtoError::PayloadTooLarge {
                actual: self.attachments.len() + 1,
                max: MAX_ATTACHMENTS_PER_DRAFT,
            });
        }
        attachment.validate()?;
        self.attachments.push(attachment);
        Ok(())
    }

    pub fn validate(&self) -> Result<(), ProtoError> {
        if self.protocol != COMPOSER_PROTOCOL {
            return Err(ProtoError::InvalidProtocolVersion {
                expected: COMPOSER_PROTOCOL,
                actual: self.protocol.clone(),
            });
        }
        if self.session_id.trim().is_empty() {
            return Err(ProtoError::EmptyField("session_id"));
        }
        if self.attachments.len() > MAX_ATTACHMENTS_PER_DRAFT {
            return Err(ProtoError::PayloadTooLarge {
                actual: self.attachments.len(),
                max: MAX_ATTACHMENTS_PER_DRAFT,
            });
        }
        for att in &self.attachments {
            att.validate()?;
        }
        Ok(())
    }

    /// Returns a redacted clone with secrets scrubbed via [`Redactor::redact_str`].
    pub fn redacted(&self, redactor: &Redactor) -> Self {
        Self {
            protocol: self.protocol.clone(),
            session_id: self.session_id.clone(),
            text: redactor.redact_str(&self.text),
            attachments: self
                .attachments
                .iter()
                .map(|att| att.redacted(redactor))
                .collect(),
            updated_at_ms: self.updated_at_ms,
            privacy_mask: self.privacy_mask,
        }
    }

    /// Exports a redacted, path-free sync summary.
    ///
    /// When `privacy_mask` is true, text preview is intentionally withheld (`""`) and any
    /// `FoldedPaste` preview is masked as `[REDACTED]`.
    pub fn to_sync_summary(&self) -> ComposerDraftSyncSummary {
        let preview = if self.privacy_mask {
            String::new()
        } else {
            build_folded_preview(&scrub_sync_text(&self.text), 160)
        };
        ComposerDraftSyncSummary {
            protocol: self.protocol.clone(),
            session_id: scrub_sync_text(&self.session_id),
            redacted_text_preview: preview,
            text_char_count: self.text.chars().count(),
            attachments: self
                .attachments
                .iter()
                .map(|att| att.redacted_summary_with_privacy(self.privacy_mask))
                .collect(),
            updated_at_ms: self.updated_at_ms,
            privacy_mask: self.privacy_mask,
        }
    }
}

/// Errors returned by [`ComposerDraftStore`].
#[derive(Debug, Error)]
pub enum ComposerStoreError {
    #[error("composer draft I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("composer draft protocol error: {0}")]
    Proto(#[from] ProtoError),

    #[error("refusing symlink at composer draft path: {0}")]
    SymlinkForbidden(PathBuf),

    #[error("composer draft path is not a regular file: {0}")]
    NotRegularFile(PathBuf),
}

/// Outcome of [`ComposerDraftStore::save`] / [`ComposerDraftStore::save_with_privacy`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComposerDraftSaveOutcome {
    Saved { path: PathBuf, bytes_written: usize },
    SkippedPrivacyMask,
}

/// Outcome of [`ComposerDraftStore::load`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComposerDraftLoadOutcome {
    pub draft: Option<ComposerDraft>,
    pub quarantined_corrupt_path: Option<PathBuf>,
    pub recovered_from_corrupt: bool,
}

/// Atomic `0600` local draft persistence store (`<app_dir>/composer-draft.json`).
///
/// Security & durability invariants:
/// - **Fail-Closed privacy mask**: when `privacy_mask == true`, NEVER creates or writes to disk.
/// - **Mandatory secret redaction**: scrubs `text` and `FoldedPaste` payloads via `Redactor::redact_str`
///   prior to serialization.
/// - **Atomic `0600` writes**: writes to a unique temp file (`0600`), `sync_all`, and atomically renames
///   into place inside a `0700` directory; refuses symlinks.
/// - **Corrupt quarantine self-recovery**: malformed UTF-8/JSON or invalid schema is atomically renamed
///   to `composer-draft.json.corrupt.<epoch_ms>` (`0600`) and recovers cleanly with `draft: None`.
#[derive(Debug, Clone)]
pub struct ComposerDraftStore {
    app_dir: PathBuf,
    file_path: PathBuf,
}

impl ComposerDraftStore {
    pub fn new(app_dir: impl AsRef<Path>) -> Self {
        let dir = app_dir.as_ref().to_path_buf();
        let file_path = dir.join(COMPOSER_DRAFT_FILENAME);
        Self {
            app_dir: dir,
            file_path,
        }
    }

    pub fn app_dir(&self) -> &Path {
        &self.app_dir
    }

    pub fn path(&self) -> &Path {
        &self.file_path
    }

    /// Saves `draft` atomically with `0600` permissions, honoring `draft.privacy_mask` fail-closed.
    pub fn save(
        &self,
        draft: &ComposerDraft,
    ) -> Result<ComposerDraftSaveOutcome, ComposerStoreError> {
        self.save_with_privacy(draft, draft.privacy_mask)
    }

    /// Saves `draft` atomically with `0600` permissions. If either `privacy_mask` or
    /// `draft.privacy_mask` is `true`, refuses to touch disk (Fail-Closed).
    pub fn save_with_privacy(
        &self,
        draft: &ComposerDraft,
        privacy_mask: bool,
    ) -> Result<ComposerDraftSaveOutcome, ComposerStoreError> {
        if privacy_mask || draft.privacy_mask {
            return Ok(ComposerDraftSaveOutcome::SkippedPrivacyMask);
        }

        draft.validate()?;
        let scrubbed = draft.redacted(&Redactor::new());
        let bytes = serde_json::to_vec_pretty(&scrubbed)
            .map_err(|e| ProtoError::InvalidJson(e.to_string()))?;

        if bytes.len() > MAX_DRAFT_FILE_BYTES {
            return Err(ComposerStoreError::Proto(ProtoError::PayloadTooLarge {
                actual: bytes.len(),
                max: MAX_DRAFT_FILE_BYTES,
            }));
        }

        ensure_dir_0700(&self.app_dir)?;
        reject_symlink(&self.file_path)?;

        write_atomic_0600(&self.file_path, &bytes)?;

        Ok(ComposerDraftSaveOutcome::Saved {
            path: self.file_path.clone(),
            bytes_written: bytes.len(),
        })
    }

    /// Loads the persisted draft atomically with `O_NOFOLLOW` + `fstat` regular-file verification,
    /// quarantining corrupted files to `composer-draft.json.corrupt.<epoch_ms>` (`0600`).
    pub fn load(&self) -> Result<ComposerDraftLoadOutcome, ComposerStoreError> {
        let mut opts = OpenOptions::new();
        opts.read(true);
        #[cfg(unix)]
        opts.custom_flags(UNIX_O_NOFOLLOW | UNIX_O_NONBLOCK);

        let file = match opts.open(&self.file_path) {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                return Ok(ComposerDraftLoadOutcome {
                    draft: None,
                    quarantined_corrupt_path: None,
                    recovered_from_corrupt: false,
                });
            }
            #[cfg(unix)]
            Err(e) if e.raw_os_error() == Some(UNIX_ELOOP) => {
                return Err(ComposerStoreError::SymlinkForbidden(self.file_path.clone()));
            }
            Err(e) => return Err(ComposerStoreError::Io(e)),
        };

        // FD-bound fstat check eliminates path-based TOCTOU between metadata and open.
        let meta = file.metadata()?;
        if !meta.file_type().is_file() {
            return Err(ComposerStoreError::NotRegularFile(self.file_path.clone()));
        }

        let mut raw = Vec::new();
        file.take((MAX_DRAFT_FILE_BYTES + 1) as u64)
            .read_to_end(&mut raw)?;

        if raw.len() > MAX_DRAFT_FILE_BYTES {
            let backup = quarantine_corrupt_0600(&self.file_path)?;
            return Ok(ComposerDraftLoadOutcome {
                draft: None,
                quarantined_corrupt_path: Some(backup),
                recovered_from_corrupt: true,
            });
        }

        let parse_res = (|| -> Result<ComposerDraft, ProtoError> {
            let text = std::str::from_utf8(&raw)
                .map_err(|e| ProtoError::InvalidJson(format!("invalid UTF-8: {e}")))?;
            validate_no_duplicate_keys(text)?;
            let draft: ComposerDraft =
                serde_json::from_str(text).map_err(|e| ProtoError::InvalidJson(e.to_string()))?;
            draft.validate()?;
            Ok(draft)
        })();

        match parse_res {
            Ok(draft) => Ok(ComposerDraftLoadOutcome {
                draft: Some(draft),
                quarantined_corrupt_path: None,
                recovered_from_corrupt: false,
            }),
            Err(_) => {
                let backup = quarantine_corrupt_0600(&self.file_path)?;
                Ok(ComposerDraftLoadOutcome {
                    draft: None,
                    quarantined_corrupt_path: Some(backup),
                    recovered_from_corrupt: true,
                })
            }
        }
    }

    /// Deletes the persisted draft file if present (refusing symlinks).
    pub fn clear(&self) -> Result<bool, ComposerStoreError> {
        let meta = match fs::symlink_metadata(&self.file_path) {
            Ok(m) => m,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(ComposerStoreError::Io(e)),
        };
        if meta.file_type().is_symlink() {
            return Err(ComposerStoreError::SymlinkForbidden(self.file_path.clone()));
        }
        if !meta.file_type().is_file() {
            return Err(ComposerStoreError::NotRegularFile(self.file_path.clone()));
        }
        fs::remove_file(&self.file_path)?;
        Ok(true)
    }
}

/// Bounded ring of recently sent prompts (default 32) supporting `↑` recall and `↓` return to draft.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposerRecallRing {
    capacity: usize,
    entries: VecDeque<String>,
    #[serde(skip)]
    cursor: Option<usize>,
    #[serde(skip)]
    stashed_draft: Option<String>,
}

impl Default for ComposerRecallRing {
    fn default() -> Self {
        Self::new()
    }
}

impl ComposerRecallRing {
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_RECALL_CAPACITY)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            capacity: cap,
            entries: VecDeque::with_capacity(cap),
            cursor: None,
            stashed_draft: None,
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn is_recalling(&self) -> bool {
        self.cursor.is_some()
    }

    pub fn entries(&self) -> &VecDeque<String> {
        &self.entries
    }

    /// Records a newly sent prompt, dropping consecutive duplicates and evicting oldest beyond capacity.
    pub fn push(&mut self, prompt: impl Into<String>) {
        let text = prompt.into();
        if text.trim().is_empty() {
            return;
        }
        if self.entries.back().map(String::as_str) == Some(text.as_str()) {
            self.reset_navigation();
            return;
        }
        if self.entries.len() >= self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back(text);
        self.reset_navigation();
    }

    /// Handles pressing `↑` in the composer.
    ///
    /// When not currently recalling, activates only if `current_input` is empty (so multi-line
    /// caret navigation inside non-empty text is never hijacked). Once active, subsequent `↑`
    /// presses walk backward to older entries, clamping at the oldest entry.
    pub fn recall_up(&mut self, current_input: &str) -> Option<&str> {
        if self.entries.is_empty() {
            return None;
        }
        match self.cursor {
            None => {
                if !current_input.is_empty() {
                    return None;
                }
                self.stashed_draft = Some(current_input.to_string());
                let idx = self.entries.len() - 1;
                self.cursor = Some(idx);
                self.entries.get(idx).map(String::as_str)
            }
            Some(idx) => {
                let next_idx = idx.saturating_sub(1);
                self.cursor = Some(next_idx);
                self.entries.get(next_idx).map(String::as_str)
            }
        }
    }

    /// Variant of [`Self::recall_up`] that stashes a non-empty draft when entering recall explicitly.
    pub fn recall_up_stashing_draft(&mut self, current_draft: &str) -> Option<&str> {
        if self.entries.is_empty() {
            return None;
        }
        match self.cursor {
            None => {
                self.stashed_draft = Some(current_draft.to_string());
                let idx = self.entries.len() - 1;
                self.cursor = Some(idx);
                self.entries.get(idx).map(String::as_str)
            }
            Some(idx) => {
                let next_idx = idx.saturating_sub(1);
                self.cursor = Some(next_idx);
                self.entries.get(next_idx).map(String::as_str)
            }
        }
    }

    /// Handles pressing `↓` while recalling history.
    ///
    /// Steps forward toward newer entries; stepping past the most recent entry exits recall
    /// mode and returns the stashed draft (or `""`).
    pub fn recall_down(&mut self) -> Option<String> {
        let idx = self.cursor?;
        if idx + 1 < self.entries.len() {
            let next_idx = idx + 1;
            self.cursor = Some(next_idx);
            self.entries.get(next_idx).cloned()
        } else {
            self.cursor = None;
            Some(self.stashed_draft.take().unwrap_or_default())
        }
    }

    /// Exits recall browsing mode without modifying stored history.
    pub fn reset_navigation(&mut self) {
        self.cursor = None;
        self.stashed_draft = None;
    }
}

/// Single queued user turn submitted while a previous AI execution is in flight.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposerQueuedItem {
    pub id: String,
    pub text: String,
    #[serde(default)]
    pub attachments: Vec<ComposerAttachment>,
    pub queued_at_ms: u64,
}

/// Bounded pending execution queue (default capacity 16) with fail-closed E-Stop draining.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComposerPendingQueue {
    capacity: usize,
    next_seq: u64,
    estop_latched: bool,
    items: VecDeque<ComposerQueuedItem>,
}

impl Default for ComposerPendingQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl ComposerPendingQueue {
    pub fn new() -> Self {
        Self::with_capacity(DEFAULT_PENDING_QUEUE_CAPACITY)
    }

    pub fn with_capacity(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            capacity: cap,
            next_seq: 1,
            estop_latched: false,
            items: VecDeque::with_capacity(cap),
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn is_estop_latched(&self) -> bool {
        self.estop_latched
    }

    pub fn items(&self) -> &VecDeque<ComposerQueuedItem> {
        &self.items
    }

    pub fn peek(&self) -> Option<&ComposerQueuedItem> {
        if self.estop_latched {
            return None;
        }
        self.items.front()
    }

    /// Enqueues a turn to run after the active task completes.
    ///
    /// Fails closed when E-Stop is latched, when capacity (`16`) is reached, when the turn is
    /// completely empty, or when any attachment fails validation.
    pub fn enqueue(
        &mut self,
        text: impl Into<String>,
        attachments: Vec<ComposerAttachment>,
        queued_at_ms: u64,
    ) -> Result<ComposerQueuedItem, ProtoError> {
        if self.estop_latched {
            return Err(ProtoError::Unauthorized(
                "composer pending queue is blocked while E-Stop is latched".to_string(),
            ));
        }

        let text = text.into();
        if text.trim().is_empty() && attachments.is_empty() {
            return Err(ProtoError::EmptyField("text"));
        }

        if attachments.len() > MAX_ATTACHMENTS_PER_DRAFT {
            return Err(ProtoError::PayloadTooLarge {
                actual: attachments.len(),
                max: MAX_ATTACHMENTS_PER_DRAFT,
            });
        }
        for att in &attachments {
            att.validate()?;
        }

        if self.items.len() >= self.capacity {
            return Err(ProtoError::PayloadTooLarge {
                actual: self.items.len() + 1,
                max: self.capacity,
            });
        }

        let seq = self.next_seq;
        self.next_seq = self.next_seq.saturating_add(1);
        let item = ComposerQueuedItem {
            id: format!("q_{seq:04}"),
            text,
            attachments,
            queued_at_ms,
        };
        self.items.push_back(item.clone());
        Ok(item)
    }

    /// Dequeues the next pending turn (returns `None` while E-Stop is latched).
    pub fn dequeue(&mut self) -> Option<ComposerQueuedItem> {
        if self.estop_latched {
            return None;
        }
        self.items.pop_front()
    }

    /// Cancels and removes a specific queued turn by ID.
    pub fn cancel(&mut self, id: &str) -> Option<ComposerQueuedItem> {
        let pos = self.items.iter().position(|item| item.id == id)?;
        self.items.remove(pos)
    }

    /// Clears all pending turns, returning the number of items removed.
    pub fn clear(&mut self) -> usize {
        let count = self.items.len();
        self.items.clear();
        count
    }

    /// Engages the E-Stop latch and **immediately drains all pending turns** so queued work
    /// can never accidentally resume after an emergency stop. Returns the number of dropped items.
    pub fn on_estop_latched(&mut self) -> usize {
        self.estop_latched = true;
        self.clear()
    }

    /// Releases the E-Stop latch so future explicit user turns can be queued again.
    pub fn release_estop(&mut self) {
        self.estop_latched = false;
    }
}

fn epoch_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn ensure_dir_0700(dir: &Path) -> Result<(), ComposerStoreError> {
    if let Ok(meta) = fs::symlink_metadata(dir) {
        if meta.file_type().is_symlink() {
            return Err(ComposerStoreError::SymlinkForbidden(dir.to_path_buf()));
        }
        if !meta.file_type().is_dir() {
            return Err(ComposerStoreError::NotRegularFile(dir.to_path_buf()));
        }
        #[cfg(unix)]
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        return Ok(());
    }

    let mut builder = DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    builder.mode(0o700);
    builder.create(dir)?;

    #[cfg(unix)]
    {
        if let Ok(meta) = fs::symlink_metadata(dir) {
            if meta.file_type().is_symlink() {
                return Err(ComposerStoreError::SymlinkForbidden(dir.to_path_buf()));
            }
            if (meta.permissions().mode() & 0o7777) != 0o700 {
                fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
            }
        }
    }
    Ok(())
}

fn reject_symlink(path: &Path) -> Result<(), ComposerStoreError> {
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(ComposerStoreError::SymlinkForbidden(path.to_path_buf()));
        }
        if !meta.file_type().is_file() {
            return Err(ComposerStoreError::NotRegularFile(path.to_path_buf()));
        }
    }
    Ok(())
}

fn write_atomic_0600(path: &Path, bytes: &[u8]) -> Result<(), ComposerStoreError> {
    static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(COMPOSER_DRAFT_FILENAME);
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{pid}.{seq}"));

    let write_res = (|| -> Result<(), ComposerStoreError> {
        let mut opts = OpenOptions::new();
        opts.create_new(true).write(true);
        #[cfg(unix)]
        opts.mode(0o600).custom_flags(UNIX_O_NOFOLLOW);

        let mut file = opts.open(&tmp_path)?;
        #[cfg(unix)]
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp_path, path)?;
        Ok(())
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_res
}

fn quarantine_corrupt_0600(path: &Path) -> Result<PathBuf, ComposerStoreError> {
    static QUARANTINE_SEQ: AtomicU64 = AtomicU64::new(1);

    let orig_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(COMPOSER_DRAFT_FILENAME);
    let ts = epoch_now_ms();
    let mut backup_path = path.with_file_name(format!("{orig_name}.corrupt.{ts}"));
    if backup_path.exists() {
        let seq = QUARANTINE_SEQ.fetch_add(1, Ordering::Relaxed);
        backup_path = path.with_file_name(format!("{orig_name}.corrupt.{ts}.{seq}"));
    }

    fs::rename(path, &backup_path)?;
    #[cfg(unix)]
    {
        let _ = fs::set_permissions(&backup_path, fs::Permissions::from_mode(0o600));
    }
    Ok(backup_path)
}
