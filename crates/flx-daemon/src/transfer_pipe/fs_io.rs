//! Safe local filesystem I/O for the Wave 63 `sovereign.transfer.v1` chunked pipe:
//! - Source file reads use `O_NOFOLLOW | O_NONBLOCK`, regular-file `fstat`, and streaming SHA-256.
//! - Destination directory rejects missing/non-directory/symlink paths and checks canonical containment.
//! - Temporary `.flx-part.<transfer_id>.<pid>` files are created `0600` with `O_NOFOLLOW`,
//!   verified by full-file SHA-256 before atomic rename/no-clobber link, and cleaned up on failure/cancel.

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use constant_time_eq::constant_time_eq;
use flx_core::GuardrailError;
use flx_mesh::encode_hex;
use sha2::{Digest, Sha256};

use crate::tunnel::guard::contains_control_or_invisible;

use super::codec::validate_safe_basename;
use super::types::MAX_TRANSFER_FILE_BYTES;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
const SAFE_OPEN_FLAGS: i32 = 0x0100 | 0x0004; // O_NOFOLLOW | O_NONBLOCK
#[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
const SAFE_OPEN_FLAGS: i32 = 0x10000 | 0x0800; // O_NOFOLLOW | O_NONBLOCK
#[cfg(all(
    target_os = "linux",
    not(any(target_arch = "aarch64", target_arch = "arm"))
))]
const SAFE_OPEN_FLAGS: i32 = 0x20000 | 0x0800; // O_NOFOLLOW | O_NONBLOCK
#[cfg(all(
    unix,
    not(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "linux"
    ))
))]
const SAFE_OPEN_FLAGS: i32 = 0;

/// Metadata extracted from a validated local regular source file.
#[derive(Debug, Clone)]
pub struct InspectedSourceFile {
    pub file_name: String,
    pub total_bytes: u64,
    pub file_sha256: String,
}

/// Validated receiver storage paths bound during `transfer.accept`.
#[derive(Debug, Clone)]
pub struct PreparedDestPaths {
    pub raw_dest_dir: PathBuf,
    pub canon_dest_dir: PathBuf,
    pub part_path: PathBuf,
    pub final_path: PathBuf,
}

fn reject_unsafe_path_str(raw: &str, field: &str) -> Result<PathBuf, GuardrailError> {
    if raw.is_empty() || raw.len() > 4096 || raw.trim() != raw {
        return Err(GuardrailError::invalid_argument(
            field,
            "path must be 1..=4096 bytes without surrounding whitespace",
        ));
    }
    if raw.contains('\0') || contains_control_or_invisible(raw) {
        return Err(GuardrailError::invalid_argument(
            field,
            "path contains forbidden control or invisible characters",
        ));
    }
    Ok(PathBuf::from(raw))
}

fn open_regular_nofollow(path: &Path, write: bool, field: &str) -> Result<File, GuardrailError> {
    let pre = fs::symlink_metadata(path)
        .map_err(|e| GuardrailError::invalid_argument(field, &format!("stat failed: {e}")))?;
    if pre.file_type().is_symlink() {
        return Err(GuardrailError::invalid_argument(
            field,
            "refusing symlink file",
        ));
    }
    if !pre.file_type().is_file() {
        return Err(GuardrailError::invalid_argument(
            field,
            "refusing non-regular file (directory/FIFO/device)",
        ));
    }
    let mut opts = OpenOptions::new();
    opts.read(true).write(write);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        if SAFE_OPEN_FLAGS != 0 {
            opts.custom_flags(SAFE_OPEN_FLAGS);
        }
    }
    let file = match opts.open(path) {
        Ok(f) => f,
        Err(err) if matches!(err.raw_os_error(), Some(62 | 40)) => {
            return Err(GuardrailError::invalid_argument(
                field,
                "O_NOFOLLOW refused symlink",
            ));
        }
        Err(err) => {
            return Err(GuardrailError::invalid_argument(
                field,
                &format!("open failed: {err}"),
            ));
        }
    };
    let meta = file
        .metadata()
        .map_err(|e| GuardrailError::invalid_argument(field, &format!("fstat failed: {e}")))?;
    if !meta.file_type().is_file() {
        return Err(GuardrailError::invalid_argument(
            field,
            "not a regular file",
        ));
    }
    Ok(file)
}

/// Inspect a local source file using `O_NOFOLLOW | O_NONBLOCK`, rejecting symlinks/FIFOs/dirs
/// and files exceeding `MAX_TRANSFER_FILE_BYTES`, returning basename + exact size + SHA-256.
pub fn inspect_source_file(raw_path: &str) -> Result<InspectedSourceFile, GuardrailError> {
    let path = reject_unsafe_path_str(raw_path, "source_path")?;
    let base_os = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| GuardrailError::invalid_argument("source_path", "invalid UTF-8 basename"))?;
    let file_name = validate_safe_basename(base_os)?;

    let mut file = open_regular_nofollow(&path, false, "source_path")?;
    let declared_len = file
        .metadata()
        .map_err(|e| GuardrailError::invalid_argument("source_path", &e.to_string()))?
        .len();
    if declared_len == 0 || declared_len > MAX_TRANSFER_FILE_BYTES {
        return Err(GuardrailError::invalid_argument(
            "source_path",
            &format!("source file size {declared_len} must be 1..={MAX_TRANSFER_FILE_BYTES}"),
        ));
    }
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total_read: u64 = 0;
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| GuardrailError::invalid_argument("source_path", &e.to_string()))?;
        if n == 0 {
            break;
        }
        total_read = total_read.saturating_add(n as u64);
        if total_read > MAX_TRANSFER_FILE_BYTES {
            return Err(GuardrailError::invalid_argument(
                "source_path",
                "source file grew beyond size cap during read",
            ));
        }
        hasher.update(&buf[..n]);
    }
    if total_read != declared_len {
        return Err(GuardrailError::conflict(
            "source file changed size while hashing",
        ));
    }
    Ok(InspectedSourceFile {
        file_name,
        total_bytes: total_read,
        file_sha256: encode_hex(&hasher.finalize()),
    })
}

/// Validate `dest_dir` (exists, directory, NOT symlink), confirm canonical parent containment,
/// check `overwrite` against existing leaf, and optionally create `0600` `.flx-part.<id>.<pid>`.
pub fn prepare_dest_storage(
    raw_dest_dir: &str,
    transfer_id: &str,
    file_name: &str,
    overwrite: bool,
    create_part: bool,
) -> Result<PreparedDestPaths, GuardrailError> {
    let raw_dir = reject_unsafe_path_str(raw_dest_dir, "dest_dir")?;
    let safe_name = validate_safe_basename(file_name)?;

    let dir_meta = fs::symlink_metadata(&raw_dir).map_err(|e| {
        GuardrailError::invalid_argument("dest_dir", &format!("dest_dir unavailable: {e}"))
    })?;
    if dir_meta.file_type().is_symlink() {
        return Err(GuardrailError::invalid_argument(
            "dest_dir",
            "refusing symlink dest_dir",
        ));
    }
    if !dir_meta.file_type().is_dir() {
        return Err(GuardrailError::invalid_argument(
            "dest_dir",
            "dest_dir must be an existing directory",
        ));
    }
    let canon_dest_dir = fs::canonicalize(&raw_dir).map_err(|e| {
        GuardrailError::invalid_argument("dest_dir", &format!("cannot canonicalize dest_dir: {e}"))
    })?;

    let final_path = canon_dest_dir.join(&safe_name);
    let part_path = canon_dest_dir.join(format!(".flx-part.{transfer_id}.{}", std::process::id()));
    if final_path.parent() != Some(canon_dest_dir.as_path())
        || part_path.parent() != Some(canon_dest_dir.as_path())
    {
        return Err(GuardrailError::invalid_argument(
            "file_name",
            "resolved target escapes canonical dest_dir",
        ));
    }

    check_final_target_policy(&final_path, overwrite)?;
    if create_part {
        create_new_part_file_0600(&part_path)?;
    }
    Ok(PreparedDestPaths {
        raw_dest_dir: raw_dir,
        canon_dest_dir,
        part_path,
        final_path,
    })
}

fn check_final_target_policy(final_path: &Path, overwrite: bool) -> Result<(), GuardrailError> {
    match fs::symlink_metadata(final_path) {
        Ok(meta) if meta.file_type().is_symlink() => Err(GuardrailError::invalid_argument(
            "dest_dir",
            "refusing symlink at destination file path",
        )),
        Ok(meta) if !meta.file_type().is_file() => Err(GuardrailError::invalid_argument(
            "dest_dir",
            "destination path exists and is not a regular file",
        )),
        Ok(_) if !overwrite => Err(GuardrailError::conflict(
            "destination file already exists (set overwrite=true to replace)",
        )),
        Ok(_) => Ok(()),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(err) => Err(GuardrailError::conflict(&format!(
            "cannot inspect destination path: {err}"
        ))),
    }
}

fn create_new_part_file_0600(part_path: &Path) -> Result<(), GuardrailError> {
    let mut opts = OpenOptions::new();
    opts.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
        if SAFE_OPEN_FLAGS != 0 {
            opts.custom_flags(SAFE_OPEN_FLAGS);
        }
    }
    let file = opts.open(part_path).map_err(|e| {
        GuardrailError::conflict(&format!("failed to create .flx-part temp file: {e}"))
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))
            .map_err(|e| {
                let _ = fs::remove_file(part_path);
                GuardrailError::conflict(&format!("failed to enforce 0600 on .flx-part: {e}"))
            })?;
    }
    Ok(())
}

/// Write a verified chunk slice into `.flx-part.<id>.<pid>` at `offset` with `O_NOFOLLOW`.
pub fn write_chunk_to_part(
    part_path: &Path,
    offset: u64,
    data: &[u8],
) -> Result<(), GuardrailError> {
    let mut file = open_regular_nofollow(part_path, true, "part_file")?;
    file.seek(SeekFrom::Start(offset))
        .map_err(|e| GuardrailError::conflict(&format!("seek .flx-part failed: {e}")))?;
    file.write_all(data)
        .map_err(|e| GuardrailError::conflict(&format!("write .flx-part failed: {e}")))?;
    Ok(())
}

/// Verify full `.flx-part` size and SHA-256, re-verify directory containment, and atomically
/// publish to `final_path` (no-clobber unless `overwrite == true`). Cleans up `.flx-part` on failure.
pub fn finalize_part_file(
    dest: &PreparedDestPaths,
    expected_bytes: u64,
    expected_sha256: &str,
    overwrite: bool,
) -> Result<(), GuardrailError> {
    let res = finalize_part_inner(dest, expected_bytes, expected_sha256, overwrite);
    if res.is_err() {
        remove_part_file_best_effort(&dest.part_path);
    }
    res
}

fn finalize_part_inner(
    dest: &PreparedDestPaths,
    expected_bytes: u64,
    expected_sha256: &str,
    overwrite: bool,
) -> Result<(), GuardrailError> {
    let mut file = open_regular_nofollow(&dest.part_path, false, "part_file")?;
    let actual_len = file
        .metadata()
        .map_err(|e| GuardrailError::conflict(&format!("stat .flx-part failed: {e}")))?
        .len();
    if actual_len != expected_bytes {
        return Err(GuardrailError::conflict(&format!(
            "part file size {actual_len} != expected {expected_bytes}"
        )));
    }
    file.seek(SeekFrom::Start(0))
        .map_err(|e| GuardrailError::conflict(&format!("rewind .flx-part failed: {e}")))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total_read: u64 = 0;
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| GuardrailError::conflict(&e.to_string()))?;
        if n == 0 {
            break;
        }
        total_read = total_read.saturating_add(n as u64);
        hasher.update(&buf[..n]);
    }
    if total_read != expected_bytes {
        return Err(GuardrailError::conflict(
            "unexpected EOF during SHA-256 verification",
        ));
    }
    let observed_hex = encode_hex(&hasher.finalize());
    if !constant_time_eq(observed_hex.as_bytes(), expected_sha256.as_bytes()) {
        return Err(GuardrailError::conflict(
            "whole-file SHA-256 verification failed",
        ));
    }
    file.sync_all()
        .map_err(|e| GuardrailError::conflict(&format!("fsync failed: {e}")))?;
    drop(file);

    // TOCTOU defense immediately prior to publication.
    let dir_meta = fs::symlink_metadata(&dest.raw_dest_dir)
        .map_err(|e| GuardrailError::conflict(&format!("dest_dir unavailable: {e}")))?;
    if dir_meta.file_type().is_symlink() || !dir_meta.file_type().is_dir() {
        return Err(GuardrailError::conflict(
            "dest_dir became symlink or non-directory",
        ));
    }
    let canon_now = fs::canonicalize(&dest.raw_dest_dir)
        .map_err(|e| GuardrailError::conflict(&format!("canonicalize failed: {e}")))?;
    if canon_now != dest.canon_dest_dir {
        return Err(GuardrailError::conflict("dest_dir canonical path changed"));
    }
    check_final_target_policy(&dest.final_path, overwrite)?;

    if overwrite {
        fs::rename(&dest.part_path, &dest.final_path)
            .map_err(|e| GuardrailError::conflict(&format!("atomic rename failed: {e}")))?;
    } else {
        match fs::hard_link(&dest.part_path, &dest.final_path) {
            Ok(()) => {
                let _ = fs::remove_file(&dest.part_path);
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                return Err(GuardrailError::conflict(
                    "destination exists (overwrite=false)",
                ));
            }
            Err(_) => {
                check_final_target_policy(&dest.final_path, false)?;
                fs::rename(&dest.part_path, &dest.final_path)
                    .map_err(|e| GuardrailError::conflict(&format!("atomic rename failed: {e}")))?;
            }
        }
    }

    #[cfg(unix)]
    if let Ok(dir) = File::open(&dest.canon_dest_dir) {
        let _ = dir.sync_all();
    }
    Ok(())
}

/// Non-blocking, symlink-safe removal of a `.flx-part.*` temp file (`true` if removed).
pub fn remove_part_file_best_effort(part_path: &Path) -> bool {
    fs::remove_file(part_path).is_ok()
}
