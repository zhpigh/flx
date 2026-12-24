//! Bounded types, limits, and redacted DTOs for the Wave 63 `sovereign.transfer.v1`
//! resumable chunked byte-stream transfer pipe.

use std::fmt;

use flx_core::QosClass;
use serde::Serialize;

/// Authoritative transfer pipe schema identifier (re-exported from `flx_mesh`).
pub use flx_mesh::SOVEREIGN_TRANSFER_SCHEMA_V1 as SCHEMA_SOVEREIGN_TRANSFER_V1;

/// Maximum concurrent active (`offered` or `active`) transfer sessions (anti-DoS / OOM).
pub const MAX_ACTIVE_TRANSFERS: usize = 32;
/// Maximum terminal (`completed` / `canceled` / `failed` / `expired`) sessions retained in ring.
pub const MAX_HISTORY_TRANSFERS: usize = 128;
/// Hard upper bound on a single transferred file size (1 GiB).
pub const MAX_TRANSFER_FILE_BYTES: u64 = 1024 * 1024 * 1024;
/// Minimum allowed chunk size in bytes (64 bytes; supports compact E2E tests and production).
pub const MIN_PIPE_CHUNK_BYTES: u32 = 64;
/// Default chunk size in bytes (256 KiB).
pub const DEFAULT_PIPE_CHUNK_BYTES: u32 = 256 * 1024;
/// Hard maximum decoded chunk size in bytes (512 KiB; fits inside UDS JSON-RPC frame cap).
pub const MAX_PIPE_CHUNK_BYTES: u32 = 512 * 1024;
/// Maximum canonical RFC 4648 base64 length for `MAX_PIPE_CHUNK_BYTES`.
pub const MAX_PIPE_CHUNK_B64_LEN: usize = (MAX_PIPE_CHUNK_BYTES as usize).div_ceil(3) * 4;
/// Hard maximum number of chunks per transfer (bounds `ChunkBitmap` memory to <= 2 KiB).
pub const MAX_CHUNKS_PER_TRANSFER: u32 = 16_384;
/// Maximum simultaneous in-flight chunk disk writes per session (default `bulk` window).
pub const MAX_CONCURRENT_CHUNKS_PER_SESSION: usize = 8;
/// Bounded high-throughput in-flight chunk window for `QosClass::ObjectStream` (`sen` OSS/SFTP).
pub const OBJECT_STREAM_MAX_INFLIGHT_CHUNKS: usize = 16;

/// Compute bounded concurrent in-flight chunk window for a transfer's QoS class.
pub const fn max_inflight_chunks_for_qos(qos: QosClass) -> usize {
    match qos {
        QosClass::ObjectStream => OBJECT_STREAM_MAX_INFLIGHT_CHUNKS,
        _ => MAX_CONCURRENT_CHUNKS_PER_SESSION,
    }
}
/// Default transfer TTL in seconds (1 hour).
pub const DEFAULT_TRANSFER_TTL_SECS: u64 = 3600;
/// Hard upper bound on transfer TTL in seconds (24 hours).
pub const MAX_TRANSFER_TTL_SECS: u64 = 86_400;
/// Default page size for `transfer.list`.
pub const DEFAULT_TRANSFER_LIST_LIMIT: usize = 32;
/// Hard maximum page size for `transfer.list`.
pub const MAX_TRANSFER_LIST_LIMIT: usize = 128;

/// Lifecycle state of a `sovereign.transfer.v1` chunked pipe session (`Serialize`-only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PipeTransferState {
    Offered,
    Active,
    Completed,
    Canceled,
    Failed,
    Expired,
}

impl PipeTransferState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Offered => "offered",
            Self::Active => "active",
            Self::Completed => "completed",
            Self::Canceled => "canceled",
            Self::Failed => "failed",
            Self::Expired => "expired",
        }
    }

    pub const fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Completed | Self::Canceled | Self::Failed | Self::Expired
        )
    }

    pub fn parse_filter(raw: &str) -> Option<Option<Self>> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "all" => Some(None),
            "offered" => Some(Some(Self::Offered)),
            "active" => Some(Some(Self::Active)),
            "completed" => Some(Some(Self::Completed)),
            "canceled" | "cancelled" => Some(Some(Self::Canceled)),
            "failed" => Some(Some(Self::Failed)),
            "expired" => Some(Some(Self::Expired)),
            _ => None,
        }
    }
}

/// Inclusive contiguous range `[start, end]` of missing chunk indices for compact resume status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct MissingChunkRange {
    pub start: u32,
    pub end: u32,
}

/// Validated input for `transfer.offer` (Wave 63 pipe mode).
#[derive(Debug, Clone)]
pub struct TransferOfferInput {
    pub transfer_id: Option<String>,
    pub circle_id: String,
    pub peer_id: String,
    pub sender_peer_id: Option<String>,
    pub source_path: Option<String>,
    pub file_name: Option<String>,
    pub total_bytes: Option<u64>,
    pub chunk_size: u32,
    pub file_sha256: Option<String>,
    pub ttl_secs: u64,
    pub expires_at_ms: Option<u64>,
    pub circle_mac: Option<[u8; 32]>,
    pub qos_class: QosClass,
}

/// Validated input for `transfer.accept`.
#[derive(Debug, Clone)]
pub struct TransferAcceptInput {
    pub transfer_id: String,
    pub dest_dir: String,
    pub overwrite: bool,
    pub circle_mac: Option<[u8; 32]>,
}

/// Validated input for `transfer.chunk` (custom `Debug` redacts chunk bytes).
#[derive(Clone)]
pub struct TransferChunkInput {
    pub transfer_id: String,
    pub chunk_index: u32,
    pub offset: u64,
    pub data: Vec<u8>,
    pub chunk_sha256: String,
    pub circle_mac: [u8; 32],
    pub sender_peer_id: Option<String>,
    pub expires_at_ms: Option<u64>,
}

impl fmt::Debug for TransferChunkInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TransferChunkInput")
            .field("transfer_id", &self.transfer_id)
            .field("chunk_index", &self.chunk_index)
            .field("offset", &self.offset)
            .field("data", &format!("[REDACTED; {}B]", self.data.len()))
            .field("chunk_sha256", &self.chunk_sha256)
            .field("sender_peer_id", &self.sender_peer_id)
            .field("expires_at_ms", &self.expires_at_ms)
            .finish()
    }
}

/// Validated query filter for `transfer.list`.
#[derive(Debug, Clone)]
pub struct TransferListFilter {
    pub state_label: String,
    pub state: Option<PipeTransferState>,
    pub circle_id: Option<String>,
    pub limit: usize,
}

/// Read-only status view of a single `sovereign.transfer.v1` pipe session (`Serialize`-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TransferSessionView {
    pub transfer_id: String,
    pub circle_id: String,
    pub peer_id: String,
    pub sender_peer_id: String,
    pub file_name: String,
    pub total_bytes: u64,
    pub chunk_size: u32,
    pub total_chunks: u32,
    pub qos_class: QosClass,
    pub max_inflight_chunks: usize,
    pub received_chunks: u32,
    pub received_bytes: u64,
    pub progress_bps: u32,
    pub file_sha256: String,
    pub state: PipeTransferState,
    pub overwrite: bool,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    pub expires_at_ms: u64,
    pub circle_mac: String,
    pub chunk_bitmap: String,
    pub missing_ranges: Vec<MissingChunkRange>,
    pub error_reason: Option<String>,
}

/// Receipt returned by `transfer.accept`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TransferAcceptReceipt {
    pub view: TransferSessionView,
    pub resumed: bool,
}

/// Receipt returned by `transfer.chunk`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TransferChunkReceipt {
    pub transfer_id: String,
    pub chunk_index: u32,
    pub offset: u64,
    pub chunk_bytes: usize,
    pub duplicate: bool,
    pub received_chunks: u32,
    pub total_chunks: u32,
    pub received_bytes: u64,
    pub total_bytes: u64,
    pub state: PipeTransferState,
    pub completed: bool,
    pub chunk_bitmap: String,
    pub missing_ranges: Vec<MissingChunkRange>,
    pub final_file_name: Option<String>,
}

/// Receipt returned by `transfer.cancel`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TransferCancelReceipt {
    pub transfer_id: String,
    pub state: PipeTransferState,
    pub already_terminal: bool,
    pub part_removed: bool,
}

/// Bounded page returned by `transfer.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TransferListPage {
    pub state: String,
    pub circle_id: Option<String>,
    pub transfers: Vec<TransferSessionView>,
    pub has_more: bool,
    pub active_count: usize,
    pub history_count: usize,
}
