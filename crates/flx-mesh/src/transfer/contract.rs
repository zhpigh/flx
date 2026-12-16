//! Authoritative `sovereign.transfer.v1` contract types and RSI #06 zero-trust DTOs.

use std::collections::HashSet;

use flx_core::{QosClass, TrustLevel};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::transfer::bitmap::{ChunkBitmap, MAX_TRANSFER_CHUNKS};
use crate::transfer::error::TransferError;
use crate::transfer::path_guard::validate_safe_rel_path;

pub const SOVEREIGN_TRANSFER_SCHEMA_V1: &str = "sovereign.transfer.v1";
pub const MIN_CHUNK_SIZE_BYTES: u32 = 1024 * 1024;
pub const DEFAULT_CHUNK_SIZE_BYTES: u32 = 2 * 1024 * 1024;
pub const MAX_CHUNK_SIZE_BYTES: u32 = 4 * 1024 * 1024;
pub const ALLOWED_CHUNK_SIZES_BYTES: [u32; 3] = [
    MIN_CHUNK_SIZE_BYTES,
    DEFAULT_CHUNK_SIZE_BYTES,
    MAX_CHUNK_SIZE_BYTES,
];
pub const MAX_STREAM_BUFFER_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_TRANSFER_FILES: usize = 4096;
pub const ROOT_HASH_DOMAIN_PREFIX: &[u8] = b"sovereign.transfer.v1:root:";

/// Physical or overlay transport carrier for `sovereign.transfer.v1` (Serialize-only, RSI #06).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferCarrier {
    LanWifi,
    MeshP2p,
    MeshRelay,
    UsbMgo,
    WebShare,
}

impl TransferCarrier {
    pub const ALL: [Self; 5] = [
        Self::LanWifi,
        Self::MeshP2p,
        Self::MeshRelay,
        Self::UsbMgo,
        Self::WebShare,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LanWifi => "lan_wifi",
            Self::MeshP2p => "mesh_p2p",
            Self::MeshRelay => "mesh_relay",
            Self::UsbMgo => "usb_mgo",
            Self::WebShare => "web_share",
        }
    }

    /// Fail-closed parser supporting canonical names plus `mgo` spec aliases (`wired_usb`, `wan_mesh`).
    pub fn parse(raw: &str) -> Result<Self, TransferError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "lan_wifi" => Ok(Self::LanWifi),
            "mesh_p2p" | "wan_mesh" => Ok(Self::MeshP2p),
            "mesh_relay" => Ok(Self::MeshRelay),
            "usb_mgo" | "wired_usb" => Ok(Self::UsbMgo),
            "web_share" => Ok(Self::WebShare),
            other => Err(TransferError::InvalidCarrier(other.to_string())),
        }
    }
}

/// Lifecycle state of a tracked `sovereign.transfer.v1` session (Serialize-only, RSI #06).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferState {
    Offered,
    InProgress,
    Paused,
    Finalizing,
    Completed,
    SkippedZeroBytes,
    Failed,
    Cancelled,
}

impl TransferState {
    pub const ALL: [Self; 8] = [
        Self::Offered,
        Self::InProgress,
        Self::Paused,
        Self::Finalizing,
        Self::Completed,
        Self::SkippedZeroBytes,
        Self::Failed,
        Self::Cancelled,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Offered => "offered",
            Self::InProgress => "in_progress",
            Self::Paused => "paused",
            Self::Finalizing => "finalizing",
            Self::Completed => "completed",
            Self::SkippedZeroBytes => "skipped_zero_bytes",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

/// Verified file metadata entry inside a `TransferManifest` (Serialize-only, RSI #06).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TransferFileEntry {
    pub file_id: String,
    pub rel_path: String,
    pub size_bytes: u64,
    pub mtime_unix_ms: u64,
    pub blake3: String,
}

/// Verified `sovereign.transfer.v1` manifest (Serialize-only, RSI #06).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TransferManifest {
    pub schema_version: String,
    pub transfer_id: String,
    pub blake3_root: String,
    pub total_bytes: u64,
    pub chunk_size_bytes: u32,
    pub chunk_count: u32,
    pub chunk_bitmap: ChunkBitmap,
    pub files: Vec<TransferFileEntry>,
    pub carrier: TransferCarrier,
    pub qos_class: QosClass,
}

/// Computed resume plan returned by `PrepareTransfer` / `transfer.resume` (Serialize-only, RSI #06).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TransferResumePlan {
    pub schema_version: String,
    pub transfer_id: String,
    pub blake3_root: String,
    pub carrier: TransferCarrier,
    pub qos_class: QosClass,
    pub chunk_size_bytes: u32,
    pub chunk_count: u32,
    pub completed_chunks: u32,
    pub missing_chunks: Vec<u32>,
    pub chunk_bitmap: ChunkBitmap,
    pub skip_zero_bytes: bool,
    pub bytes_remaining: u64,
}

/// Read-only status projection of a transfer session (Serialize-only, RSI #06).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TransferStatusView {
    pub transfer_id: String,
    pub blake3_root: String,
    pub state: TransferState,
    pub carrier: TransferCarrier,
    pub qos_class: QosClass,
    pub total_bytes: u64,
    pub chunk_size_bytes: u32,
    pub chunk_count: u32,
    pub completed_chunks: u32,
    pub chunk_bitmap: String,
    pub file_count: usize,
    pub skip_zero_bytes: bool,
}

/// Untrusted JSON ingress DTO for a file entry (RSI #06).
#[derive(Debug, Clone, Deserialize)]
pub struct UntrustedTransferFileDto {
    pub file_id: String,
    pub rel_path: String,
    pub size_bytes: u64,
    #[serde(default)]
    pub mtime_unix_ms: u64,
    pub blake3: String,
}

/// Untrusted JSON ingress DTO for `sovereign.transfer.v1` manifests (RSI #06).
/// Explicitly captures and rejects forged trust/verification booleans or untrusted callers.
#[derive(Debug, Clone, Deserialize)]
pub struct UntrustedTransferManifestDto {
    #[serde(alias = "schema")]
    pub schema_version: String,
    pub transfer_id: String,
    pub blake3_root: String,
    pub total_bytes: u64,
    pub chunk_size_bytes: u32,
    pub chunk_count: u32,
    #[serde(default)]
    pub chunk_bitmap: String,
    pub files: Vec<UntrustedTransferFileDto>,
    pub carrier: String,
    #[serde(default)]
    pub qos_class: Option<String>,
    #[serde(default)]
    pub trust: Option<Value>,
    #[serde(default)]
    pub pubkey_verified: Option<bool>,
    #[serde(default)]
    pub actor_is_human: Option<bool>,
    #[serde(default)]
    pub verified: Option<bool>,
}

impl UntrustedTransferManifestDto {
    #[inline(never)]
    pub fn from_json_value(val: &Value) -> Result<Self, TransferError> {
        let me = |e: flx_core::GuardrailError| TransferError::Protocol(e.to_string());
        let o = flx_core::JsonObj::from_value(val, false).map_err(me)?;
        let schema_version = o
            .opt_str("schema_version")
            .map_err(me)?
            .map_or_else(|| o.req_str("schema").map_err(me), Ok)?;
        let files_arr = o
            .get("files")
            .and_then(Value::as_array)
            .ok_or_else(|| TransferError::Protocol("missing files array".into()))?;
        let mut files = Vec::with_capacity(files_arr.len());
        for item in files_arr {
            let fo = flx_core::JsonObj::from_value(item, false).map_err(me)?;
            files.push(UntrustedTransferFileDto {
                file_id: fo.req_str("file_id").map_err(me)?,
                rel_path: fo.req_str("rel_path").map_err(me)?,
                size_bytes: fo.req_u64("size_bytes").map_err(me)?,
                mtime_unix_ms: fo.opt_u64("mtime_unix_ms").map_err(me)?.unwrap_or(0),
                blake3: fo.req_str("blake3").map_err(me)?,
            });
        }
        Ok(Self {
            schema_version,
            transfer_id: o.req_str("transfer_id").map_err(me)?,
            blake3_root: o.req_str("blake3_root").map_err(me)?,
            total_bytes: o.req_u64("total_bytes").map_err(me)?,
            chunk_size_bytes: o.req_u32("chunk_size_bytes").map_err(me)?,
            chunk_count: o.req_u32("chunk_count").map_err(me)?,
            chunk_bitmap: o.opt_str("chunk_bitmap").map_err(me)?.unwrap_or_default(),
            files,
            carrier: o.req_str("carrier").map_err(me)?,
            qos_class: o.opt_str("qos_class").map_err(me)?,
            trust: o.get("trust").filter(|v| !v.is_null()).cloned(),
            pubkey_verified: o.opt_bool("pubkey_verified").map_err(me)?,
            actor_is_human: o.opt_bool("actor_is_human").map_err(me)?,
            verified: o.opt_bool("verified").map_err(me)?,
        })
    }

    /// Validate every wire field fail-closed and convert into a verified `TransferManifest`.
    pub fn into_validated_manifest(
        self,
        existing_ids: Option<&HashSet<String>>,
    ) -> Result<TransferManifest, TransferError> {
        if self.schema_version != SOVEREIGN_TRANSFER_SCHEMA_V1 {
            return Err(TransferError::InvalidSchema(self.schema_version));
        }
        if self.pubkey_verified == Some(true)
            || self.actor_is_human == Some(true)
            || self.verified == Some(true)
        {
            return Err(TransferError::UntrustedCaller(
                "untrusted manifest attempted to forge verified/human trust state".to_string(),
            ));
        }
        if let Some(ref trust_val) = self.trust {
            let raw = trust_val.as_str().ok_or_else(|| {
                TransferError::UntrustedCaller("trust field must be a valid string".into())
            })?;
            let parsed = TrustLevel::parse(raw).ok_or_else(|| {
                TransferError::UntrustedCaller(format!("unknown trust state '{raw}'"))
            })?;
            if parsed.is_untrusted() {
                return Err(TransferError::UntrustedCaller(
                    "untrusted_external manifest rejected fail-closed".into(),
                ));
            }
        }

        validate_transfer_id(&self.transfer_id)?;
        if existing_ids.is_some_and(|set| set.contains(&self.transfer_id)) {
            return Err(TransferError::DuplicateTransferId(self.transfer_id));
        }
        if !is_valid_chunk_size(self.chunk_size_bytes) {
            return Err(TransferError::InvalidChunkSize(self.chunk_size_bytes));
        }
        validate_blake3_hex(&self.blake3_root)?;
        if self.files.is_empty() || self.files.len() > MAX_TRANSFER_FILES {
            return Err(TransferError::UnsafePath(
                "manifest files[] must contain 1..=4096 entries".to_string(),
            ));
        }

        let mut seen_file_ids = HashSet::with_capacity(self.files.len());
        let mut seen_paths = HashSet::with_capacity(self.files.len());
        let mut sum_bytes = 0u64;
        let mut files = Vec::with_capacity(self.files.len());
        for f in self.files {
            if f.file_id.is_empty() || f.file_id.len() > 64 || !f.file_id.bytes().all(is_id_byte) {
                return Err(TransferError::UnsafePath("invalid file_id".into()));
            }
            if !seen_file_ids.insert(f.file_id.clone()) {
                return Err(TransferError::UnsafePath("duplicate file_id".into()));
            }
            let rel_path = validate_safe_rel_path(&f.rel_path)?;
            if !seen_paths.insert(rel_path.clone()) {
                return Err(TransferError::UnsafePath("duplicate rel_path".into()));
            }
            validate_blake3_hex(&f.blake3)?;
            sum_bytes = sum_bytes.checked_add(f.size_bytes).ok_or_else(|| {
                TransferError::InvalidChunkCount("total_bytes arithmetic overflow".into())
            })?;
            files.push(TransferFileEntry {
                file_id: f.file_id,
                rel_path,
                size_bytes: f.size_bytes,
                mtime_unix_ms: f.mtime_unix_ms,
                blake3: f.blake3,
            });
        }
        if sum_bytes != self.total_bytes {
            return Err(TransferError::InvalidChunkCount(format!(
                "declared total_bytes {} != sum(files) {}",
                self.total_bytes, sum_bytes
            )));
        }

        let expected_chunks_u64 = self.total_bytes.div_ceil(self.chunk_size_bytes as u64);
        if expected_chunks_u64 > MAX_TRANSFER_CHUNKS as u64
            || expected_chunks_u64 != self.chunk_count as u64
        {
            return Err(TransferError::InvalidChunkCount(format!(
                "declared chunk_count {} != expected {}",
                self.chunk_count, expected_chunks_u64
            )));
        }
        let chunk_bitmap = ChunkBitmap::from_base64url(&self.chunk_bitmap, self.chunk_count)?;
        let carrier = TransferCarrier::parse(&self.carrier)?;
        let qos_class = match self.qos_class {
            None => QosClass::Bulk,
            Some(ref raw) => {
                QosClass::parse(raw).ok_or_else(|| TransferError::InvalidQosClass(raw.clone()))?
            }
        };

        Ok(TransferManifest {
            schema_version: SOVEREIGN_TRANSFER_SCHEMA_V1.to_string(),
            transfer_id: self.transfer_id,
            blake3_root: self.blake3_root,
            total_bytes: self.total_bytes,
            chunk_size_bytes: self.chunk_size_bytes,
            chunk_count: self.chunk_count,
            chunk_bitmap,
            files,
            carrier,
            qos_class,
        })
    }
}

pub const fn is_valid_chunk_size(bytes: u32) -> bool {
    matches!(
        bytes,
        MIN_CHUNK_SIZE_BYTES | DEFAULT_CHUNK_SIZE_BYTES | MAX_CHUNK_SIZE_BYTES
    )
}

fn is_id_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_'
}

pub fn validate_transfer_id(id: &str) -> Result<(), TransferError> {
    if !(8..=128).contains(&id.len()) {
        return Err(TransferError::InvalidTransferId(
            "transfer_id must be 8..=128 ASCII chars".into(),
        ));
    }
    if !id.bytes().all(is_id_byte) {
        return Err(TransferError::InvalidTransferId(
            "transfer_id may only contain ASCII alphanumeric, '-', or '_'".into(),
        ));
    }
    Ok(())
}

pub fn validate_blake3_hex(hex_str: &str) -> Result<(), TransferError> {
    if hex_str.len() != 64
        || !hex_str
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(TransferError::InvalidHash(
            "expected 64 lowercase hex characters".into(),
        ));
    }
    Ok(())
}
