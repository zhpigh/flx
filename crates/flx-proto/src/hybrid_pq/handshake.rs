//! Hybrid Post-Quantum Handshake (`HybridPqHandshake`):
//! X25519 real ECDH + pure-Rust FIPS 203 ML-KEM-768 KEM + HKDF-BLAKE3 transcript-bound KDF
//! with strict anti-downgrade protection (forbids silent downgrade to classical-only).

use std::fmt;

use constant_time_eq::constant_time_eq;
use flx_core::CryptoSuiteId;
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroize;

use super::mlkem768::{
    MLKEM768_CT_LEN, MLKEM768_EK_LEN, MlKem768Ciphertext, MlKem768DecapKey, MlKem768EncapKey,
    MlKem768Provider, PureRustMlKem768,
};
use super::types::{
    HYBRID_PQ_CLIENT_SIG_DOMAIN, HYBRID_PQ_SERVER_SIG_DOMAIN, HYBRID_PQ_VERSION,
    HybridClientFinish, HybridClientHello, HybridPqError, HybridPqPolicy, HybridServerHello,
    HybridSessionKeys, HybridStaticIdentity, compute_transcript_hash,
};

const HYBRID_PQ_IKM_DOMAIN: &[u8] = b"flx.hybrid_pq.v1:ikm:";

/// Pending initiator handshake state (zeroized on drop).
pub struct HybridClientState {
    x25519_secret: StaticSecret,
    mlkem_dk: MlKem768DecapKey,
    client_hello: HybridClientHello,
    expected_server_pub: [u8; 32],
    policy: HybridPqPolicy,
}

impl fmt::Debug for HybridClientState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HybridClientState")
            .field("policy", &self.policy)
            .field("secrets", &"[REDACTED]")
            .finish()
    }
}

impl Drop for HybridClientState {
    fn drop(&mut self) {
        self.x25519_secret.zeroize();
    }
}

/// Pending responder handshake state awaiting `HybridClientFinish`.
pub struct HybridServerPending {
    expected_client_mac: [u8; 32],
    client_static_pub: [u8; 32],
    transcript_hash: [u8; 32],
    keys: HybridSessionKeys,
}

impl fmt::Debug for HybridServerPending {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HybridServerPending")
            .field("keys", &self.keys)
            .finish_non_exhaustive()
    }
}

impl Drop for HybridServerPending {
    fn drop(&mut self) {
        self.expected_client_mac.zeroize();
    }
}

/// Hybrid X25519 + ML-KEM-768 handshake driver with strict anti-downgrade verification.
pub struct HybridPqHandshake<P: MlKem768Provider = PureRustMlKem768> {
    provider: P,
    policy: HybridPqPolicy,
}

impl<P: MlKem768Provider> fmt::Debug for HybridPqHandshake<P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HybridPqHandshake")
            .field("policy", &self.policy)
            .finish_non_exhaustive()
    }
}

impl Default for HybridPqHandshake<PureRustMlKem768> {
    fn default() -> Self {
        Self::new(PureRustMlKem768, HybridPqPolicy::RequireHybridPq)
    }
}

impl<P: MlKem768Provider> HybridPqHandshake<P> {
    pub fn new(provider: P, policy: HybridPqPolicy) -> Self {
        Self { provider, policy }
    }

    /// Step 1 (Initiator): generate ephemeral X25519 + ML-KEM-768 keypairs and bind static identity.
    pub fn client_init(
        &self,
        local_id: &HybridStaticIdentity,
        expected_server_pub: [u8; 32],
    ) -> Result<(HybridClientState, HybridClientHello), HybridPqError> {
        if expected_server_pub.iter().all(|&b| b == 0) {
            return Err(HybridPqError::IdentityAuthFailed(
                "expected server static public key cannot be all-zero",
            ));
        }
        let mut x_raw = [0u8; 32];
        let mut client_nonce = [0u8; 32];
        getrandom::fill(&mut x_raw).map_err(|_| HybridPqError::RngFailure)?;
        getrandom::fill(&mut client_nonce).map_err(|_| HybridPqError::RngFailure)?;
        let x25519_secret = StaticSecret::from(x_raw);
        x_raw.zeroize();
        let client_x25519_pub = PublicKey::from(&x25519_secret).to_bytes();

        let (ek, dk) = self
            .provider
            .keygen()
            .map_err(|e| HybridPqError::InvalidMlKemPayload(e.to_string()))?;

        let hello = HybridClientHello {
            version: HYBRID_PQ_VERSION,
            offered_suite: CryptoSuiteId::X25519MlKem768Hybrid,
            require_pq: self.policy == HybridPqPolicy::RequireHybridPq,
            client_static_pub: local_id.public_key(),
            client_nonce,
            client_x25519_pub,
            client_mlkem_ek: ek.0,
        };
        Ok((
            HybridClientState {
                x25519_secret,
                mlkem_dk: dk,
                client_hello: hello.clone(),
                expected_server_pub,
                policy: self.policy,
            },
            hello,
        ))
    }

    /// Step 2 (Responder): enforce no downgrade & expected client static pubkey, derive keys, sign transcript.
    pub fn server_respond(
        &self,
        local_id: &HybridStaticIdentity,
        expected_client_pub: [u8; 32],
        client_hello: &HybridClientHello,
    ) -> Result<(HybridServerPending, HybridServerHello), HybridPqError> {
        validate_client_hello(client_hello, self.policy)?;
        if expected_client_pub.iter().all(|&b| b == 0)
            || !constant_time_eq(&client_hello.client_static_pub, &expected_client_pub)
        {
            return Err(HybridPqError::IdentityAuthFailed(
                "client static identity mismatch",
            ));
        }

        let mut x_raw = [0u8; 32];
        let mut server_nonce = [0u8; 32];
        getrandom::fill(&mut x_raw).map_err(|_| HybridPqError::RngFailure)?;
        getrandom::fill(&mut server_nonce).map_err(|_| HybridPqError::RngFailure)?;
        let server_x_secret = StaticSecret::from(x_raw);
        x_raw.zeroize();
        let server_x25519_pub = PublicKey::from(&server_x_secret).to_bytes();

        let mut ss_x25519 = x25519_ecdh(&server_x_secret, &client_hello.client_x25519_pub)?;
        let (ct, ss_mlkem) = self
            .provider
            .encapsulate(&MlKem768EncapKey(client_hello.client_mlkem_ek.clone()))
            .map_err(|e| HybridPqError::InvalidMlKemPayload(e.to_string()))?;

        let mut server_hello = HybridServerHello {
            version: HYBRID_PQ_VERSION,
            selected_suite: CryptoSuiteId::X25519MlKem768Hybrid,
            server_static_pub: local_id.public_key(),
            server_nonce,
            server_x25519_pub,
            server_mlkem_ct: ct.0,
            server_confirm_mac: [0u8; 32],
            server_identity_sig: Vec::new(),
        };

        let transcript = compute_transcript_hash(client_hello, &server_hello);
        let (keys, server_mac, client_mac) = derive_hybrid_keys(
            &ss_x25519,
            ss_mlkem.as_bytes(),
            &transcript,
            &server_hello.selected_suite,
        );
        ss_x25519.zeroize();
        server_hello.server_confirm_mac = server_mac;
        server_hello.server_identity_sig =
            local_id.sign_transcript(HYBRID_PQ_SERVER_SIG_DOMAIN, &transcript);

        Ok((
            HybridServerPending {
                expected_client_mac: client_mac,
                client_static_pub: client_hello.client_static_pub,
                transcript_hash: transcript,
                keys,
            },
            server_hello,
        ))
    }

    /// Step 3 (Initiator): verify no downgrade, verify server static identity + Ed25519 sig + MAC, sign finish.
    pub fn client_finish(
        &self,
        local_id: &HybridStaticIdentity,
        state: HybridClientState,
        server_hello: &HybridServerHello,
    ) -> Result<(HybridSessionKeys, HybridClientFinish), HybridPqError> {
        validate_server_hello(server_hello, state.policy)?;
        if !constant_time_eq(&server_hello.server_static_pub, &state.expected_server_pub) {
            return Err(HybridPqError::IdentityAuthFailed(
                "server static identity mismatch",
            ));
        }

        let transcript = compute_transcript_hash(&state.client_hello, server_hello);
        if !HybridStaticIdentity::verify_transcript(
            &state.expected_server_pub,
            HYBRID_PQ_SERVER_SIG_DOMAIN,
            &transcript,
            &server_hello.server_identity_sig,
        ) {
            return Err(HybridPqError::IdentityAuthFailed(
                "server Ed25519 transcript signature verification failed",
            ));
        }

        let mut ss_x25519 = x25519_ecdh(&state.x25519_secret, &server_hello.server_x25519_pub)?;
        let ss_mlkem = self
            .provider
            .decapsulate(
                &state.mlkem_dk,
                &MlKem768Ciphertext(server_hello.server_mlkem_ct.clone()),
            )
            .map_err(|e| HybridPqError::InvalidMlKemPayload(e.to_string()))?;

        let (keys, expected_server_mac, client_mac) = derive_hybrid_keys(
            &ss_x25519,
            ss_mlkem.as_bytes(),
            &transcript,
            &server_hello.selected_suite,
        );
        ss_x25519.zeroize();

        if !constant_time_eq(&server_hello.server_confirm_mac, &expected_server_mac) {
            return Err(HybridPqError::TranscriptConfirmationFailed);
        }
        let client_identity_sig =
            local_id.sign_transcript(HYBRID_PQ_CLIENT_SIG_DOMAIN, &transcript);
        Ok((
            keys,
            HybridClientFinish {
                client_confirm_mac: client_mac,
                client_identity_sig,
            },
        ))
    }

    /// Step 4 (Responder): verify initiator Ed25519 transcript signature and confirmation MAC.
    pub fn server_finish(
        &self,
        pending: HybridServerPending,
        finish: &HybridClientFinish,
    ) -> Result<HybridSessionKeys, HybridPqError> {
        if !HybridStaticIdentity::verify_transcript(
            &pending.client_static_pub,
            HYBRID_PQ_CLIENT_SIG_DOMAIN,
            &pending.transcript_hash,
            &finish.client_identity_sig,
        ) {
            return Err(HybridPqError::IdentityAuthFailed(
                "client Ed25519 transcript signature verification failed",
            ));
        }
        if !constant_time_eq(&finish.client_confirm_mac, &pending.expected_client_mac) {
            return Err(HybridPqError::TranscriptConfirmationFailed);
        }
        Ok(pending.keys.clone())
    }
}

fn validate_client_hello(
    hello: &HybridClientHello,
    policy: HybridPqPolicy,
) -> Result<(), HybridPqError> {
    if hello.version != HYBRID_PQ_VERSION {
        return Err(HybridPqError::UnsupportedVersion(hello.version));
    }
    if policy == HybridPqPolicy::RequireHybridPq
        && (!hello.require_pq || hello.offered_suite != CryptoSuiteId::X25519MlKem768Hybrid)
    {
        return Err(HybridPqError::DowngradeDetected(
            hello.offered_suite.as_str().to_string(),
        ));
    }
    if hello.client_mlkem_ek.len() != MLKEM768_EK_LEN {
        return Err(HybridPqError::InvalidMlKemPayload(format!(
            "expected {}B ek, got {}B",
            MLKEM768_EK_LEN,
            hello.client_mlkem_ek.len()
        )));
    }
    Ok(())
}

fn validate_server_hello(
    hello: &HybridServerHello,
    policy: HybridPqPolicy,
) -> Result<(), HybridPqError> {
    if hello.version != HYBRID_PQ_VERSION {
        return Err(HybridPqError::UnsupportedVersion(hello.version));
    }
    if policy == HybridPqPolicy::RequireHybridPq
        && hello.selected_suite != CryptoSuiteId::X25519MlKem768Hybrid
    {
        return Err(HybridPqError::DowngradeDetected(
            hello.selected_suite.as_str().to_string(),
        ));
    }
    if hello.server_mlkem_ct.len() != MLKEM768_CT_LEN {
        return Err(HybridPqError::InvalidMlKemPayload(format!(
            "expected {}B ct, got {}B",
            MLKEM768_CT_LEN,
            hello.server_mlkem_ct.len()
        )));
    }
    Ok(())
}

fn x25519_ecdh(secret: &StaticSecret, peer_pub: &[u8; 32]) -> Result<[u8; 32], HybridPqError> {
    let shared = secret.diffie_hellman(&PublicKey::from(*peer_pub));
    let bytes = shared.to_bytes();
    if !shared.was_contributory() || bytes.iter().all(|&b| b == 0) {
        return Err(HybridPqError::InvalidX25519Key);
    }
    Ok(bytes)
}

fn derive_hybrid_keys(
    ss_x25519: &[u8; 32],
    ss_mlkem: &[u8; 32],
    transcript_hash: &[u8; 32],
    suite: &CryptoSuiteId,
) -> (HybridSessionKeys, [u8; 32], [u8; 32]) {
    let mut extract = blake3::Hasher::new_keyed(transcript_hash);
    extract.update(HYBRID_PQ_IKM_DOMAIN);
    extract.update(&suite.wire_id().to_be_bytes());
    extract.update(ss_x25519);
    extract.update(ss_mlkem);
    let mut prk = *extract.finalize().as_bytes();

    let expand = |label: &[u8]| -> [u8; 32] {
        let mut h = blake3::Hasher::new_keyed(&prk);
        h.update(label);
        h.update(transcript_hash);
        *h.finalize().as_bytes()
    };

    let client_to_server_key = expand(b"flx.hybrid_pq.v1:c2s_key");
    let server_to_client_key = expand(b"flx.hybrid_pq.v1:s2c_key");
    let exporter_secret = expand(b"flx.hybrid_pq.v1:exporter");
    let server_mac = expand(b"flx.hybrid_pq.v1:server_confirm");
    let client_mac = expand(b"flx.hybrid_pq.v1:client_confirm");
    let sid_full = expand(b"flx.hybrid_pq.v1:session_id");
    let mut session_id = [0u8; 16];
    session_id.copy_from_slice(&sid_full[..16]);
    prk.zeroize();

    (
        HybridSessionKeys {
            suite: suite.clone(),
            session_id,
            transcript_hash: *transcript_hash,
            client_to_server_key,
            server_to_client_key,
            exporter_secret,
        },
        server_mac,
        client_mac,
    )
}
