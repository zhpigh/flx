//! `sovereign.transfer.v1` high-speed resumable chunked file transfer engine.
//!
//! Shared cross-repo contract SSOT across `flx`, `mgo`, and `sen`:
//! - Streaming `BLAKE3` per-chunk & Merkle root verification (`< 8 MB` constant RAM).
//! - Base64url-no-pad `ChunkBitmap` resume & 0-byte instant skip.
//! - Two-phase `.flxpart` + `.meta.json` (`.bak`) RSI #09 / RSI #12 crash-safe atomic storage.
//! - 2–4 parallel chunk lanes + lock-free 4-lane QoS preemption yielding `Bulk` to `Control/RealtimeAv`.
//! - Fail-closed path confinement rejecting `../`, absolute/drive paths, Unicode BiDi, and symlinks.

pub mod bitmap;
pub mod contract;
pub mod engine;
pub mod error;
pub mod manifest_io;
pub mod path_guard;
pub mod qos_arbiter;
pub mod storage;
mod storage_io;
pub mod wire;
pub mod wire_codec;
mod wire_sessions;

pub use bitmap::{ChunkBitmap, MAX_TRANSFER_CHUNKS};
pub use contract::{
    ALLOWED_CHUNK_SIZES_BYTES, DEFAULT_CHUNK_SIZE_BYTES, MAX_CHUNK_SIZE_BYTES,
    MAX_STREAM_BUFFER_BYTES, MAX_TRANSFER_FILES, MIN_CHUNK_SIZE_BYTES, ROOT_HASH_DOMAIN_PREFIX,
    SOVEREIGN_TRANSFER_SCHEMA_V1, TransferCarrier, TransferFileEntry, TransferManifest,
    TransferResumePlan, TransferState, TransferStatusView, UntrustedTransferFileDto,
    UntrustedTransferManifestDto, is_valid_chunk_size, validate_blake3_hex, validate_transfer_id,
};
pub use engine::{
    DEFAULT_PARALLEL_LANES, MAX_PARALLEL_LANES, SovereignTransferReceipt, TransferClientConfig,
    send_sandbox_file,
};
pub use error::TransferError;
pub use manifest_io::{
    build_manifest_from_sandbox_file, build_resume_plan, compute_blake3_root, expected_chunk_len,
};
pub use path_guard::{
    MAX_REL_PATH_BYTES, MAX_REL_PATH_DEPTH, ensure_confined_parent_dirs,
    is_forbidden_bidi_or_format, open_regular_file_nofollow, resolve_confined_path,
    resolve_owner_isolated_root, validate_safe_rel_path, verify_all_ancestors_no_symlink,
};
pub use qos_arbiter::{HighPriorityGuard, TransferQosArbiter};
pub use storage::TransferPartReceiver;
pub use storage_io::MAX_PART_META_BYTES;
pub use wire::{MAX_SERVER_SESSIONS, SERVER_SESSION_IDLE_TIMEOUT, SovereignTransferServer};
pub use wire_codec::{
    CHUNK_SLICE_BYTES, HASH_BATCH_MAX_COUNT, MAX_CONNS_PER_IP, MAX_GLOBAL_CONNS,
    MAX_WIRE_OFFER_CHUNKS, decode_hash_batch, encode_hash_batch,
};
