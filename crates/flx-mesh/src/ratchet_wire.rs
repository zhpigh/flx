//! Wire frame format, error taxonomy, and fail-closed 96-bit nonce counter for `StreamRatchet`.

use flx_core::VecMap;
use std::collections::VecDeque;

use flx_core::CryptoSuiteId;
use serde::Serialize;
use thiserror::Error;

use crate::ratchet_kdf::SecretKey32;
use crate::replay::ReplayError;

pub const RATCHET_VERSION: u8 = 1;
pub const DEFAULT_REKEY_INTERVAL_FRAMES: u32 = 256;
/// Wire size of `RatchetHeader`: 1 + 2 + 4 + 4 + 8 + 4 + 4 + 32 + 12 = 71 bytes.
pub const RATCHET_HEADER_LEN: usize = 71;
pub const MAX_RATCHET_PAYLOAD_BYTES: usize = 64 * 1024;
pub const AEAD_TAG_LEN: usize = 16;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum RatchetError {
    #[error("CSPRNG failure while generating ratchet key material")]
    RngFailure,
    #[error("ratchet session is poisoned (fail-closed)")]
    SessionPoisoned,
    #[error("96-bit AEAD nonce counter exhausted (fail-closed)")]
    NonceExhausted,
    #[error("unsupported or mismatched crypto suite: {0}")]
    UnsupportedSuite(String),
    #[error("invalid X25519 contributory shared secret (all-zero point)")]
    LowOrderPoint,
    #[error("AEAD authentication failed")]
    AuthFailed,
    #[error("replay detected for frame sequence {seq}")]
    ReplayDetected { seq: u64 },
    #[error("frame sequence {seq} is outside 64-frame sliding window (floor {floor})")]
    OutOfWindow { seq: u64, floor: u64 },
    #[error("invalid sequence number 0")]
    ZeroSequence,
    #[error("epoch jump too large: got {got}, expected {expected} (next: {:?})", expected.checked_add(1))]
    EpochGap { got: u32, expected: u32 },
    #[error("unknown local DH key id {0}")]
    UnknownDhKeyId(u32),
    #[error("skipped frame count exceeds bound ({0})")]
    SkipLimitExceeded(u32),
    #[error("payload exceeds maximum ratchet frame size ({0} bytes)")]
    PayloadTooLarge(usize),
    #[error("malformed ratchet frame wire encoding")]
    MalformedFrame,
}

/// Fail-closed 96-bit AEAD nonce counter (Wave 12A redline: never wraps around).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NonceCounter96 {
    bytes: [u8; 12],
    exhausted: bool,
}

impl Default for NonceCounter96 {
    fn default() -> Self {
        Self::new([0u8; 12])
    }
}

impl NonceCounter96 {
    pub const fn new(initial: [u8; 12]) -> Self {
        Self {
            bytes: initial,
            exhausted: is_all_ff(&initial),
        }
    }

    pub const fn current(&self) -> [u8; 12] {
        self.bytes
    }

    pub const fn is_exhausted(&self) -> bool {
        self.exhausted
    }

    /// Emit the next unique 96-bit nonce and advance by 1; fails closed before `[0xFF; 12]`.
    pub fn next_nonce(&mut self) -> Result<[u8; 12], RatchetError> {
        if self.exhausted || is_all_ff(&self.bytes) {
            self.exhausted = true;
            return Err(RatchetError::NonceExhausted);
        }
        let emitted = self.bytes;
        let mut carry = 1u16;
        for b in &mut self.bytes {
            let sum = (*b as u16) + carry;
            *b = (sum & 0xFF) as u8;
            carry = sum >> 8;
            if carry == 0 {
                break;
            }
        }
        if carry != 0 || is_all_ff(&self.bytes) {
            self.exhausted = true;
        }
        Ok(emitted)
    }
}

const fn is_all_ff(b: &[u8; 12]) -> bool {
    b[0] == 0xFF
        && b[1] == 0xFF
        && b[2] == 0xFF
        && b[3] == 0xFF
        && b[4] == 0xFF
        && b[5] == 0xFF
        && b[6] == 0xFF
        && b[7] == 0xFF
        && b[8] == 0xFF
        && b[9] == 0xFF
        && b[10] == 0xFF
        && b[11] == 0xFF
}

/// Authenticated Double Ratchet frame header (bound verbatim into ChaCha20-Poly1305 AAD).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RatchetHeader {
    pub version: u8,
    pub suite_wire_id: u16,
    pub epoch: u32,
    pub chain_index: u32,
    pub seq: u64,
    pub sender_dh_id: u32,
    pub target_dh_id: u32,
    pub sender_dh_pub: [u8; 32],
    pub nonce: [u8; 12],
}

impl RatchetHeader {
    pub fn suite(&self) -> Option<CryptoSuiteId> {
        CryptoSuiteId::from_wire_id(self.suite_wire_id)
    }

    pub fn to_bytes(&self) -> [u8; RATCHET_HEADER_LEN] {
        let mut out = [0u8; RATCHET_HEADER_LEN];
        out[0] = self.version;
        out[1..3].copy_from_slice(&self.suite_wire_id.to_be_bytes());
        out[3..7].copy_from_slice(&self.epoch.to_be_bytes());
        out[7..11].copy_from_slice(&self.chain_index.to_be_bytes());
        out[11..19].copy_from_slice(&self.seq.to_be_bytes());
        out[19..23].copy_from_slice(&self.sender_dh_id.to_be_bytes());
        out[23..27].copy_from_slice(&self.target_dh_id.to_be_bytes());
        out[27..59].copy_from_slice(&self.sender_dh_pub);
        out[59..71].copy_from_slice(&self.nonce);
        out
    }

    pub fn from_bytes(raw: &[u8]) -> Result<Self, RatchetError> {
        if raw.len() < RATCHET_HEADER_LEN || raw[0] != RATCHET_VERSION {
            return Err(RatchetError::MalformedFrame);
        }
        let mut sender_dh_pub = [0u8; 32];
        sender_dh_pub.copy_from_slice(&raw[27..59]);
        let mut nonce = [0u8; 12];
        nonce.copy_from_slice(&raw[59..71]);
        Ok(Self {
            version: raw[0],
            suite_wire_id: u16::from_be_bytes([raw[1], raw[2]]),
            epoch: u32::from_be_bytes([raw[3], raw[4], raw[5], raw[6]]),
            chain_index: u32::from_be_bytes([raw[7], raw[8], raw[9], raw[10]]),
            seq: u64::from_be_bytes([
                raw[11], raw[12], raw[13], raw[14], raw[15], raw[16], raw[17], raw[18],
            ]),
            sender_dh_id: u32::from_be_bytes([raw[19], raw[20], raw[21], raw[22]]),
            target_dh_id: u32::from_be_bytes([raw[23], raw[24], raw[25], raw[26]]),
            sender_dh_pub,
            nonce,
        })
    }
}

/// Complete encrypted Double Ratchet frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RatchetFrame {
    pub header: RatchetHeader,
    pub ciphertext: Vec<u8>,
}

impl RatchetFrame {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(RATCHET_HEADER_LEN + self.ciphertext.len());
        out.extend_from_slice(&self.header.to_bytes());
        out.extend_from_slice(&self.ciphertext);
        out
    }

    pub fn from_bytes(raw: &[u8]) -> Result<Self, RatchetError> {
        if raw.len() < RATCHET_HEADER_LEN + AEAD_TAG_LEN {
            return Err(RatchetError::MalformedFrame);
        }
        let ct_len = raw.len() - RATCHET_HEADER_LEN;
        if ct_len > MAX_RATCHET_PAYLOAD_BYTES + AEAD_TAG_LEN {
            return Err(RatchetError::PayloadTooLarge(ct_len));
        }
        let header = RatchetHeader::from_bytes(&raw[..RATCHET_HEADER_LEN])?;
        Ok(Self {
            header,
            ciphertext: raw[RATCHET_HEADER_LEN..].to_vec(),
        })
    }
}

/// Configuration for `StreamRatchet`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RatchetConfig {
    pub suite: CryptoSuiteId,
    pub rekey_interval_frames: u32,
    pub initial_send_nonce: [u8; 12],
    pub initial_epoch: u32,
}

impl Default for RatchetConfig {
    fn default() -> Self {
        Self {
            suite: CryptoSuiteId::X25519ChaCha20Blake3,
            rekey_interval_frames: DEFAULT_REKEY_INTERVAL_FRAMES,
            initial_send_nonce: [0u8; 12],
            initial_epoch: 0,
        }
    }
}

/// Read-only operational snapshot of `StreamRatchet` (RSI #06 Serialize-only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RatchetStats {
    pub suite: CryptoSuiteId,
    pub send_epoch: u32,
    pub recv_epoch: u32,
    pub frames_sent: u64,
    pub frames_received: u64,
    pub dh_rekeys_sent: u64,
    pub dh_rekeys_received: u64,
    pub zeroized_keys: u64,
    pub skipped_keys_cached: usize,
    pub poisoned: bool,
}

pub(crate) fn map_replay_err(err: ReplayError) -> RatchetError {
    match err {
        ReplayError::ZeroSequence => RatchetError::ZeroSequence,
        ReplayError::ReplayDetected { seq } => RatchetError::ReplayDetected { seq },
        ReplayError::OutOfWindow { seq, floor } => RatchetError::OutOfWindow { seq, floor },
    }
}

/// Bounded FIFO cache of skipped out-of-order frame keys maintaining the strict invariant
/// `keys.len() == order.len() <= max_entries`, scrubbing every consumed/evicted key via `Zeroize`.
#[derive(Debug)]
pub struct SkippedKeyCache {
    max_entries: usize,
    keys: VecMap<(u32, u32), SecretKey32>,
    order: VecDeque<(u32, u32)>,
}

impl SkippedKeyCache {
    pub fn new(max_entries: usize) -> Self {
        Self {
            max_entries: max_entries.max(1),
            keys: VecMap::new(),
            order: VecDeque::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    pub fn order_len(&self) -> usize {
        self.order.len()
    }

    pub fn get(&self, key: &(u32, u32)) -> Option<&SecretKey32> {
        self.keys.get(key)
    }

    /// Consume and zeroize a skipped key while synchronizing `order`. Returns scrub count.
    pub fn take_and_scrub(&mut self, key: &(u32, u32)) -> u64 {
        let mut scrubbed = 0u64;
        if let Some(mut used) = self.keys.remove(key)
            && used.scrub()
        {
            scrubbed += 1;
        }
        self.order.retain(|k| k != key);
        scrubbed
    }

    /// Insert a skipped key while strictly bounding both `keys` and `order` <= `max_entries`.
    pub fn insert_bounded(&mut self, key: (u32, u32), val: SecretKey32) -> u64 {
        let mut scrubbed = 0u64;
        if let Some(mut prev) = self.keys.remove(&key)
            && prev.scrub()
        {
            scrubbed += 1;
        }
        self.order.retain(|k| k != &key);
        while self.keys.len() >= self.max_entries || self.order.len() >= self.max_entries {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(mut evicted) = self.keys.remove(&oldest)
                && evicted.scrub()
            {
                scrubbed += 1;
            }
        }
        self.keys.insert(key, val);
        self.order.push_back(key);
        scrubbed
    }

    /// Immediately zeroize and clear every cached skipped key. Returns scrub count.
    pub fn scrub_all(&mut self) -> u64 {
        let mut scrubbed = 0u64;
        for (_, mut sk) in std::mem::take(&mut self.keys) {
            if sk.scrub() {
                scrubbed += 1;
            }
        }
        self.order.clear();
        scrubbed
    }
}
