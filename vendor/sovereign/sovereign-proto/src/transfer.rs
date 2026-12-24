use crate::common::{MessageOrigin, PlaneId};
use crate::error::ProtoError;
use crate::sensory::PrivacyClass;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Authoritative protocol identifier for chunked verified artifact transfers.
pub const TRANSFER_PROTOCOL: &str = "sovereign.transfer.v1";

/// Computes a lowercase hex-encoded SHA-256 digest of `bytes`.
pub fn compute_sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

/// Decodes a [`TransferChunk`]'s hex payload and verifies its SHA-256 digest.
pub fn verify_chunk(chunk: &TransferChunk) -> Result<Vec<u8>, ProtoError> {
    if chunk.transfer_id.trim().is_empty() {
        return Err(ProtoError::EmptyField("transfer_id"));
    }
    if chunk.total_chunks == 0 || chunk.chunk_index >= chunk.total_chunks {
        return Err(ProtoError::InvalidChunkIndex {
            index: chunk.chunk_index,
            total: chunk.total_chunks,
        });
    }
    let bytes = hex::decode(&chunk.data_hex).map_err(|e| ProtoError::InvalidHex {
        field: "data_hex",
        reason: e.to_string(),
    })?;
    let actual = compute_sha256_hex(&bytes);
    let expected = chunk.sha256_hex.to_ascii_lowercase();
    if actual != expected {
        return Err(ProtoError::ChecksumMismatch { expected, actual });
    }
    Ok(bytes)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferManifest {
    pub transfer_id: String,
    pub file_name: String,
    pub mime_type: String,
    pub total_bytes: u64,
    pub chunk_size: u32,
    pub total_chunks: u32,
    pub sha256_hex: String,
    pub privacy_class: PrivacyClass,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferChunk {
    pub transfer_id: String,
    pub chunk_index: u32,
    pub total_chunks: u32,
    pub offset_bytes: u64,
    pub data_hex: String,
    pub sha256_hex: String,
}

impl TransferChunk {
    /// Constructs a [`TransferChunk`] from raw bytes with an automatically computed SHA-256 digest.
    pub fn from_bytes(
        transfer_id: impl Into<String>,
        chunk_index: u32,
        total_chunks: u32,
        offset_bytes: u64,
        bytes: &[u8],
    ) -> Self {
        Self {
            transfer_id: transfer_id.into(),
            chunk_index,
            total_chunks,
            offset_bytes,
            data_hex: hex::encode(bytes),
            sha256_hex: compute_sha256_hex(bytes),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferAck {
    pub transfer_id: String,
    pub acked_chunk_index: u32,
    pub verified: bool,
    pub next_expected_index: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferResume {
    pub transfer_id: String,
    pub last_verified_chunk_index: Option<u32>,
    pub missing_chunks: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferComplete {
    pub transfer_id: String,
    pub total_bytes: u64,
    pub sha256_hex: String,
    pub verified: bool,
}

/// Payload variants of `sovereign.transfer.v1`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum TransferMessage {
    #[serde(rename = "transfer.manifest")]
    Manifest(TransferManifest),
    #[serde(rename = "transfer.chunk")]
    Chunk(TransferChunk),
    #[serde(rename = "transfer.ack")]
    Ack(TransferAck),
    #[serde(rename = "transfer.resume")]
    Resume(TransferResume),
    #[serde(rename = "transfer.complete")]
    Complete(TransferComplete),
}

impl TransferMessage {
    pub fn validate(&self, origin: MessageOrigin) -> Result<(), ProtoError> {
        match self {
            Self::Manifest(m) => {
                if m.transfer_id.trim().is_empty() {
                    return Err(ProtoError::EmptyField("transfer_id"));
                }
                if m.file_name.trim().is_empty() {
                    return Err(ProtoError::EmptyField("file_name"));
                }
                validate_sha256_hex(&m.sha256_hex)?;
                if origin.is_remote() && !m.privacy_class.allows_remote_egress() {
                    return Err(ProtoError::RemoteEgressForbidden {
                        privacy_class: m.privacy_class,
                    });
                }
                Ok(())
            }
            Self::Chunk(c) => {
                verify_chunk(c)?;
                Ok(())
            }
            Self::Ack(a) => {
                if a.transfer_id.trim().is_empty() {
                    return Err(ProtoError::EmptyField("transfer_id"));
                }
                Ok(())
            }
            Self::Resume(r) => {
                if r.transfer_id.trim().is_empty() {
                    return Err(ProtoError::EmptyField("transfer_id"));
                }
                Ok(())
            }
            Self::Complete(c) => {
                if c.transfer_id.trim().is_empty() {
                    return Err(ProtoError::EmptyField("transfer_id"));
                }
                validate_sha256_hex(&c.sha256_hex)?;
                Ok(())
            }
        }
    }
}

fn validate_sha256_hex(digest: &str) -> Result<(), ProtoError> {
    if digest.len() != 64 {
        return Err(ProtoError::InvalidHex {
            field: "sha256_hex",
            reason: format!("expected 64 hex chars, got {}", digest.len()),
        });
    }
    hex::decode(digest).map_err(|e| ProtoError::InvalidHex {
        field: "sha256_hex",
        reason: e.to_string(),
    })?;
    Ok(())
}

/// Unified `sovereign.transfer.v1` envelope.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransferEnvelope {
    pub protocol: String,
    pub session_id: String,
    pub seq: u64,
    pub t_mono_ns: u64,
    pub origin: MessageOrigin,
    pub source_plane: PlaneId,
    pub target_plane: PlaneId,
    pub payload: TransferMessage,
}

impl TransferEnvelope {
    pub fn new(
        session_id: impl Into<String>,
        seq: u64,
        t_mono_ns: u64,
        origin: MessageOrigin,
        source_plane: PlaneId,
        target_plane: PlaneId,
        payload: TransferMessage,
    ) -> Self {
        Self {
            protocol: TRANSFER_PROTOCOL.to_string(),
            session_id: session_id.into(),
            seq,
            t_mono_ns,
            origin,
            source_plane,
            target_plane,
            payload,
        }
    }

    pub fn validate(&self) -> Result<(), ProtoError> {
        if self.protocol != TRANSFER_PROTOCOL {
            return Err(ProtoError::InvalidProtocolVersion {
                expected: TRANSFER_PROTOCOL,
                actual: self.protocol.clone(),
            });
        }
        if self.session_id.trim().is_empty() {
            return Err(ProtoError::EmptyField("session_id"));
        }
        self.payload.validate(self.origin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_and_chunk_verification() {
        let data = b"sovereign-transfer-payload";
        let digest = compute_sha256_hex(data);
        assert_eq!(digest.len(), 64);

        let mut chunk = TransferChunk::from_bytes("xfer-1", 0, 1, 0, data);
        let decoded = verify_chunk(&chunk).expect("valid chunk");
        assert_eq!(decoded, data);

        chunk.sha256_hex = "0".repeat(64);
        assert_eq!(
            verify_chunk(&chunk).unwrap_err().code(),
            "CHECKSUM_MISMATCH"
        );
    }

    #[test]
    fn manifest_enforces_fail_closed_remote_privacy_class() {
        let manifest = TransferManifest {
            transfer_id: "xfer-secret".to_string(),
            file_name: "vault.bin".to_string(),
            mime_type: "application/octet-stream".to_string(),
            total_bytes: 16,
            chunk_size: 16,
            total_chunks: 1,
            sha256_hex: compute_sha256_hex(b"0123456789abcdef"),
            privacy_class: PrivacyClass::SoulSecret,
        };

        let remote_env = TransferEnvelope::new(
            "sess-1",
            1,
            1_000,
            MessageOrigin::RemotePeer,
            PlaneId::Ori,
            PlaneId::Flx,
            TransferMessage::Manifest(manifest.clone()),
        );
        assert_eq!(
            remote_env.validate().unwrap_err().code(),
            "REMOTE_EGRESS_FORBIDDEN"
        );

        let local_env = TransferEnvelope::new(
            "sess-1",
            2,
            1_001,
            MessageOrigin::LocalUds,
            PlaneId::Ori,
            PlaneId::Jvs,
            TransferMessage::Manifest(manifest),
        );
        assert!(local_env.validate().is_ok());
    }
}
