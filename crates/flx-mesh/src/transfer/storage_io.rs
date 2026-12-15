//! RSI #09 low-level `.flxpart` and `.meta.json` (`.bak`) streaming I/O helpers.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use flx_core::backup_path_for;
use flx_core::config::{is_permission_refusal, path_exists_nofollow, read_regular_file_nofollow};
use serde::{Deserialize, Serialize};

use crate::identity::encode_hex;
use crate::transfer::bitmap::ChunkBitmap;
use crate::transfer::contract::TransferManifest;
use crate::transfer::error::TransferError;
use crate::transfer::manifest_io::{compute_blake3_root, expected_chunk_len};
use crate::transfer::path_guard::UNIX_O_NOFOLLOW;

/// On-disk metadata state persisted beside `.flxpart` via RSI #09 atomic + `.bak` writes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct PartMetaState {
    pub schema_version: String,
    pub transfer_id: String,
    pub blake3_root: String,
    pub total_bytes: u64,
    pub chunk_size_bytes: u32,
    pub chunk_count: u32,
    pub chunk_bitmap: String,
    pub carrier: String,
}

pub(crate) fn create_new_part_file(path: &Path) -> Result<File, TransferError> {
    let mut opts = OpenOptions::new();
    opts.read(true).write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
        if UNIX_O_NOFOLLOW != 0 {
            opts.custom_flags(UNIX_O_NOFOLLOW);
        }
    }
    let file = opts.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    Ok(file)
}

pub(crate) fn open_part_rw_nofollow(path: &Path) -> Result<File, TransferError> {
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(TransferError::SymlinkRefused(
                "refusing symlink .flxpart file".to_string(),
            ));
        }
        if !meta.file_type().is_file() {
            return Err(TransferError::UnsafePath(
                "refusing non-regular .flxpart file".to_string(),
            ));
        }
    }
    let mut opts = OpenOptions::new();
    opts.read(true).write(true);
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
                "O_NOFOLLOW refused .flxpart symlink".to_string(),
            ));
        }
        Err(err) => return Err(TransferError::Io(err)),
    };
    if !file.metadata()?.file_type().is_file() {
        return Err(TransferError::UnsafePath(
            "opened .flxpart is not a regular file".to_string(),
        ));
    }
    Ok(file)
}

fn load_part_meta_with_bak(meta_path: &Path) -> Result<Option<PartMetaState>, TransferError> {
    if !path_exists_nofollow(meta_path) && !path_exists_nofollow(&backup_path_for(meta_path)) {
        return Ok(None);
    }
    match read_regular_file_nofollow(meta_path)
        .and_then(|raw| serde_json::from_slice::<PartMetaState>(&raw).map_err(Into::into))
    {
        Ok(st) => Ok(Some(st)),
        Err(primary_err) => {
            if is_permission_refusal(&primary_err) {
                return Err(TransferError::SymlinkRefused(primary_err.to_string()));
            }
            let bak = backup_path_for(meta_path);
            if path_exists_nofollow(&bak)
                && let Ok(raw) = read_regular_file_nofollow(&bak)
                && let Ok(st) = serde_json::from_slice::<PartMetaState>(&raw)
            {
                return Ok(Some(st));
            }
            Ok(None)
        }
    }
}

pub(crate) fn load_verified_resume_bitmap(
    meta_path: &Path,
    part_file: &mut File,
    manifest: &TransferManifest,
    expected_chunk_hashes: &[[u8; 32]],
) -> Result<ChunkBitmap, TransferError> {
    let mut verified = ChunkBitmap::empty(manifest.chunk_count)?;
    let Some(meta) = load_part_meta_with_bak(meta_path)? else {
        return Ok(verified);
    };
    if meta.transfer_id != manifest.transfer_id
        || meta.blake3_root != manifest.blake3_root
        || meta.chunk_size_bytes != manifest.chunk_size_bytes
        || meta.total_bytes != manifest.total_bytes
        || meta.chunk_count != manifest.chunk_count
    {
        return Ok(verified);
    }
    let Ok(disk_bm) = ChunkBitmap::from_base64url(&meta.chunk_bitmap, manifest.chunk_count) else {
        return Ok(verified);
    };
    let file_len = part_file.metadata()?.len();
    let mut buf = [0u8; 64 * 1024];
    for idx in 0..manifest.chunk_count {
        if !disk_bm.is_set(idx) {
            continue;
        }
        let off = (idx as u64).saturating_mul(manifest.chunk_size_bytes as u64);
        let len = expected_chunk_len(manifest.total_bytes, manifest.chunk_size_bytes, idx);
        if off.saturating_add(len as u64) > file_len {
            continue;
        }
        part_file.seek(SeekFrom::Start(off))?;
        let mut hasher = blake3::Hasher::new();
        let mut left = len;
        let mut ok = true;
        while left > 0 {
            let want = left.min(buf.len());
            let n = part_file.read(&mut buf[..want])?;
            if n == 0 {
                ok = false;
                break;
            }
            hasher.update(&buf[..n]);
            left -= n;
        }
        if ok && *hasher.finalize().as_bytes() == expected_chunk_hashes[idx as usize] {
            verified.set(idx)?;
        }
    }
    Ok(verified)
}

pub(crate) fn stream_file_blake3_hex(file: &mut File) -> Result<String, TransferError> {
    file.seek(SeekFrom::Start(0))?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(encode_hex(hasher.finalize().as_bytes()))
}

pub(crate) fn verify_part_file_full(
    file: &mut File,
    manifest: &TransferManifest,
) -> Result<(), TransferError> {
    let actual_len = file.metadata()?.len();
    if actual_len != manifest.total_bytes {
        return Err(TransferError::IntegrityMismatch(format!(
            "part file length {actual_len} != expected {}",
            manifest.total_bytes
        )));
    }
    file.seek(SeekFrom::Start(0))?;
    let mut whole_hasher = blake3::Hasher::new();
    let mut chunk_hashes = Vec::with_capacity(manifest.chunk_count as usize);
    let mut buf = [0u8; 64 * 1024];
    for idx in 0..manifest.chunk_count {
        let expected_len = expected_chunk_len(manifest.total_bytes, manifest.chunk_size_bytes, idx);
        let mut chunk_hasher = blake3::Hasher::new();
        let mut left = expected_len;
        while left > 0 {
            let want = left.min(buf.len());
            let n = file.read(&mut buf[..want])?;
            if n == 0 {
                return Err(TransferError::IntegrityMismatch(
                    "unexpected EOF during final verification".to_string(),
                ));
            }
            whole_hasher.update(&buf[..n]);
            chunk_hasher.update(&buf[..n]);
            left -= n;
        }
        chunk_hashes.push(*chunk_hasher.finalize().as_bytes());
    }
    let actual_root = encode_hex(&compute_blake3_root(&chunk_hashes));
    if actual_root != manifest.blake3_root {
        return Err(TransferError::IntegrityMismatch(
            "final blake3_root verification failed".to_string(),
        ));
    }
    let actual_file = encode_hex(whole_hasher.finalize().as_bytes());
    if actual_file != manifest.files[0].blake3 {
        return Err(TransferError::IntegrityMismatch(
            "final per-file blake3 verification failed".to_string(),
        ));
    }
    Ok(())
}
