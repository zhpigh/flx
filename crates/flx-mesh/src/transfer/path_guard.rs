//! Path confinement, BiDi/traversal rejection, and `O_NOFOLLOW` regular-file opening
//! for `sovereign.transfer.v1` (RSI #09 + RSI #10).

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};

use crate::identity::encode_hex;
use crate::transfer::error::TransferError;

/// Maximum UTF-8 byte length of a relative path inside a transfer manifest.
pub const MAX_REL_PATH_BYTES: usize = 1024;
/// Maximum number of path segments in a relative transfer path.
pub const MAX_REL_PATH_DEPTH: usize = 32;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
pub(crate) const UNIX_O_NOFOLLOW: i32 = 0x0100;
#[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
pub(crate) const UNIX_O_NOFOLLOW: i32 = 0o100000; // 0x8000 (Linux arm/aarch64 O_NOFOLLOW)
#[cfg(all(
    target_os = "linux",
    not(any(target_arch = "aarch64", target_arch = "arm"))
))]
pub(crate) const UNIX_O_NOFOLLOW: i32 = 0x20000;
#[cfg(all(
    unix,
    not(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "linux"
    ))
))]
pub(crate) const UNIX_O_NOFOLLOW: i32 = 0;

/// Returns `true` for Unicode BiDi override/isolate/embedding control scalars
/// (such as U+202E RLO) and zero-width BOM characters used in filename spoofing.
pub const fn is_forbidden_bidi_or_format(ch: char) -> bool {
    matches!(
        ch,
        '\u{061C}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}'
    )
}

/// Strictly validate a relative file path for `sovereign.transfer.v1`.
/// Rejects empty strings, `..`/`.` traversal, absolute Unix/Windows paths,
/// drive letters (`C:`), backslashes, NUL/control characters, and Unicode BiDi controls.
pub fn validate_safe_rel_path(raw: &str) -> Result<String, TransferError> {
    if raw.is_empty() || raw.len() > MAX_REL_PATH_BYTES {
        return Err(TransferError::UnsafePath(
            "relative path must be 1..=1024 bytes".to_string(),
        ));
    }
    if raw.starts_with('/') || raw.ends_with('/') || raw.starts_with('~') {
        return Err(TransferError::UnsafePath(
            "absolute, home-relative, or trailing-slash path is forbidden".to_string(),
        ));
    }
    if raw.contains('\\') {
        return Err(TransferError::UnsafePath(
            "backslash path separator is forbidden".to_string(),
        ));
    }
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(TransferError::UnsafePath(
            "drive-letter prefix is forbidden".to_string(),
        ));
    }
    for ch in raw.chars() {
        if ch == '\0' || ch.is_control() {
            return Err(TransferError::UnsafePath(
                "control or NUL character in relative path".to_string(),
            ));
        }
        if is_forbidden_bidi_or_format(ch) {
            return Err(TransferError::UnsafePath(format!(
                "Unicode BiDi/format control U+{:04X} is forbidden",
                ch as u32
            )));
        }
    }

    let mut seg_count = 0usize;
    for seg in raw.split('/') {
        seg_count += 1;
        if seg_count > MAX_REL_PATH_DEPTH {
            return Err(TransferError::UnsafePath(
                "relative path exceeds maximum depth".to_string(),
            ));
        }
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(TransferError::UnsafePath(
                "empty, '.', or '..' segment is forbidden".to_string(),
            ));
        }
        if seg.contains(':') || seg.contains('"') {
            return Err(TransferError::UnsafePath(
                "colon or double-quote character in path segment is forbidden".to_string(),
            ));
        }
        if seg.trim().is_empty() {
            return Err(TransferError::UnsafePath(
                "whitespace-only path segment is forbidden".to_string(),
            ));
        }
    }

    Ok(raw.to_string())
}

/// Resolve `rel_path` strictly inside `root` without following ANY existing live or dangling
/// symlink along the root or any intermediate/leaf component.
pub fn resolve_confined_path(root: &Path, rel_path: &str) -> Result<PathBuf, TransferError> {
    let clean = validate_safe_rel_path(rel_path)?;
    let root_meta = fs::symlink_metadata(root)
        .map_err(|e| TransferError::UnsafePath(format!("transfer root unavailable: {e}")))?;
    if root_meta.file_type().is_symlink() {
        return Err(TransferError::SymlinkRefused(
            "transfer root must not be a symlink".to_string(),
        ));
    }
    if !root_meta.file_type().is_dir() {
        return Err(TransferError::UnsafePath(
            "transfer root must be a directory".to_string(),
        ));
    }
    let canon_root = fs::canonicalize(root)?;

    let mut cur = root.to_path_buf();
    let mut deepest_existing = canon_root.clone();
    for seg in clean.split('/') {
        cur.push(seg);
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(TransferError::SymlinkRefused(format!(
                        "refusing symlink component at '{seg}'"
                    )));
                }
                if meta.file_type().is_dir() {
                    let canon_dir = fs::canonicalize(&cur)?;
                    if !canon_dir.starts_with(&canon_root) {
                        return Err(TransferError::UnsafePath(
                            "resolved directory escapes transfer root".to_string(),
                        ));
                    }
                    deepest_existing = canon_dir;
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(TransferError::Io(err)),
        }
    }
    if !deepest_existing.starts_with(&canon_root) {
        return Err(TransferError::UnsafePath(
            "resolved path escapes transfer root".to_string(),
        ));
    }
    Ok(cur)
}

/// Ensure parent directories for a confined target path exist without crossing any symlink.
pub fn ensure_confined_parent_dirs(root: &Path, target: &Path) -> Result<(), TransferError> {
    let rel = target
        .strip_prefix(root)
        .map_err(|_| TransferError::UnsafePath("target outside transfer root".to_string()))?;
    let Some(parent_rel) = rel.parent() else {
        return Ok(());
    };
    let mut cur = root.to_path_buf();
    for comp in parent_rel.components() {
        cur.push(comp.as_os_str());
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(TransferError::SymlinkRefused(
                        "refusing symlink parent directory".to_string(),
                    ));
                }
                if !meta.file_type().is_dir() {
                    return Err(TransferError::UnsafePath(
                        "parent component is not a directory".to_string(),
                    ));
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&cur)?;
            }
            Err(err) => return Err(TransferError::Io(err)),
        }
    }
    Ok(())
}

/// Derive a deterministic, path-safe per-actor isolated directory under `dest_root`
/// (`<dest_root>/actor_<32-hex>`) to prevent cross-tenant overwrites and 0-byte skip probing (RSI #16).
pub fn resolve_owner_isolated_root(
    dest_root: &Path,
    owner_actor: &str,
) -> Result<PathBuf, TransferError> {
    let trimmed = owner_actor.trim();
    if trimmed.is_empty()
        || trimmed.len() > 128
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed
            .chars()
            .any(|c| c.is_control() || is_forbidden_bidi_or_format(c))
    {
        return Err(TransferError::UntrustedCaller(
            "invalid owner_actor identifier".to_string(),
        ));
    }
    let root_meta = fs::symlink_metadata(dest_root)
        .map_err(|e| TransferError::UnsafePath(format!("transfer root unavailable: {e}")))?;
    if root_meta.file_type().is_symlink() {
        return Err(TransferError::SymlinkRefused(
            "transfer root must not be a symlink".to_string(),
        ));
    }
    if !root_meta.file_type().is_dir() {
        return Err(TransferError::UnsafePath(
            "transfer root must be a directory".to_string(),
        ));
    }
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"sovereign.transfer.v1:owner:");
    hasher.update(trimmed.as_bytes());
    let digest = hasher.finalize();
    let ns_dir = format!("actor_{}", encode_hex(&digest.as_bytes()[..16]));
    let isolated = dest_root.join(&ns_dir);
    match fs::symlink_metadata(&isolated) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(TransferError::SymlinkRefused(
                    "refusing symlink owner_actor directory".to_string(),
                ));
            }
            if !meta.file_type().is_dir() {
                return Err(TransferError::UnsafePath(
                    "owner_actor path is not a directory".to_string(),
                ));
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(&isolated)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&isolated, fs::Permissions::from_mode(0o700));
            }
        }
        Err(err) => return Err(TransferError::Io(err)),
    }
    let canon_root = fs::canonicalize(dest_root)?;
    let canon_iso = fs::canonicalize(&isolated)?;
    if !canon_iso.starts_with(&canon_root) {
        return Err(TransferError::UnsafePath(
            "owner_actor directory escapes transfer root".to_string(),
        ));
    }
    Ok(isolated)
}

/// Re-verify `root` and EVERY ancestor directory + leaf along `target` contain zero symlinks
/// and stay strictly confined under `root` (TOCTOU defense immediately before `rename`, RSI #16).
pub fn verify_all_ancestors_no_symlink(root: &Path, target: &Path) -> Result<(), TransferError> {
    let root_meta = fs::symlink_metadata(root)
        .map_err(|e| TransferError::UnsafePath(format!("transfer root unavailable: {e}")))?;
    if root_meta.file_type().is_symlink() {
        return Err(TransferError::SymlinkRefused(
            "transfer root replaced with symlink before finalize".to_string(),
        ));
    }
    if !root_meta.file_type().is_dir() {
        return Err(TransferError::UnsafePath(
            "transfer root is no longer a directory".to_string(),
        ));
    }
    let canon_root = fs::canonicalize(root)?;
    let rel = target
        .strip_prefix(root)
        .map_err(|_| TransferError::UnsafePath("target outside confined root".to_string()))?;
    let mut cur = root.to_path_buf();
    for comp in rel.components() {
        cur.push(comp.as_os_str());
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(TransferError::SymlinkRefused(
                        "refusing symlink along ancestor or target path before finalize"
                            .to_string(),
                    ));
                }
                if meta.file_type().is_dir() {
                    let canon_dir = fs::canonicalize(&cur)?;
                    if !canon_dir.starts_with(&canon_root) {
                        return Err(TransferError::UnsafePath(
                            "ancestor directory escapes confined root".to_string(),
                        ));
                    }
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(TransferError::Io(err)),
        }
    }
    Ok(())
}

/// Open an existing regular file for read without following symlinks (`symlink_metadata` +
/// `O_NOFOLLOW` + `fstat` regular-file verification). Catches dangling symlinks fail-closed.
pub fn open_regular_file_nofollow(path: &Path) -> Result<File, TransferError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            return Err(TransferError::SymlinkRefused(
                "refusing to open symlink (including dangling symlink)".to_string(),
            ));
        }
        Ok(meta) if !meta.file_type().is_file() => {
            return Err(TransferError::UnsafePath(
                "refusing non-regular file".to_string(),
            ));
        }
        Ok(_) => {}
        Err(err) => return Err(TransferError::Io(err)),
    }

    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        if UNIX_O_NOFOLLOW != 0 {
            opts.custom_flags(UNIX_O_NOFOLLOW);
        }
    }
    let file = match opts.open(path) {
        Ok(f) => f,
        Err(err) if err.raw_os_error() == Some(62) || err.raw_os_error() == Some(40) => {
            return Err(TransferError::SymlinkRefused(
                "O_NOFOLLOW refused symlink".to_string(),
            ));
        }
        Err(err) => return Err(TransferError::Io(err)),
    };
    if !file.metadata()?.file_type().is_file() {
        return Err(TransferError::UnsafePath(
            "opened descriptor is not a regular file".to_string(),
        ));
    }
    Ok(file)
}
