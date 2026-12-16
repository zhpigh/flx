//! Wire message types, error codes, policy, and zeroize-on-drop session keys for `HybridPqHandshake`.

use std::fmt;

use flx_core::CryptoSuiteId;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use zeroize::Zeroize;

/// Wire protocol version for `HybridPqHandshake`.
pub const HYBRID_PQ_VERSION: u8 = 1;

/// Domain prefix for transcript hashing.
pub const HYBRID_PQ_TRANSCRIPT_DOMAIN: &str = "flx.hybrid_pq.v1:transcript";

/// Strict downgrade policy: default requires hybrid PQ (`X25519MlKem768Hybrid`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HybridPqPolicy {
    #[default]
    RequireHybridPq,
}

/// Errors emitted during `HybridPqHandshake` negotiation or confirmation.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum HybridPqError {
    #[error("silent downgrade attack detected: peer attempted non-PQ suite '{0}'")]
    DowngradeDetected(String),
    #[error("unsupported handshake protocol version: {0}")]
    UnsupportedVersion(u8),
    #[error("invalid X25519 low-order or non-contributory public key")]
    InvalidX25519Key,
    #[error("invalid ML-KEM-768 key or ciphertext: {0}")]
    InvalidMlKemPayload(String),
    #[error("handshake transcript confirmation MAC mismatch")]
    TranscriptConfirmationFailed,
    #[error("CSPRNG failure")]
    RngFailure,
}

impl HybridPqError {
    pub const fn error_code(&self) -> &'static str {
        match self {
            Self::DowngradeDetected(_) => "hybrid_pq_downgrade_detected",
            Self::UnsupportedVersion(_) => "hybrid_pq_unsupported_version",
            Self::InvalidX25519Key => "hybrid_pq_invalid_x25519_key",
            Self::InvalidMlKemPayload(_) => "hybrid_pq_invalid_mlkem_payload",
            Self::TranscriptConfirmationFailed => "hybrid_pq_transcript_confirmation_failed",
            Self::RngFailure => "hybrid_pq_rng_failure",
        }
    }
}

/// Initiator ClientHello carrying X25519 ephemeral key + ML-KEM-768 encapsulation key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HybridClientHello {
    pub version: u8,
    pub offered_suite: CryptoSuiteId,
    pub require_pq: bool,
    pub client_nonce: [u8; 32],
    pub client_x25519_pub: [u8; 32],
    pub client_mlkem_ek: Vec<u8>,
}

/// Responder ServerHello carrying X25519 key + ML-KEM-768 ciphertext + transcript-bound MAC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HybridServerHello {
    pub version: u8,
    pub selected_suite: CryptoSuiteId,
    pub server_nonce: [u8; 32],
    pub server_x25519_pub: [u8; 32],
    pub server_mlkem_ct: Vec<u8>,
    pub server_confirm_mac: [u8; 32],
}

/// Initiator final confirmation message binding the entire handshake transcript.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HybridClientFinish {
    pub client_confirm_mac: [u8; 32],
}

/// Zeroize-on-drop derived session keys produced by a verified `HybridPqHandshake`.
#[derive(Clone)]
pub struct HybridSessionKeys {
    pub suite: CryptoSuiteId,
    pub session_id: [u8; 16],
    pub transcript_hash: [u8; 32],
    pub client_to_server_key: [u8; 32],
    pub server_to_client_key: [u8; 32],
    pub exporter_secret: [u8; 32],
}

impl HybridSessionKeys {
    pub fn scrub(&mut self) -> bool {
        self.client_to_server_key.zeroize();
        self.server_to_client_key.zeroize();
        self.exporter_secret.zeroize();
        self.client_to_server_key.iter().all(|&b| b == 0)
            && self.server_to_client_key.iter().all(|&b| b == 0)
            && self.exporter_secret.iter().all(|&b| b == 0)
    }
}

impl fmt::Debug for HybridSessionKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HybridSessionKeys")
            .field("suite", &self.suite)
            .field("session_id", &self.session_id)
            .field("keys", &"[REDACTED]")
            .finish()
    }
}

impl Drop for HybridSessionKeys {
    fn drop(&mut self) {
        self.client_to_server_key.zeroize();
        self.server_to_client_key.zeroize();
        self.exporter_secret.zeroize();
    }
}
