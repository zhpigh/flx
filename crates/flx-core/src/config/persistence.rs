//! RSI #09 anti-TOCTOU `0600` atomic file persistence with `O_NOFOLLOW`, validated `.bak`
//! dual-generation rotation (never overwrites healthy `.bak` with corrupt primary), and recovery.

use std::fs::{self, OpenOptions};
use std::io::{Error, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;

use crate::config::{ConfigError, Profile, sanitize_profile};

static ATOMIC_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
const UNIX_O_NOFOLLOW: i32 = 0x0100;
#[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
const UNIX_O_NOFOLLOW: i32 = 0o100000; // 0x8000 (Linux arm/aarch64 O_NOFOLLOW)
#[cfg(all(
    target_os = "linux",
    not(any(target_arch = "aarch64", target_arch = "arm"))
))]
const UNIX_O_NOFOLLOW: i32 = 0x20000;
#[cfg(all(
    unix,
    not(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "linux"
    ))
))]
const UNIX_O_NOFOLLOW: i32 = 0;

/// Serialize-only recovery & sanitization telemetry reported on persisted state load (RSI #06 / #09).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct LoadRecoveryMeta {
    pub recovered_from_backup: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_error: Option<String>,
    pub sanitized_fields: usize,
}

/// Derive the previous-generation sibling `.bak` path for a state file (e.g. `profile.json.bak`).
pub fn backup_path_for(path: &Path) -> PathBuf {
    let mut os = path.as_os_str().to_os_string();
    os.push(".bak");
    PathBuf::from(os)
}

/// Returns `true` if `path` exists as any directory entry, including a dangling symlink (P2-3).
pub fn path_exists_nofollow(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Returns `true` when `err` is a fail-closed symlink/non-regular permission refusal.
pub fn is_permission_refusal(err: &ConfigError) -> bool {
    matches!(err, ConfigError::Io(io_err) if io_err.kind() == ErrorKind::PermissionDenied)
}

/// Maximum allowed byte size for persisted state files read via `read_regular_file_nofollow` (RSI #12).
pub const MAX_STATE_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// Read an existing regular file without following symlinks (`symlink_metadata` + `O_NOFOLLOW` +
/// `fstat` + pre-read `meta.len() > MAX_STATE_FILE_BYTES` OOM guard).
pub fn read_regular_file_nofollow(path: &Path) -> Result<Vec<u8>, ConfigError> {
    read_regular_file_nofollow_bounded(path, MAX_STATE_FILE_BYTES)
}

/// Read an existing regular file without following symlinks, enforcing a strict pre-read
/// `meta.len() > max_bytes` OOM guard and `Read::take(max_bytes + 1)` TOCTOU bound (RSI #12).
pub fn read_regular_file_nofollow_bounded(
    path: &Path,
    max_bytes: u64,
) -> Result<Vec<u8>, ConfigError> {
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        return Err(ConfigError::Io(Error::new(
            ErrorKind::PermissionDenied,
            format!("refusing to follow symlink state file: {}", path.display()),
        )));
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
            // ELOOP (macOS=62, Linux=40) from O_NOFOLLOW when target is a symlink.
            return Err(ConfigError::Io(Error::new(
                ErrorKind::PermissionDenied,
                format!("refusing to follow symlink state file: {}", path.display()),
            )));
        }
        Err(err) => return Err(ConfigError::Io(err)),
    };
    let meta = file.metadata()?;
    if !meta.file_type().is_file() {
        return Err(ConfigError::Io(Error::new(
            ErrorKind::PermissionDenied,
            format!("refusing non-regular state file: {}", path.display()),
        )));
    }
    if meta.len() > max_bytes {
        return Err(ConfigError::Io(Error::new(
            ErrorKind::InvalidData,
            format!(
                "state file {} size {} exceeds cap {} bytes",
                path.display(),
                meta.len(),
                max_bytes
            ),
        )));
    }
    let mut buf = Vec::with_capacity((meta.len() as usize).min(64 * 1024));
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)?;
    if buf.len() as u64 > max_bytes {
        return Err(ConfigError::Io(Error::new(
            ErrorKind::InvalidData,
            format!(
                "state file {} grew beyond cap {} bytes during read",
                path.display(),
                max_bytes
            ),
        )));
    }
    Ok(buf)
}

/// Default JSON validity check for generic state files before rotating into `.bak`.
pub fn is_valid_json_bytes(raw: &[u8]) -> bool {
    !raw.is_empty() && crate::parse_json_utf8::<serde_json::Value>(raw).is_ok()
}

/// Strict `Profile` validity check before rotating previous `profile.json` into `profile.json.bak`.
pub fn is_valid_profile_bytes(raw: &[u8]) -> bool {
    let Ok(profile) = crate::config::profile_parse::parse_profile_from_bytes(raw) else {
        return false;
    };
    Profile::validate_locale_pref(&profile.locale).is_ok()
}

/// Atomically persist `bytes` to `path` with RSI #09 anti-TOCTOU hardening and JSON backup guard.
pub fn write_atomic_restricted_file(path: &Path, bytes: &[u8]) -> Result<(), ConfigError> {
    write_atomic_restricted_file_checked(path, bytes, is_valid_json_bytes)
}

/// Atomically persist `bytes` to `path` using a non-generic validator (`fn(&[u8]) -> bool`)
/// so a corrupted primary file on disk NEVER overwrites a healthy previous-generation `.bak`.
pub fn write_atomic_restricted_file_checked(
    path: &Path,
    bytes: &[u8],
    is_valid_prev: fn(&[u8]) -> bool,
) -> Result<(), ConfigError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(ConfigError::Io(Error::new(
                    ErrorKind::PermissionDenied,
                    format!(
                        "refusing to overwrite symlink state file: {}",
                        path.display()
                    ),
                )));
            }
            if meta.file_type().is_file() {
                match read_regular_file_nofollow(path) {
                    Ok(prev) if is_valid_prev(&prev) => {
                        let bak = backup_path_for(path);
                        if let Ok(bak_meta) = fs::symlink_metadata(&bak)
                            && bak_meta.file_type().is_symlink()
                        {
                            return Err(ConfigError::Io(Error::new(
                                ErrorKind::PermissionDenied,
                                format!(
                                    "refusing to overwrite symlink backup file: {}",
                                    bak.display()
                                ),
                            )));
                        }
                        write_atomic_single(&bak, &prev)?;
                    }
                    Ok(_) => {}
                    Err(err) if is_permission_refusal(&err) => return Err(err),
                    // Oversized/unreadable corrupt primary MUST NOT overwrite healthy .bak.
                    Err(_) => {}
                }
            }
        }
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => return Err(ConfigError::Io(err)),
    }

    write_atomic_single(path, bytes)
}

/// Atomically persist `bytes` to `path` with `0600` permissions, symlink refusal,
/// `.tmp.<pid>.<atomic_seq>` staging, `sync_all`, atomic `rename`, and parent dir `sync_all`
/// without creating a `.bak` sibling (RSI #27).
pub fn write_atomic_file_no_backup(path: &Path, bytes: &[u8]) -> Result<(), ConfigError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        return Err(ConfigError::Io(Error::new(
            ErrorKind::PermissionDenied,
            format!(
                "refusing to overwrite symlink state file: {}",
                path.display()
            ),
        )));
    }
    write_atomic_single(path, bytes)
}

fn write_atomic_single(path: &Path, bytes: &[u8]) -> Result<(), ConfigError> {
    let pid = std::process::id();
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("flx-state");

    let mut last_err = None;
    for attempt in 0..8 {
        let seq = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_name = if attempt == 0 {
            format!(".{file_name}.tmp.{pid}.{seq}")
        } else {
            let rand_hex = random_hex_suffix();
            format!(".{file_name}.tmp.{pid}.{seq}.{rand_hex}")
        };
        let tmp_path = match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.join(tmp_name),
            _ => Path::new(&tmp_name).to_path_buf(),
        };

        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }

        let mut file = match opts.open(&tmp_path) {
            Ok(f) => f,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                last_err = Some(e);
                continue;
            }
            Err(e) => return Err(ConfigError::Io(e)),
        };

        let write_res: Result<(), ConfigError> = (|| {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(fs::Permissions::from_mode(0o600))?;
            }
            file.write_all(bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&tmp_path, path)?;
            #[cfg(unix)]
            if let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
                && let Ok(dir) = fs::File::open(parent)
            {
                let _ = dir.sync_all();
            }
            Ok(())
        })();
        if write_res.is_err() {
            let _ = fs::remove_file(&tmp_path);
        }
        return write_res;
    }

    Err(ConfigError::Io(last_err.unwrap_or_else(|| {
        Error::new(
            ErrorKind::AlreadyExists,
            "failed to allocate unique temp file",
        )
    })))
}

fn random_hex_suffix() -> String {
    let mut raw = [0u8; 8];
    if getrandom::fill(&mut raw).is_err() {
        let fallback = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        raw = fallback.to_le_bytes();
    }
    let mut out = String::with_capacity(16);
    for b in raw {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn recovery_meta(
    recovered_from_backup: bool,
    primary_error: Option<String>,
    sanitized_fields: usize,
) -> LoadRecoveryMeta {
    LoadRecoveryMeta {
        recovered_from_backup,
        primary_error,
        sanitized_fields,
    }
}

/// Shared RSI #09 `.bak` disaster-recovery loader for optional state files that default when absent.
#[inline(never)]
pub fn load_file_with_bak_recovery<T>(
    path: &Path,
    missing_primary_msg: &str,
    default_val: fn() -> T,
    parse_file: fn(&Path) -> Result<(T, usize), ConfigError>,
) -> Result<(T, LoadRecoveryMeta), ConfigError> {
    let bak = backup_path_for(path);
    if !path_exists_nofollow(path) {
        if path_exists_nofollow(&bak) {
            let (val, s) = parse_file(&bak)?;
            return Ok((
                val,
                recovery_meta(true, Some(missing_primary_msg.to_string()), s),
            ));
        }
        return Ok((default_val(), LoadRecoveryMeta::default()));
    }
    match parse_file(path) {
        Ok((val, s)) => Ok((val, recovery_meta(false, None, s))),
        Err(primary_err) => {
            if !is_permission_refusal(&primary_err)
                && path_exists_nofollow(&bak)
                && let Ok((val, s)) = parse_file(&bak)
            {
                return Ok((val, recovery_meta(true, Some(primary_err.to_string()), s)));
            }
            Err(primary_err)
        }
    }
}

/// Load a persisted `Profile` from `path` with RSI #09 secondary host/control sanitization
/// and automatic `.bak` dual-generation disaster recovery if the primary file is corrupted.
pub fn load_profile_with_recovery(path: &Path) -> Result<(Profile, LoadRecoveryMeta), ConfigError> {
    match parse_and_sanitize_profile_file(path) {
        Ok((profile, s)) => Ok((profile, recovery_meta(false, None, s))),
        Err(primary_err) => {
            let bak = backup_path_for(path);
            if !is_permission_refusal(&primary_err)
                && path_exists_nofollow(&bak)
                && let Ok((profile, s)) = parse_and_sanitize_profile_file(&bak)
            {
                return Ok((
                    profile,
                    recovery_meta(true, Some(primary_err.to_string()), s),
                ));
            }
            Err(primary_err)
        }
    }
}

fn parse_and_sanitize_profile_file(path: &Path) -> Result<(Profile, usize), ConfigError> {
    let raw = read_regular_file_nofollow(path)?;
    let mut profile = crate::config::profile_parse::parse_profile_from_bytes(&raw)?;
    profile.locale = Profile::validate_locale_pref(&profile.locale)?;
    let sanitized = sanitize_profile(&mut profile);
    Ok((profile, sanitized))
}
