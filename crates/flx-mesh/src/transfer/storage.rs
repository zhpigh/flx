//! Two-phase crash-safe `.flxpart` + `.meta.json` (`.bak`) disk storage for `sovereign.transfer.v1`.
//!
//! Enforces RSI #09 (`create_new` + `0600` + `O_NOFOLLOW` + `fsync` + atomic `rename` + `.bak`),
//! 0-byte instant skip for already-verified targets, and `< 8 MB` constant streaming RAM.

use std::fs::{self, File};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use flx_core::backup_path_for;
use flx_core::config::{path_exists_nofollow, write_atomic_restricted_file_checked};

use crate::identity::encode_hex;
use crate::transfer::bitmap::ChunkBitmap;
use crate::transfer::contract::{
    SOVEREIGN_TRANSFER_SCHEMA_V1, TransferCarrier, TransferManifest, TransferResumePlan,
};
use crate::transfer::error::TransferError;
use crate::transfer::manifest_io::{build_resume_plan, compute_blake3_root, expected_chunk_len};
use crate::transfer::path_guard::{
    ensure_confined_parent_dirs, open_regular_file_nofollow, resolve_confined_path,
    resolve_owner_isolated_root, verify_all_ancestors_no_symlink,
};
use crate::transfer::storage_io::{
    PartMetaState, create_new_part_file, is_valid_part_meta_bytes, load_verified_resume_bitmap,
    open_part_rw_nofollow, stream_file_blake3_hex, verify_part_file_full,
};

/// Crash-safe two-phase file receiver for a single-file `sovereign.transfer.v1` session.
#[derive(Debug)]
pub struct TransferPartReceiver {
    manifest: TransferManifest,
    expected_chunk_hashes: Vec<[u8; 32]>,
    confined_root: PathBuf,
    owner_actor: Option<String>,
    final_path: PathBuf,
    part_path: PathBuf,
    meta_path: PathBuf,
    part_file: Option<File>,
    bitmap: ChunkBitmap,
    skipped_zero_bytes: bool,
}

impl TransferPartReceiver {
    /// Prepare destination storage, returning `(receiver, resume_plan)`.
    pub fn prepare(
        dest_root: &Path,
        manifest: TransferManifest,
        expected_chunk_hashes: Vec<[u8; 32]>,
    ) -> Result<(Self, TransferResumePlan), TransferError> {
        Self::prepare_in_root(dest_root, None, manifest, expected_chunk_hashes)
    }

    /// Prepare destination storage strictly isolated under `<dest_root>/actor_<hash>/...`
    /// to prevent cross-tenant overwrites and 0-byte instant-skip probing (RSI #16).
    pub fn prepare_for_actor(
        dest_root: &Path,
        owner_actor: &str,
        manifest: TransferManifest,
        expected_chunk_hashes: Vec<[u8; 32]>,
    ) -> Result<(Self, TransferResumePlan), TransferError> {
        let isolated_root = resolve_owner_isolated_root(dest_root, owner_actor)?;
        Self::prepare_in_root(
            &isolated_root,
            Some(owner_actor.trim().to_string()),
            manifest,
            expected_chunk_hashes,
        )
    }

    fn prepare_in_root(
        dest_root: &Path,
        owner_actor: Option<String>,
        mut manifest: TransferManifest,
        expected_chunk_hashes: Vec<[u8; 32]>,
    ) -> Result<(Self, TransferResumePlan), TransferError> {
        if manifest.files.len() != 1 {
            return Err(TransferError::Protocol(
                "TransferPartReceiver expects single-file manifest".to_string(),
            ));
        }
        if expected_chunk_hashes.len() != manifest.chunk_count as usize {
            return Err(TransferError::InvalidChunkCount(
                "expected_chunk_hashes length mismatch".to_string(),
            ));
        }
        let computed_root = encode_hex(&compute_blake3_root(&expected_chunk_hashes));
        if computed_root != manifest.blake3_root {
            return Err(TransferError::IntegrityMismatch(
                "chunk hashes do not match manifest blake3_root".to_string(),
            ));
        }

        let file_entry = &manifest.files[0];
        let final_path = resolve_confined_path(dest_root, &file_entry.rel_path)?;
        ensure_confined_parent_dirs(dest_root, &final_path)?;

        let parent = final_path.parent().unwrap_or(dest_root);
        let part_path = parent.join(format!(".mgo_flx_{}.flxpart", manifest.transfer_id));
        let meta_path = parent.join(format!(".mgo_flx_{}.meta.json", manifest.transfer_id));

        if path_exists_nofollow(&final_path) {
            let mut existing = open_regular_file_nofollow(&final_path)?;
            if existing.metadata()?.len() == file_entry.size_bytes
                && stream_file_blake3_hex(&mut existing)? == file_entry.blake3
            {
                let full_bm = ChunkBitmap::full(manifest.chunk_count)?;
                manifest.chunk_bitmap = full_bm.clone();
                let plan = build_resume_plan(&manifest, full_bm.clone(), manifest.carrier, true);
                let recv = Self {
                    manifest,
                    expected_chunk_hashes,
                    confined_root: dest_root.to_path_buf(),
                    owner_actor,
                    final_path,
                    part_path,
                    meta_path,
                    part_file: None,
                    bitmap: full_bm,
                    skipped_zero_bytes: true,
                };
                return Ok((recv, plan));
            }
        }

        let (part_file, bitmap) = if path_exists_nofollow(&part_path) {
            let mut f = open_part_rw_nofollow(&part_path)?;
            let mut bm =
                load_verified_resume_bitmap(&meta_path, &mut f, &manifest, &expected_chunk_hashes)?;
            if bm.chunk_count() != manifest.chunk_count {
                bm = ChunkBitmap::empty(manifest.chunk_count)?;
            }
            (f, bm)
        } else {
            // RSI #16: Fresh empty `.flxpart` MUST force an all-zero bitmap and clear any stale meta/.bak.
            let _ = fs::remove_file(&meta_path);
            let _ = fs::remove_file(backup_path_for(&meta_path));
            let f = create_new_part_file(&part_path)?;
            (f, ChunkBitmap::empty(manifest.chunk_count)?)
        };
        manifest.chunk_bitmap = bitmap.clone();

        let recv = Self {
            manifest,
            expected_chunk_hashes,
            confined_root: dest_root.to_path_buf(),
            owner_actor,
            final_path,
            part_path,
            meta_path,
            part_file: Some(part_file),
            bitmap,
            skipped_zero_bytes: false,
        };
        recv.persist_meta()?;
        let plan = build_resume_plan(
            &recv.manifest,
            recv.bitmap.clone(),
            recv.manifest.carrier,
            false,
        );
        Ok((recv, plan))
    }

    pub fn skipped_zero_bytes(&self) -> bool {
        self.skipped_zero_bytes
    }

    pub fn bitmap(&self) -> &ChunkBitmap {
        &self.bitmap
    }

    pub fn manifest(&self) -> &TransferManifest {
        &self.manifest
    }

    pub fn part_path(&self) -> &Path {
        &self.part_path
    }

    pub fn meta_path(&self) -> &Path {
        &self.meta_path
    }

    pub fn final_path(&self) -> &Path {
        &self.final_path
    }

    pub fn owner_actor(&self) -> Option<&str> {
        self.owner_actor.as_deref()
    }

    /// Write one sub-slice of `chunk_index` at `slice_offset` into `.flxpart`.
    pub fn write_chunk_slice(
        &mut self,
        chunk_index: u32,
        slice_offset: usize,
        slice: &[u8],
    ) -> Result<(), TransferError> {
        let Some(ref mut file) = self.part_file else {
            return Ok(());
        };
        if chunk_index >= self.manifest.chunk_count {
            return Err(TransferError::InvalidBitmap(format!(
                "chunk_index {chunk_index} out of bounds"
            )));
        }
        let expected_len = expected_chunk_len(
            self.manifest.total_bytes,
            self.manifest.chunk_size_bytes,
            chunk_index,
        );
        let end = slice_offset
            .checked_add(slice.len())
            .ok_or_else(|| TransferError::Protocol("slice offset overflow".to_string()))?;
        if end > expected_len {
            return Err(TransferError::IntegrityMismatch(format!(
                "chunk {chunk_index} slice exceeds expected length {expected_len}"
            )));
        }
        let base_off = (chunk_index as u64)
            .checked_mul(self.manifest.chunk_size_bytes as u64)
            .and_then(|o| o.checked_add(slice_offset as u64))
            .ok_or_else(|| TransferError::Protocol("file offset overflow".to_string()))?;
        file.seek(SeekFrom::Start(base_off))?;
        file.write_all(slice)?;
        Ok(())
    }

    /// Verify a completed chunk's BLAKE3 digest, update the bitmap, and atomically persist `.meta.json`.
    pub fn commit_verified_chunk(
        &mut self,
        chunk_index: u32,
        observed_hash: [u8; 32],
    ) -> Result<bool, TransferError> {
        if chunk_index >= self.manifest.chunk_count {
            return Err(TransferError::InvalidBitmap(format!(
                "chunk_index {chunk_index} out of bounds"
            )));
        }
        if self.expected_chunk_hashes[chunk_index as usize] != observed_hash {
            return Err(TransferError::IntegrityMismatch(format!(
                "chunk {chunk_index} BLAKE3 mismatch"
            )));
        }
        self.bitmap.set(chunk_index)?;
        self.persist_meta()?;
        Ok(self.bitmap.is_complete())
    }

    /// Write and verify a full chunk in one call.
    pub fn write_verified_chunk(
        &mut self,
        chunk_index: u32,
        data: &[u8],
    ) -> Result<bool, TransferError> {
        let expected_len = expected_chunk_len(
            self.manifest.total_bytes,
            self.manifest.chunk_size_bytes,
            chunk_index,
        );
        if data.len() != expected_len {
            return Err(TransferError::IntegrityMismatch(format!(
                "chunk {chunk_index} len {} != expected {expected_len}",
                data.len()
            )));
        }
        let digest = *blake3::hash(data).as_bytes();
        if self.expected_chunk_hashes[chunk_index as usize] != digest {
            return Err(TransferError::IntegrityMismatch(format!(
                "chunk {chunk_index} BLAKE3 mismatch"
            )));
        }
        self.write_chunk_slice(chunk_index, 0, data)?;
        self.commit_verified_chunk(chunk_index, digest)
    }

    /// Verify full file BLAKE3 + `blake3_root`, restore `mtime`, `fsync`, and atomic `rename`.
    pub fn finalize(mut self) -> Result<PathBuf, TransferError> {
        if self.skipped_zero_bytes {
            return Ok(self.final_path);
        }
        if !self.bitmap.is_complete() {
            return Err(TransferError::IntegrityMismatch(format!(
                "cannot finalize incomplete transfer: {}/{} chunks",
                self.bitmap.completed_count(),
                self.manifest.chunk_count
            )));
        }
        let mut file = self
            .part_file
            .take()
            .ok_or_else(|| TransferError::Protocol("missing part file handle".to_string()))?;

        if let Err(err) = verify_part_file_full(&mut file, &self.manifest) {
            drop(file);
            self.cleanup_artifacts();
            return Err(err);
        }

        if let Some(entry) = self.manifest.files.first()
            && entry.mtime_unix_ms > 0
        {
            let mtime = UNIX_EPOCH + Duration::from_millis(entry.mtime_unix_ms);
            let _ = file.set_modified(mtime);
        }
        file.sync_all()?;
        drop(file);

        // RSI #16: Re-verify ALL ancestor directories + leaf have zero symlinks right before rename.
        if let Err(err) = verify_all_ancestors_no_symlink(&self.confined_root, &self.final_path)
            .and_then(|_| verify_all_ancestors_no_symlink(&self.confined_root, &self.part_path))
        {
            self.cleanup_artifacts();
            return Err(err);
        }

        fs::rename(&self.part_path, &self.final_path)?;
        #[cfg(unix)]
        if let Some(parent) = self.final_path.parent()
            && let Ok(dir) = File::open(parent)
        {
            let _ = dir.sync_all();
        }
        let _ = fs::remove_file(&self.meta_path);
        let _ = fs::remove_file(backup_path_for(&self.meta_path));
        Ok(self.final_path)
    }

    /// Update active carrier on cross-carrier handoff (`usb_mgo` -> `lan_wifi` / `mesh_p2p`).
    pub fn switch_carrier(&mut self, carrier: TransferCarrier) -> Result<(), TransferError> {
        self.manifest.carrier = carrier;
        if !self.skipped_zero_bytes {
            self.persist_meta()?;
        }
        Ok(())
    }

    fn persist_meta(&self) -> Result<(), TransferError> {
        let state = PartMetaState {
            schema_version: SOVEREIGN_TRANSFER_SCHEMA_V1.to_string(),
            transfer_id: self.manifest.transfer_id.clone(),
            blake3_root: self.manifest.blake3_root.clone(),
            total_bytes: self.manifest.total_bytes,
            chunk_size_bytes: self.manifest.chunk_size_bytes,
            chunk_count: self.manifest.chunk_count,
            chunk_bitmap: self.bitmap.to_base64url(),
            carrier: self.manifest.carrier.as_str().to_string(),
        };
        let bytes = flx_core::to_compact_json_vec(&state)
            .map_err(|e| TransferError::Protocol(format!("serialize part meta: {e}")))?;
        write_atomic_restricted_file_checked(&self.meta_path, &bytes, is_valid_part_meta_bytes)
            .map_err(|e| TransferError::Protocol(format!("persist part meta: {e}")))
    }

    fn cleanup_artifacts(&self) {
        let _ = fs::remove_file(&self.part_path);
        let _ = fs::remove_file(&self.meta_path);
        let _ = fs::remove_file(backup_path_for(&self.meta_path));
    }
}
