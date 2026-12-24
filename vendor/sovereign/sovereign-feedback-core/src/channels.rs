//! Unified 3-way submission channels (`GitHubIssue`, `Mailto`, `LocalBundle`) with hard zero-silent-upload
//! human-trigger enforcement, RFC 3986 percent-encoding, `%XX`-safe truncation, and atomic `0600`
//! (`O_NOFOLLOW`) local export.

use crate::error::FeedbackError;
use crate::preview::SanitizedFeedbackPreview;
use crate::sanitize::verify_sanitized_clean;
use serde::{Deserialize, Serialize};
use sovereign_proto::{MAX_GITHUB_URL_LEN, MAX_MAILTO_URL_LEN};
use std::fs::{self, OpenOptions};
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Explicit human-trigger proof required before preparing ANY outbound URL or exporting ANY bundle.
/// Default is `confirmed_by_human: false` so background code can NEVER submit silently.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HumanConfirmation {
    confirmed_by_human: bool,
}

impl HumanConfirmation {
    /// Unconfirmed state (always rejected by [`prepare_submission`]).
    pub const fn none() -> Self {
        Self {
            confirmed_by_human: false,
        }
    }

    /// Explicit proof that the human clicked a submission button after reviewing the sanitized preview.
    pub const fn explicit_human_trigger() -> Self {
        Self {
            confirmed_by_human: true,
        }
    }

    pub const fn is_confirmed(self) -> bool {
        self.confirmed_by_human
    }

    pub fn assert_confirmed(self) -> Result<(), FeedbackError> {
        if self.confirmed_by_human {
            Ok(())
        } else {
            Err(FeedbackError::SilentSubmissionForbidden)
        }
    }
}

/// File format exported by [`SubmissionChannel::LocalBundle`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BundleFormat {
    Json,
    Markdown,
    #[default]
    Both,
}

/// Unified 3-way feedback submission channels (zero silent background upload).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "channel", rename_all = "snake_case")]
pub enum SubmissionChannel {
    /// Strict RFC 3986 URL-encoded GitHub New Issue link (truncated cleanly to prevent oversized URLs).
    GitHubIssue { repo: String },
    /// Strict RFC 3986 URL-encoded `mailto:` link.
    Mailto { recipient: String },
    /// Atomic `0600` (`O_NOFOLLOW`) export of sanitized `.json` / `.md` files to a user-selected directory.
    LocalBundle {
        output_dir: PathBuf,
        #[serde(default)]
        format: BundleFormat,
    },
}

/// Artifact produced by [`prepare_submission`] after explicit human confirmation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SubmissionArtifact {
    GitHubIssueUrl {
        url: String,
        truncated: bool,
        max_len: usize,
    },
    MailtoUrl {
        url: String,
        truncated: bool,
        max_len: usize,
    },
    LocalBundleFiles {
        json_path: Option<PathBuf>,
        markdown_path: Option<PathBuf>,
    },
}

/// Strict RFC 3986 percent-encoder for query parameters (`A-Za-z0-9-_.~` unescaped).
pub fn percent_encode(input: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(input.len().saturating_mul(2));
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0x0F) as usize] as char);
        }
    }
    out
}

fn cap_url_preserving_escapes(prefix: &str, encoded_body: &str, max_len: usize) -> (String, bool) {
    if prefix.len() >= max_len {
        let mut cut = max_len;
        let bytes = prefix.as_bytes();
        if cut >= 1 && bytes[cut - 1] == b'%' {
            cut -= 1;
        } else if cut >= 2 && bytes[cut - 2] == b'%' {
            cut -= 2;
        }
        return (prefix[..cut].to_string(), true);
    }
    let avail = max_len - prefix.len();
    if encoded_body.len() <= avail {
        return (format!("{prefix}{encoded_body}"), false);
    }
    let mut cut = avail;
    let bytes = encoded_body.as_bytes();
    if cut >= 1 && bytes[cut - 1] == b'%' {
        cut -= 1;
    } else if cut >= 2 && bytes[cut - 2] == b'%' {
        cut -= 2;
    }
    (format!("{prefix}{}", &encoded_body[..cut]), true)
}

fn validate_github_repo(repo: &str) -> Result<&str, FeedbackError> {
    let trimmed = repo.trim();
    let Some((owner, name)) = trimmed.split_once('/') else {
        return Err(FeedbackError::InvalidPath(format!(
            "github repo must be owner/name, got {repo:?}"
        )));
    };
    let valid_part = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    if !valid_part(owner) || !valid_part(name) || name.contains('/') {
        return Err(FeedbackError::InvalidPath(format!(
            "invalid github repo slug: {repo:?}"
        )));
    }
    Ok(trimmed)
}

fn validate_recipient(recipient: &str) -> Result<&str, FeedbackError> {
    let trimmed = recipient.trim();
    if trimmed.is_empty()
        || !trimmed.contains('@')
        || trimmed
            .bytes()
            .any(|b| b.is_ascii_whitespace() || matches!(b, b'?' | b'&' | b'#' | b'\r' | b'\n'))
    {
        return Err(FeedbackError::InvalidPath(format!(
            "invalid mailto recipient: {recipient:?}"
        )));
    }
    Ok(trimmed)
}

/// Validates that `dir` has no `..` traversal and no user symlinks on existing components.
fn ensure_safe_export_dir(dir: &Path) -> Result<PathBuf, FeedbackError> {
    for comp in dir.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(FeedbackError::InvalidPath(format!(
                "export dir must not contain '..': {}",
                dir.display()
            )));
        }
    }
    let abs = if dir.is_absolute() {
        dir.to_path_buf()
    } else {
        std::env::current_dir()?.join(dir)
    };

    // Walk components and reject any non-system symlink.
    let mut cur = PathBuf::new();
    for comp in abs.components() {
        cur.push(comp);
        if matches!(cur.to_str(), Some("/" | "/tmp" | "/var")) {
            continue;
        }
        if let Ok(meta) = fs::symlink_metadata(&cur) {
            if meta.file_type().is_symlink() {
                return Err(FeedbackError::InsecurePermissions(format!(
                    "refusing symlink component in export path: {}",
                    cur.display()
                )));
            }
        }
    }

    if !abs.exists() {
        fs::create_dir_all(&abs)?;
        #[cfg(unix)]
        fs::set_permissions(&abs, fs::Permissions::from_mode(0o700))?;
    } else {
        let meta = fs::symlink_metadata(&abs)?;
        if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
            return Err(FeedbackError::InsecurePermissions(format!(
                "export destination is not a real directory: {}",
                abs.display()
            )));
        }
    }

    Ok(abs)
}

/// Atomically writes a `0600` file using `O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC` + `sync_all` + `rename`.
fn write_export_file_atomic_0600(
    dir: &Path,
    filename: &str,
    bytes: &[u8],
) -> Result<PathBuf, FeedbackError> {
    static SEQ: AtomicU64 = AtomicU64::new(1);

    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
    {
        return Err(FeedbackError::InvalidPath(format!(
            "invalid export filename: {filename:?}"
        )));
    }

    let dest = dir.join(filename);
    if let Ok(meta) = fs::symlink_metadata(&dest) {
        if meta.file_type().is_symlink() {
            return Err(FeedbackError::InsecurePermissions(format!(
                "refusing to overwrite symlink at {}",
                dest.display()
            )));
        }
    }

    let pid = std::process::id();
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".{filename}.tmp.{pid}.{seq}"));

    let write_res = (|| -> Result<(), FeedbackError> {
        let mut opts = OpenOptions::new();
        opts.create_new(true).write(true);
        #[cfg(unix)]
        opts.mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
        let mut f = opts.open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        #[cfg(unix)]
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?;
        fs::rename(&tmp, &dest)?;
        Ok(())
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    write_res?;
    Ok(dest)
}

/// Prepares a submission artifact for one of the 3 channels after enforcing:
/// 1. Explicit human confirmation (`SilentSubmissionForbidden` otherwise — zero silent uploads!).
/// 2. `preview.redaction_verified == true` + defense-in-depth clean verification on both JSON and Markdown.
pub fn prepare_submission(
    preview: &SanitizedFeedbackPreview,
    channel: &SubmissionChannel,
    confirmation: HumanConfirmation,
) -> Result<SubmissionArtifact, FeedbackError> {
    confirmation.assert_confirmed()?;

    if !preview.redaction_verified {
        return Err(FeedbackError::RedactionFailed(
            "preview redaction_verified is false".to_string(),
        ));
    }
    verify_sanitized_clean(&preview.human_readable_preview, &[])?;
    verify_sanitized_clean(&preview.json_plaintext, &[])?;

    match channel {
        SubmissionChannel::GitHubIssue { repo } => {
            let repo = validate_github_repo(repo)?;
            let issue_title = format!(
                "[{}][{}] {}",
                preview.app_id,
                preview.category.github_label(),
                preview.title
            );
            let prefix = format!(
                "https://github.com/{repo}/issues/new?labels={}&title={}&body=",
                percent_encode(preview.category.github_label()),
                percent_encode(&issue_title)
            );
            let encoded_body = percent_encode(&preview.human_readable_preview);
            let (url, truncated) =
                cap_url_preserving_escapes(&prefix, &encoded_body, MAX_GITHUB_URL_LEN);
            Ok(SubmissionArtifact::GitHubIssueUrl {
                url,
                truncated,
                max_len: MAX_GITHUB_URL_LEN,
            })
        }
        SubmissionChannel::Mailto { recipient } => {
            let recipient = validate_recipient(recipient)?;
            let subject = format!(
                "[{}][{}][{}] {}",
                preview.app_id,
                preview.category.github_label(),
                preview.id,
                preview.title
            );
            let prefix = format!(
                "mailto:{recipient}?subject={}&body=",
                percent_encode(&subject)
            );
            let encoded_body = percent_encode(&preview.human_readable_preview);
            let (url, truncated) =
                cap_url_preserving_escapes(&prefix, &encoded_body, MAX_MAILTO_URL_LEN);
            Ok(SubmissionArtifact::MailtoUrl {
                url,
                truncated,
                max_len: MAX_MAILTO_URL_LEN,
            })
        }
        SubmissionChannel::LocalBundle { output_dir, format } => {
            let safe_dir = ensure_safe_export_dir(output_dir)?;
            let base = format!("sovereign-feedback-{}-{}", preview.app_id, preview.id);

            let json_path = if matches!(format, BundleFormat::Json | BundleFormat::Both) {
                Some(write_export_file_atomic_0600(
                    &safe_dir,
                    &format!("{base}.json"),
                    preview.json_plaintext.as_bytes(),
                )?)
            } else {
                None
            };

            let markdown_path = if matches!(format, BundleFormat::Markdown | BundleFormat::Both) {
                Some(write_export_file_atomic_0600(
                    &safe_dir,
                    &format!("{base}.md"),
                    preview.human_readable_preview.as_bytes(),
                )?)
            } else {
                None
            };

            Ok(SubmissionArtifact::LocalBundleFiles {
                json_path,
                markdown_path,
            })
        }
    }
}
