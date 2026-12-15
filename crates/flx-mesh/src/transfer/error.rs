//! Machine-stable error types for `sovereign.transfer.v1`.

use thiserror::Error;

/// Errors raised by `sovereign.transfer.v1` contract validation, path guards,
/// atomic `.flxpart` storage, or chunked streaming.
#[derive(Debug, Error)]
pub enum TransferError {
    #[error("invalid transfer schema: {0}")]
    InvalidSchema(String),
    #[error("invalid transfer_id: {0}")]
    InvalidTransferId(String),
    #[error("duplicate transfer_id: {0}")]
    DuplicateTransferId(String),
    #[error("invalid chunk_size_bytes: {0}")]
    InvalidChunkSize(u32),
    #[error("invalid chunk_count: {0}")]
    InvalidChunkCount(String),
    #[error("invalid blake3 digest: {0}")]
    InvalidHash(String),
    #[error("invalid chunk_bitmap: {0}")]
    InvalidBitmap(String),
    #[error("invalid carrier: {0}")]
    InvalidCarrier(String),
    #[error("invalid qos_class: {0}")]
    InvalidQosClass(String),
    #[error("unsafe relative path: {0}")]
    UnsafePath(String),
    #[error("symlink refused: {0}")]
    SymlinkRefused(String),
    #[error("untrusted caller or forged trust state: {0}")]
    UntrustedCaller(String),
    #[error("integrity verification failed: {0}")]
    IntegrityMismatch(String),
    #[error("transfer budget or connection limit exceeded: {0}")]
    BudgetExceeded(String),
    #[error("transfer not found: {0}")]
    NotFound(String),
    #[error("protocol error: {0}")]
    Protocol(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

impl TransferError {
    /// Stable machine error code verified against `contracts/transfer-contract-vectors.json`.
    pub const fn error_code(&self) -> &'static str {
        match self {
            Self::InvalidSchema(_) => "INVALID_SCHEMA",
            Self::InvalidTransferId(_) => "INVALID_TRANSFER_ID",
            Self::DuplicateTransferId(_) => "DUPLICATE_TRANSFER_ID",
            Self::InvalidChunkSize(_) => "INVALID_CHUNK_SIZE",
            Self::InvalidChunkCount(_) => "INVALID_CHUNK_COUNT",
            Self::InvalidHash(_) => "INVALID_HASH",
            Self::InvalidBitmap(_) => "INVALID_BITMAP",
            Self::InvalidCarrier(_) => "INVALID_CARRIER",
            Self::InvalidQosClass(_) => "INVALID_QOS_CLASS",
            Self::UnsafePath(_) => "UNSAFE_PATH",
            Self::SymlinkRefused(_) => "SYMLINK_REFUSED",
            Self::UntrustedCaller(_) => "UNTRUSTED_CALLER",
            Self::IntegrityMismatch(_) => "INTEGRITY_MISMATCH",
            Self::BudgetExceeded(_) => "BUDGET_EXCEEDED",
            Self::NotFound(_) => "NOT_FOUND",
            Self::Protocol(_) => "PROTOCOL_ERROR",
            Self::Io(_) => "IO_ERROR",
        }
    }
}
