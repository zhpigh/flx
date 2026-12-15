//! Streaming BLAKE3 Merkle root computation, manifest builder, and resume plan helpers.

use std::io::Read;
use std::path::Path;
use std::time::UNIX_EPOCH;

use flx_core::QosClass;

use crate::identity::encode_hex;
use crate::transfer::bitmap::{ChunkBitmap, MAX_TRANSFER_CHUNKS};
use crate::transfer::contract::{
    ROOT_HASH_DOMAIN_PREFIX, SOVEREIGN_TRANSFER_SCHEMA_V1, TransferCarrier, TransferFileEntry,
    TransferManifest, TransferResumePlan, is_valid_chunk_size, validate_transfer_id,
};
use crate::transfer::error::TransferError;
use crate::transfer::path_guard::{
    open_regular_file_nofollow, resolve_confined_path, validate_safe_rel_path,
};

/// Compute the deterministic domain-separated `sovereign.transfer.v1` BLAKE3 Merkle root
/// over ordered per-chunk 32-byte BLAKE3 digests.
pub fn compute_blake3_root(chunk_hashes: &[[u8; 32]]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(ROOT_HASH_DOMAIN_PREFIX);
    hasher.update(&(chunk_hashes.len() as u64).to_le_bytes());
    for h in chunk_hashes {
        hasher.update(h);
    }
    *hasher.finalize().as_bytes()
}

/// Compute expected byte length of chunk `index` for a file of `total_bytes`.
pub fn expected_chunk_len(total_bytes: u64, chunk_size_bytes: u32, chunk_index: u32) -> usize {
    let start = (chunk_index as u64).saturating_mul(chunk_size_bytes as u64);
    if start >= total_bytes {
        return 0;
    }
    (total_bytes - start).min(chunk_size_bytes as u64) as usize
}

/// Build a `TransferResumePlan` from a verified manifest and receiver-side verified bitmap.
pub fn build_resume_plan(
    manifest: &TransferManifest,
    verified_bitmap: ChunkBitmap,
    carrier: TransferCarrier,
    skip_zero_bytes: bool,
) -> TransferResumePlan {
    let missing_chunks = verified_bitmap.missing_chunks();
    let bytes_remaining = missing_chunks
        .iter()
        .map(|&idx| expected_chunk_len(manifest.total_bytes, manifest.chunk_size_bytes, idx) as u64)
        .sum();
    TransferResumePlan {
        schema_version: SOVEREIGN_TRANSFER_SCHEMA_V1.to_string(),
        transfer_id: manifest.transfer_id.clone(),
        blake3_root: manifest.blake3_root.clone(),
        carrier,
        qos_class: manifest.qos_class,
        chunk_size_bytes: manifest.chunk_size_bytes,
        chunk_count: manifest.chunk_count,
        completed_chunks: verified_bitmap.completed_count(),
        missing_chunks,
        chunk_bitmap: verified_bitmap,
        skip_zero_bytes,
        bytes_remaining,
    }
}

/// Stream a single sandboxed file (64 KiB read buffer, RAM << 8 MB) to build a verified
/// `TransferManifest` and its ordered per-chunk BLAKE3 digests.
pub fn build_manifest_from_sandbox_file(
    sandbox_root: &Path,
    rel_path: &str,
    transfer_id: &str,
    chunk_size_bytes: u32,
    carrier: TransferCarrier,
    qos_class: QosClass,
) -> Result<(TransferManifest, Vec<[u8; 32]>), TransferError> {
    validate_transfer_id(transfer_id)?;
    if !is_valid_chunk_size(chunk_size_bytes) {
        return Err(TransferError::InvalidChunkSize(chunk_size_bytes));
    }
    let clean_rel = validate_safe_rel_path(rel_path)?;
    let abs = resolve_confined_path(sandbox_root, &clean_rel)?;
    let mut file = open_regular_file_nofollow(&abs)?;
    let meta = file.metadata()?;
    let size_bytes = meta.len();
    let mtime_unix_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);

    let chunk_count_u64 = size_bytes.div_ceil(chunk_size_bytes as u64);
    if chunk_count_u64 > MAX_TRANSFER_CHUNKS as u64 {
        return Err(TransferError::InvalidChunkCount(
            "file exceeds maximum chunk count".to_string(),
        ));
    }
    let chunk_count = chunk_count_u64 as u32;

    let mut file_hasher = blake3::Hasher::new();
    let mut chunk_hashes = Vec::with_capacity(chunk_count as usize);
    let mut buf = [0u8; 64 * 1024];

    let mut remaining_in_file = size_bytes;
    while remaining_in_file > 0 {
        let target_chunk = remaining_in_file.min(chunk_size_bytes as u64) as usize;
        let mut chunk_hasher = blake3::Hasher::new();
        let mut read_so_far = 0usize;
        while read_so_far < target_chunk {
            let to_read = (target_chunk - read_so_far).min(buf.len());
            let n = file.read(&mut buf[..to_read])?;
            if n == 0 {
                return Err(TransferError::IntegrityMismatch(
                    "unexpected EOF while streaming file".to_string(),
                ));
            }
            file_hasher.update(&buf[..n]);
            chunk_hasher.update(&buf[..n]);
            read_so_far += n;
        }
        chunk_hashes.push(*chunk_hasher.finalize().as_bytes());
        remaining_in_file -= target_chunk as u64;
    }

    let file_blake3 = encode_hex(file_hasher.finalize().as_bytes());
    let root_blake3 = encode_hex(&compute_blake3_root(&chunk_hashes));
    let manifest = TransferManifest {
        schema_version: SOVEREIGN_TRANSFER_SCHEMA_V1.to_string(),
        transfer_id: transfer_id.to_string(),
        blake3_root: root_blake3,
        total_bytes: size_bytes,
        chunk_size_bytes,
        chunk_count,
        chunk_bitmap: ChunkBitmap::empty(chunk_count)?,
        files: vec![TransferFileEntry {
            file_id: "f0".to_string(),
            rel_path: clean_rel,
            size_bytes,
            mtime_unix_ms,
            blake3: file_blake3,
        }],
        carrier,
        qos_class,
    };
    Ok((manifest, chunk_hashes))
}
