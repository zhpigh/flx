//! L3 FLX-100 Continuous Double Ratchet (PFS + PCS) with BLAKE3 KDF, X25519 DH stepping,
//! ChaCha20-Poly1305 per-frame AEAD, `zeroize::Zeroize` key erasure, 64-frame anti-replay,
//! fail-closed 96-bit nonce overflow protection, and `X25519MlKem1024Hybrid` evolution slot.

use std::collections::{BTreeMap, VecDeque};

use flx_core::CryptoSuiteId;

pub use crate::ratchet_kdf::{RatchetKeyPair, SecretKey32};
use crate::ratchet_kdf::{
    derive_session_roots, kdf_dh_step, kdf_symmetric_step, open_aead_frame,
    open_with_candidate_chain, seal_aead_frame,
};
use crate::ratchet_wire::map_replay_err;
pub use crate::ratchet_wire::{
    AEAD_TAG_LEN, DEFAULT_REKEY_INTERVAL_FRAMES, MAX_RATCHET_PAYLOAD_BYTES, NonceCounter96,
    RATCHET_HEADER_LEN, RATCHET_VERSION, RatchetConfig, RatchetError, RatchetFrame, RatchetHeader,
    RatchetStats,
};
use crate::replay::ReplayWindow;

pub const MAX_SKIPPED_FRAME_KEYS: usize = 64;
pub const MAX_LOCAL_DH_HISTORY: usize = 4;

/// Pure-Rust continuous Double Ratchet session state machine.
#[derive(Debug)]
pub struct StreamRatchet {
    suite: CryptoSuiteId,
    rekey_interval_frames: u32,
    send_root: SecretKey32,
    recv_root: SecretKey32,
    send_chain: SecretKey32,
    recv_chain: SecretKey32,
    local_dh_history: VecDeque<(u32, RatchetKeyPair)>,
    current_local_dh_id: u32,
    remote_dh_pub: [u8; 32],
    remote_dh_id: u32,
    send_epoch: u32,
    recv_epoch: u32,
    send_chain_index: u32,
    recv_chain_index: u32,
    send_seq: u64,
    send_nonce: NonceCounter96,
    force_dh_step: bool,
    pending_pq_secret: Option<SecretKey32>,
    recv_replay: ReplayWindow,
    skipped_keys: BTreeMap<(u32, u32), SecretKey32>,
    skipped_order: VecDeque<(u32, u32)>,
    frames_sent: u64,
    frames_received: u64,
    dh_rekeys_sent: u64,
    dh_rekeys_received: u64,
    zeroized_keys: u64,
    poisoned: bool,
}

impl StreamRatchet {
    pub fn init_initiator(
        shared_secret: [u8; 32],
        local_dh: RatchetKeyPair,
        remote_dh_pub: [u8; 32],
        config: RatchetConfig,
        pq_hybrid_secret: Option<[u8; 32]>,
    ) -> Result<Self, RatchetError> {
        Self::init_internal(
            true,
            shared_secret,
            local_dh,
            remote_dh_pub,
            config,
            pq_hybrid_secret,
        )
    }

    pub fn init_responder(
        shared_secret: [u8; 32],
        local_dh: RatchetKeyPair,
        remote_dh_pub: [u8; 32],
        config: RatchetConfig,
        pq_hybrid_secret: Option<[u8; 32]>,
    ) -> Result<Self, RatchetError> {
        Self::init_internal(
            false,
            shared_secret,
            local_dh,
            remote_dh_pub,
            config,
            pq_hybrid_secret,
        )
    }

    fn init_internal(
        is_initiator: bool,
        shared_secret: [u8; 32],
        local_dh: RatchetKeyPair,
        remote_dh_pub: [u8; 32],
        config: RatchetConfig,
        pq_hybrid_secret: Option<[u8; 32]>,
    ) -> Result<Self, RatchetError> {
        let (send_root, send_chain, recv_root, recv_chain) =
            derive_session_roots(is_initiator, shared_secret, &config.suite, pq_hybrid_secret)?;
        let mut local_dh_history = VecDeque::with_capacity(MAX_LOCAL_DH_HISTORY);
        local_dh_history.push_back((0, local_dh));

        Ok(Self {
            suite: config.suite,
            rekey_interval_frames: config.rekey_interval_frames.max(1),
            send_root,
            recv_root,
            send_chain,
            recv_chain,
            local_dh_history,
            current_local_dh_id: 0,
            remote_dh_pub,
            remote_dh_id: 0,
            send_epoch: 0,
            recv_epoch: 0,
            send_chain_index: 0,
            recv_chain_index: 0,
            send_seq: 0,
            send_nonce: NonceCounter96::new(config.initial_send_nonce),
            force_dh_step: false,
            pending_pq_secret: None,
            recv_replay: ReplayWindow::new(),
            skipped_keys: BTreeMap::new(),
            skipped_order: VecDeque::new(),
            frames_sent: 0,
            frames_received: 0,
            dh_rekeys_sent: 0,
            dh_rekeys_received: 0,
            zeroized_keys: 1,
            poisoned: false,
        })
    }

    pub fn trigger_dh_ratchet(&mut self) {
        self.force_dh_step = true;
    }

    /// Inject a post-quantum ML-KEM-1024 shared secret to mix into the next DH ratchet step.
    pub fn stage_pq_hybrid_secret(&mut self, secret: [u8; 32]) {
        if let Some(mut prev) = self.pending_pq_secret.take() {
            self.scrub_and_count(&mut prev);
        }
        self.pending_pq_secret = Some(SecretKey32::new(secret));
    }

    pub fn stats(&self) -> RatchetStats {
        RatchetStats {
            suite: self.suite.clone(),
            send_epoch: self.send_epoch,
            recv_epoch: self.recv_epoch,
            frames_sent: self.frames_sent,
            frames_received: self.frames_received,
            dh_rekeys_sent: self.dh_rekeys_sent,
            dh_rekeys_received: self.dh_rekeys_received,
            zeroized_keys: self.zeroized_keys,
            skipped_keys_cached: self.skipped_keys.len(),
            poisoned: self.poisoned,
        }
    }

    fn scrub_and_count(&mut self, key: &mut SecretKey32) {
        if key.scrub() {
            self.zeroized_keys += 1;
        }
    }

    fn poison_session(&mut self) {
        self.poisoned = true;
        for key in [
            &mut self.send_root,
            &mut self.recv_root,
            &mut self.send_chain,
            &mut self.recv_chain,
        ] {
            if key.scrub() {
                self.zeroized_keys += 1;
            }
        }
        if let Some(mut pq) = self.pending_pq_secret.take() {
            self.scrub_and_count(&mut pq);
        }
        for (_, mut sk) in std::mem::take(&mut self.skipped_keys) {
            self.scrub_and_count(&mut sk);
        }
        self.skipped_order.clear();
    }

    fn perform_send_dh_step(&mut self) -> Result<(), RatchetError> {
        let next_epoch = self
            .send_epoch
            .checked_add(1)
            .ok_or(RatchetError::NonceExhausted)?;
        let next_dh_id = self
            .current_local_dh_id
            .checked_add(1)
            .ok_or(RatchetError::NonceExhausted)?;
        let fresh_kp = RatchetKeyPair::generate()?;
        let mut dh_shared = fresh_kp.diffie_hellman(&self.remote_dh_pub)?;
        let mut pq = self.pending_pq_secret.take();
        let (new_root, new_chain) = kdf_dh_step(
            &self.send_root,
            &dh_shared,
            pq.as_ref(),
            &self.suite,
            next_epoch,
        );
        self.scrub_and_count(&mut dh_shared);
        if let Some(ref mut p) = pq {
            self.scrub_and_count(p);
        }
        let mut old_root = std::mem::replace(&mut self.send_root, new_root);
        let mut old_chain = std::mem::replace(&mut self.send_chain, new_chain);
        self.scrub_and_count(&mut old_root);
        self.scrub_and_count(&mut old_chain);
        if self.local_dh_history.len() >= MAX_LOCAL_DH_HISTORY {
            self.local_dh_history.pop_front();
            self.zeroized_keys += 1;
        }
        self.local_dh_history.push_back((next_dh_id, fresh_kp));
        self.current_local_dh_id = next_dh_id;
        self.send_epoch = next_epoch;
        self.send_chain_index = 0;
        self.force_dh_step = false;
        self.dh_rekeys_sent += 1;
        Ok(())
    }

    /// Encrypt one frame under a unique derived ChaCha20-Poly1305 frame key and 96-bit nonce.
    pub fn encrypt_frame(&mut self, plaintext: &[u8]) -> Result<RatchetFrame, RatchetError> {
        if self.poisoned {
            return Err(RatchetError::SessionPoisoned);
        }
        if plaintext.len() > MAX_RATCHET_PAYLOAD_BYTES {
            return Err(RatchetError::PayloadTooLarge(plaintext.len()));
        }
        let Some(next_seq) = self.send_seq.checked_add(1) else {
            self.poison_session();
            return Err(RatchetError::NonceExhausted);
        };
        let nonce = match self.send_nonce.next_nonce() {
            Ok(n) => n,
            Err(err) => {
                self.poison_session();
                return Err(err);
            }
        };
        if (self.force_dh_step || self.send_chain_index >= self.rekey_interval_frames)
            && let Err(err) = self.perform_send_dh_step()
        {
            if err == RatchetError::NonceExhausted {
                self.poison_session();
            }
            return Err(err);
        }

        let chain_idx = self.send_chain_index;
        let (next_chain, mut frame_key) =
            kdf_symmetric_step(&self.send_chain, self.send_epoch, chain_idx, &self.suite);
        let sender_dh_pub = self
            .local_dh_history
            .back()
            .map(|(_, kp)| kp.public_bytes())
            .unwrap_or([0u8; 32]);
        let header = RatchetHeader {
            version: RATCHET_VERSION,
            suite_wire_id: self.suite.wire_id(),
            epoch: self.send_epoch,
            chain_index: chain_idx,
            seq: next_seq,
            sender_dh_id: self.current_local_dh_id,
            target_dh_id: self.remote_dh_id,
            sender_dh_pub,
            nonce,
        };
        let ciphertext = seal_aead_frame(&frame_key, &header, plaintext);
        self.scrub_and_count(&mut frame_key);
        let ciphertext = ciphertext?;

        let mut old_chain = std::mem::replace(&mut self.send_chain, next_chain);
        self.scrub_and_count(&mut old_chain);
        self.send_seq = next_seq;
        self.send_chain_index = chain_idx.saturating_add(1);
        self.frames_sent += 1;
        Ok(RatchetFrame { header, ciphertext })
    }

    /// Authenticate and decrypt a `RatchetFrame`; mutates zero session state on auth failure.
    pub fn decrypt_frame(&mut self, frame: &RatchetFrame) -> Result<Vec<u8>, RatchetError> {
        if self.poisoned {
            return Err(RatchetError::SessionPoisoned);
        }
        let h = &frame.header;
        if h.version != RATCHET_VERSION {
            return Err(RatchetError::MalformedFrame);
        }
        if h.suite_wire_id != self.suite.wire_id() {
            return Err(RatchetError::UnsupportedSuite(format!(
                "0x{:04x}",
                h.suite_wire_id
            )));
        }
        self.recv_replay.check(h.seq).map_err(map_replay_err)?;

        if let Some(skipped_key) = self.skipped_keys.get(&(h.epoch, h.chain_index)) {
            let plain = open_aead_frame(skipped_key, h, &frame.ciphertext)?;
            if let Some(mut used) = self.skipped_keys.remove(&(h.epoch, h.chain_index)) {
                self.scrub_and_count(&mut used);
            }
            self.recv_replay.commit(h.seq);
            self.frames_received += 1;
            return Ok(plain);
        }
        if h.epoch < self.recv_epoch {
            return Err(RatchetError::OutOfWindow {
                seq: h.seq,
                floor: self.recv_replay.max_seq().saturating_sub(63),
            });
        }
        if h.epoch > self.recv_epoch.saturating_add(1) {
            return Err(RatchetError::EpochGap {
                got: h.epoch,
                expected: self.recv_epoch,
            });
        }

        let (cand_root, start_chain, start_idx) = if h.epoch == self.recv_epoch + 1 {
            let (_, local_kp) = self
                .local_dh_history
                .iter()
                .find(|(id, _)| *id == h.target_dh_id)
                .ok_or(RatchetError::UnknownDhKeyId(h.target_dh_id))?;
            let mut dh_shared = local_kp.diffie_hellman(&h.sender_dh_pub)?;
            let (nr, nc) = kdf_dh_step(
                &self.recv_root,
                &dh_shared,
                self.pending_pq_secret.as_ref(),
                &self.suite,
                h.epoch,
            );
            let _ = dh_shared.scrub();
            (Some(nr), nc, 0u32)
        } else {
            if h.chain_index < self.recv_chain_index {
                return Err(RatchetError::ReplayDetected { seq: h.seq });
            }
            (None, self.recv_chain.clone(), self.recv_chain_index)
        };

        let opened = open_with_candidate_chain(
            start_chain,
            cand_root,
            h,
            &frame.ciphertext,
            start_idx,
            &self.suite,
            MAX_SKIPPED_FRAME_KEYS,
        )?;
        self.zeroized_keys += 1;
        if let Some(new_root) = opened.new_root {
            let mut old_root = std::mem::replace(&mut self.recv_root, new_root);
            self.scrub_and_count(&mut old_root);
            if let Some(mut pq) = self.pending_pq_secret.take() {
                self.scrub_and_count(&mut pq);
            }
            self.recv_epoch = h.epoch;
            self.remote_dh_pub = h.sender_dh_pub;
            self.remote_dh_id = h.sender_dh_id;
            self.dh_rekeys_received += 1;
        }
        let mut old_chain = std::mem::replace(&mut self.recv_chain, opened.final_chain);
        self.scrub_and_count(&mut old_chain);
        self.recv_chain_index = h.chain_index.saturating_add(1);
        for (k, sk) in opened.staged_skipped {
            self.cache_skipped_key(k, sk);
        }
        self.recv_replay.commit(h.seq);
        self.frames_received += 1;
        Ok(opened.plaintext)
    }

    fn cache_skipped_key(&mut self, key: (u32, u32), val: SecretKey32) {
        if self.skipped_keys.len() >= MAX_SKIPPED_FRAME_KEYS
            && let Some(oldest) = self.skipped_order.pop_front()
            && let Some(mut evicted) = self.skipped_keys.remove(&oldest)
        {
            self.scrub_and_count(&mut evicted);
        }
        self.skipped_keys.insert(key, val);
        self.skipped_order.push_back(key);
    }
}
