//! X25519 keypairs, `zeroize::Zeroize` key wrappers, BLAKE3 KDF, and ChaCha20-Poly1305 AEAD
//! helpers for `StreamRatchet`.

use std::fmt;

use flx_core::CryptoSuiteId;
use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroize;

use crate::ratchet_wire::{AEAD_TAG_LEN, RatchetError, RatchetHeader};

/// 32-byte secret key material automatically scrubbed via `zeroize::Zeroize` on drop.
#[derive(Clone)]
pub struct SecretKey32(pub(crate) [u8; 32]);

impl SecretKey32 {
    pub fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Explicitly scrub the underlying buffer with `zeroize::Zeroize` and confirm all-zero state.
    pub fn scrub(&mut self) -> bool {
        self.0.zeroize();
        self.0.iter().all(|&b| b == 0)
    }
}

impl fmt::Debug for SecretKey32 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretKey32([REDACTED])")
    }
}

impl Drop for SecretKey32 {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

/// X25519 DH keypair whose private scalar is zeroized on drop (`x25519-dalek` `zeroize`).
pub struct RatchetKeyPair {
    secret: StaticSecret,
    public: [u8; 32],
}

impl fmt::Debug for RatchetKeyPair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RatchetKeyPair")
            .field("public_prefix", &&self.public[..4])
            .finish_non_exhaustive()
    }
}

impl RatchetKeyPair {
    pub fn generate() -> Result<Self, RatchetError> {
        let mut raw = [0u8; 32];
        getrandom::fill(&mut raw).map_err(|_| RatchetError::RngFailure)?;
        let secret = StaticSecret::from(raw);
        raw.zeroize();
        let public = PublicKey::from(&secret).to_bytes();
        Ok(Self { secret, public })
    }

    pub fn from_secret_bytes(mut raw: [u8; 32]) -> Self {
        let secret = StaticSecret::from(raw);
        raw.zeroize();
        let public = PublicKey::from(&secret).to_bytes();
        Self { secret, public }
    }

    pub fn public_bytes(&self) -> [u8; 32] {
        self.public
    }

    /// Immediately zeroize the underlying X25519 private scalar and cached public bytes.
    pub fn scrub(&mut self) {
        self.secret.zeroize();
        self.public.zeroize();
    }

    pub fn diffie_hellman(&self, peer_pub: &[u8; 32]) -> Result<SecretKey32, RatchetError> {
        let shared = self.secret.diffie_hellman(&PublicKey::from(*peer_pub));
        let bytes = shared.to_bytes();
        if !shared.was_contributory() || bytes.iter().all(|&b| b == 0) {
            return Err(RatchetError::LowOrderPoint);
        }
        Ok(SecretKey32::new(bytes))
    }
}

/// Validate that `suite` is supported by `StreamRatchet` (classical default or PQ-hybrid evolution slot).
pub fn validate_ratchet_suite(suite: &CryptoSuiteId) -> Result<(), RatchetError> {
    match suite {
        CryptoSuiteId::X25519ChaCha20Blake3 | CryptoSuiteId::X25519MlKem1024Hybrid => Ok(()),
        other => Err(RatchetError::UnsupportedSuite(other.as_str().to_string())),
    }
}

pub fn kdf_initial_directional(
    label: &str,
    shared_secret: &[u8; 32],
    suite: &CryptoSuiteId,
    pq_secret: Option<&SecretKey32>,
) -> (SecretKey32, SecretKey32) {
    let mut material = Vec::with_capacity(66);
    material.extend_from_slice(shared_secret);
    material.extend_from_slice(&suite.wire_id().to_be_bytes());
    if let Some(pq) = pq_secret {
        material.extend_from_slice(pq.as_bytes());
    }
    let root_bytes = blake3::derive_key(label, &material);
    let chain_bytes = blake3::keyed_hash(&root_bytes, b"flx-ratchet-v1-init-chain");
    material.zeroize();
    (
        SecretKey32::new(root_bytes),
        SecretKey32::new(*chain_bytes.as_bytes()),
    )
}

pub fn kdf_dh_step(
    root_key: &SecretKey32,
    dh_shared: &SecretKey32,
    pq_secret: Option<&SecretKey32>,
    suite: &CryptoSuiteId,
    epoch: u32,
) -> (SecretKey32, SecretKey32) {
    let mut input = Vec::with_capacity(70);
    input.extend_from_slice(dh_shared.as_bytes());
    input.extend_from_slice(&suite.wire_id().to_be_bytes());
    input.extend_from_slice(&epoch.to_be_bytes());
    if let Some(pq) = pq_secret {
        input.extend_from_slice(pq.as_bytes());
    }
    let mut h_root = blake3::Hasher::new_keyed(root_key.as_bytes());
    h_root.update(b"flx-ratchet-v1-dh-root");
    h_root.update(&input);
    let new_root = *h_root.finalize().as_bytes();

    let mut h_chain = blake3::Hasher::new_keyed(&new_root);
    h_chain.update(b"flx-ratchet-v1-dh-chain");
    h_chain.update(&input);
    let new_chain = *h_chain.finalize().as_bytes();

    input.zeroize();
    (SecretKey32::new(new_root), SecretKey32::new(new_chain))
}

pub fn kdf_symmetric_step(
    chain_key: &SecretKey32,
    epoch: u32,
    chain_index: u32,
    suite: &CryptoSuiteId,
) -> (SecretKey32, SecretKey32) {
    let mut ctx = [0u8; 10];
    ctx[0..4].copy_from_slice(&epoch.to_be_bytes());
    ctx[4..8].copy_from_slice(&chain_index.to_be_bytes());
    ctx[8..10].copy_from_slice(&suite.wire_id().to_be_bytes());

    let mut h_next = blake3::Hasher::new_keyed(chain_key.as_bytes());
    h_next.update(b"flx-ratchet-v1-chain-next");
    h_next.update(&ctx);
    let next_chain = *h_next.finalize().as_bytes();

    let mut h_msg = blake3::Hasher::new_keyed(chain_key.as_bytes());
    h_msg.update(b"flx-ratchet-v1-frame-key");
    h_msg.update(&ctx);
    let frame_key = *h_msg.finalize().as_bytes();

    (SecretKey32::new(next_chain), SecretKey32::new(frame_key))
}

pub fn seal_aead_frame(
    frame_key: &SecretKey32,
    header: &RatchetHeader,
    plaintext: &[u8],
) -> Result<Vec<u8>, RatchetError> {
    let unbound = UnboundKey::new(&CHACHA20_POLY1305, frame_key.as_bytes())
        .map_err(|_| RatchetError::AuthFailed)?;
    let key = LessSafeKey::new(unbound);
    let aad_bytes = header.to_bytes();
    let mut buf = Vec::with_capacity(plaintext.len() + AEAD_TAG_LEN);
    buf.extend_from_slice(plaintext);
    key.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(header.nonce),
        Aad::from(&aad_bytes),
        &mut buf,
    )
    .map_err(|_| RatchetError::AuthFailed)?;
    Ok(buf)
}

pub fn open_aead_frame(
    frame_key: &SecretKey32,
    header: &RatchetHeader,
    ciphertext: &[u8],
) -> Result<Vec<u8>, RatchetError> {
    let unbound = UnboundKey::new(&CHACHA20_POLY1305, frame_key.as_bytes())
        .map_err(|_| RatchetError::AuthFailed)?;
    let key = LessSafeKey::new(unbound);
    let aad_bytes = header.to_bytes();
    let mut buf = ciphertext.to_vec();
    let plain = key
        .open_in_place(
            Nonce::assume_unique_for_key(header.nonce),
            Aad::from(&aad_bytes),
            &mut buf,
        )
        .map_err(|_| RatchetError::AuthFailed)?;
    let len = plain.len();
    buf.truncate(len);
    Ok(buf)
}

/// Verified decryption outcome staged for atomic commit into `StreamRatchet`.
#[derive(Debug)]
pub struct OpenedCandidateChain {
    pub plaintext: Vec<u8>,
    pub new_root: Option<SecretKey32>,
    pub final_chain: SecretKey32,
    pub staged_skipped: Vec<((u32, u32), SecretKey32)>,
}

/// Derive candidate chain progression and authenticate `ciphertext` without mutating permanent
/// session state on error (all temporary keys are immediately scrubbed on failure).
pub fn open_with_candidate_chain(
    mut start_chain: SecretKey32,
    cand_root: Option<SecretKey32>,
    header: &RatchetHeader,
    ciphertext: &[u8],
    start_idx: u32,
    suite: &CryptoSuiteId,
    max_skip: usize,
) -> Result<OpenedCandidateChain, RatchetError> {
    let Some(gap) = header.chain_index.checked_sub(start_idx) else {
        if let Some(mut r) = cand_root {
            let _ = r.scrub();
        }
        let _ = start_chain.scrub();
        return Err(RatchetError::ReplayDetected { seq: header.seq });
    };
    if gap as usize > max_skip {
        if let Some(mut r) = cand_root {
            let _ = r.scrub();
        }
        let _ = start_chain.scrub();
        return Err(RatchetError::SkipLimitExceeded(gap));
    }
    let mut work = start_chain;
    let mut staged = Vec::with_capacity(gap as usize);
    for idx in start_idx..header.chain_index {
        let (nc, fk) = kdf_symmetric_step(&work, header.epoch, idx, suite);
        let _ = work.scrub();
        work = nc;
        staged.push(((header.epoch, idx), fk));
    }
    let (mut final_chain, mut frame_key) =
        kdf_symmetric_step(&work, header.epoch, header.chain_index, suite);
    let _ = work.scrub();

    let plain_res = open_aead_frame(&frame_key, header, ciphertext);
    let _ = frame_key.scrub();
    match plain_res {
        Ok(plaintext) => Ok(OpenedCandidateChain {
            plaintext,
            new_root: cand_root,
            final_chain,
            staged_skipped: staged,
        }),
        Err(err) => {
            if let Some(mut r) = cand_root {
                let _ = r.scrub();
            }
            let _ = final_chain.scrub();
            for (_, mut sk) in staged {
                let _ = sk.scrub();
            }
            Err(err)
        }
    }
}

/// Derive directional initial `(send_root, send_chain, recv_root, recv_chain)` keys and scrub input.
pub fn derive_session_roots(
    is_initiator: bool,
    shared_secret: [u8; 32],
    suite: &CryptoSuiteId,
    pq_hybrid_secret: Option<[u8; 32]>,
) -> Result<(SecretKey32, SecretKey32, SecretKey32, SecretKey32), RatchetError> {
    validate_ratchet_suite(suite)?;
    let pq = pq_hybrid_secret.map(SecretKey32::new);
    let (i2r_root, i2r_chain) = kdf_initial_directional(
        "flx-ratchet-v1-initiator-to-responder",
        &shared_secret,
        suite,
        pq.as_ref(),
    );
    let (r2i_root, r2i_chain) = kdf_initial_directional(
        "flx-ratchet-v1-responder-to-initiator",
        &shared_secret,
        suite,
        pq.as_ref(),
    );
    let mut shared_guard = SecretKey32::new(shared_secret);
    let _ = shared_guard.scrub();
    Ok(if is_initiator {
        (i2r_root, i2r_chain, r2i_root, r2i_chain)
    } else {
        (r2i_root, r2i_chain, i2r_root, i2r_chain)
    })
}

/// Derive candidate `(new_root, new_chain)` for an incoming DH epoch step without mutating state.
pub fn derive_recv_dh_step(
    local_dh_history: &std::collections::VecDeque<(u32, RatchetKeyPair)>,
    recv_root: &SecretKey32,
    pending_pq_secret: Option<&SecretKey32>,
    suite: &CryptoSuiteId,
    h: &RatchetHeader,
) -> Result<(Option<SecretKey32>, SecretKey32, u32), RatchetError> {
    let (_, local_kp) = local_dh_history
        .iter()
        .find(|(id, _)| *id == h.target_dh_id)
        .ok_or(RatchetError::UnknownDhKeyId(h.target_dh_id))?;
    let mut dh_shared = local_kp.diffie_hellman(&h.sender_dh_pub)?;
    let (nr, nc) = kdf_dh_step(recv_root, &dh_shared, pending_pq_secret, suite, h.epoch);
    let _ = dh_shared.scrub();
    Ok((Some(nr), nc, 0))
}
