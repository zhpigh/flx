//! Wire message types, error codes, policy, and zeroize-on-drop session keys for `HybridPqHandshake`.

use std::fmt;

use flx_core::CryptoSuiteId;
use ring::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use zeroize::Zeroize;

/// Wire protocol version for `HybridPqHandshake`.
pub const HYBRID_PQ_VERSION: u8 = 1;

/// Domain prefix for transcript hashing.
pub const HYBRID_PQ_TRANSCRIPT_DOMAIN: &str = "flx.hybrid_pq.v1:transcript";

/// Domain prefix for responder static Ed25519 signature over `transcript_hash`.
pub const HYBRID_PQ_SERVER_SIG_DOMAIN: &[u8] = b"flx.hybrid_pq.v1:server_sig:";

/// Domain prefix for initiator static Ed25519 signature over `transcript_hash`.
pub const HYBRID_PQ_CLIENT_SIG_DOMAIN: &[u8] = b"flx.hybrid_pq.v1:client_sig:";

/// Zeroize-on-drop static Ed25519 identity keypair used to mutually authenticate `HybridPqHandshake`.
pub struct HybridStaticIdentity {
    seed: [u8; 32],
    keypair: Ed25519KeyPair,
}

impl HybridStaticIdentity {
    pub fn generate() -> Result<Self, HybridPqError> {
        let mut seed = [0u8; 32];
        getrandom::fill(&mut seed).map_err(|_| HybridPqError::RngFailure)?;
        let res = Self::from_seed(seed);
        seed.zeroize();
        res
    }

    pub fn from_seed(seed: [u8; 32]) -> Result<Self, HybridPqError> {
        let keypair = Ed25519KeyPair::from_seed_unchecked(&seed)
            .map_err(|_| HybridPqError::IdentityAuthFailed("invalid Ed25519 seed"))?;
        Ok(Self { seed, keypair })
    }

    pub fn public_key(&self) -> [u8; 32] {
        let mut out = [0u8; 32];
        out.copy_from_slice(self.keypair.public_key().as_ref());
        out
    }

    pub fn sign_transcript(&self, domain: &[u8], transcript_hash: &[u8; 32]) -> Vec<u8> {
        let mut msg = Vec::with_capacity(domain.len() + 32);
        msg.extend_from_slice(domain);
        msg.extend_from_slice(transcript_hash);
        self.keypair.sign(&msg).as_ref().to_vec()
    }

    pub fn verify_transcript(
        peer_pub: &[u8; 32],
        domain: &[u8],
        transcript_hash: &[u8; 32],
        sig: &[u8],
    ) -> bool {
        if sig.len() != 64 || peer_pub.iter().all(|&b| b == 0) {
            return false;
        }
        let mut msg = Vec::with_capacity(domain.len() + 32);
        msg.extend_from_slice(domain);
        msg.extend_from_slice(transcript_hash);
        UnparsedPublicKey::new(&ED25519, peer_pub)
            .verify(&msg, sig)
            .is_ok()
    }
}

impl fmt::Debug for HybridStaticIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HybridStaticIdentity")
            .field("public_key", &self.public_key())
            .field("seed", &"[REDACTED]")
            .finish()
    }
}

impl Drop for HybridStaticIdentity {
    fn drop(&mut self) {
        self.seed.zeroize();
    }
}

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
    #[error("static peer identity authentication failed: {0}")]
    IdentityAuthFailed(&'static str),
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
            Self::IdentityAuthFailed(_) => "hybrid_pq_identity_auth_failed",
            Self::RngFailure => "hybrid_pq_rng_failure",
        }
    }
}

/// Initiator ClientHello carrying static Ed25519 pubkey, X25519 ephemeral key, and ML-KEM-768 ek.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HybridClientHello {
    pub version: u8,
    pub offered_suite: CryptoSuiteId,
    pub require_pq: bool,
    pub client_static_pub: [u8; 32],
    pub client_nonce: [u8; 32],
    pub client_x25519_pub: [u8; 32],
    pub client_mlkem_ek: Vec<u8>,
}

/// Responder ServerHello carrying static Ed25519 pubkey, X25519 key, ML-KEM-768 ct, MAC, and Ed25519 sig.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HybridServerHello {
    pub version: u8,
    pub selected_suite: CryptoSuiteId,
    pub server_static_pub: [u8; 32],
    pub server_nonce: [u8; 32],
    pub server_x25519_pub: [u8; 32],
    pub server_mlkem_ct: Vec<u8>,
    pub server_confirm_mac: [u8; 32],
    pub server_identity_sig: Vec<u8>,
}

/// Initiator final confirmation message binding the entire handshake transcript with MAC + Ed25519 sig.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HybridClientFinish {
    pub client_confirm_mac: [u8; 32],
    pub client_identity_sig: Vec<u8>,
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

pub(crate) fn compute_transcript_hash(
    client: &HybridClientHello,
    server: &HybridServerHello,
) -> [u8; 32] {
    let mut h = blake3::Hasher::new_derive_key(HYBRID_PQ_TRANSCRIPT_DOMAIN);
    h.update(&[client.version]);
    h.update(&client.offered_suite.wire_id().to_be_bytes());
    h.update(&[u8::from(client.require_pq)]);
    h.update(&client.client_static_pub);
    h.update(&client.client_nonce);
    h.update(&client.client_x25519_pub);
    h.update(&(client.client_mlkem_ek.len() as u32).to_be_bytes());
    h.update(&client.client_mlkem_ek);

    h.update(&[server.version]);
    h.update(&server.selected_suite.wire_id().to_be_bytes());
    h.update(&server.server_static_pub);
    h.update(&server.server_nonce);
    h.update(&server.server_x25519_pub);
    h.update(&(server.server_mlkem_ct.len() as u32).to_be_bytes());
    h.update(&server.server_mlkem_ct);
    *h.finalize().as_bytes()
}

impl Drop for HybridSessionKeys {
    fn drop(&mut self) {
        self.client_to_server_key.zeroize();
        self.server_to_client_key.zeroize();
        self.exporter_secret.zeroize();
    }
}
