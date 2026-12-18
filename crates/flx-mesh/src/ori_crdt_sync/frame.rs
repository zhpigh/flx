//! Zero-relay-plaintext E2EE frame sealing, BLAKE3 MAC, monotonic epoch anti-replay,
//! and `owner_actor` tenant isolation for `ori` CRDT synchronization.

use std::fmt;

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, Zeroizing};

use crate::replay::ReplayWindow;

use super::{MAX_ORI_SYNC_FRAME_BYTES, OriCrdtDelta, OriSyncError};

/// Authoritative schema identifier for `ori` CRDT sync wire frames.
pub const ORI_SYNC_SCHEMA_V1: &str = "ori.crdt.sync.v1";

/// Domain prefix for AEAD associated data binding.
pub const ORI_FRAME_DOMAIN_PREFIX: &str = "ori.crdt.sync.v1:frame:";

/// Domain prefix for BLAKE3 keyed frame MAC.
pub const ORI_MAC_DOMAIN_PREFIX: &str = "ori.crdt.sync.v1:mac:";

/// Domain prefix for pseudonymized `owner_actor` routing tag.
const ORI_OWNER_TAG_CONTEXT: &str = "ori.crdt.sync.v1:owner_tag";

/// Zeroize-on-drop 32-byte master key for an `ori` sync tenant.
#[derive(Clone)]
pub struct OriSyncKey {
    aead_key: [u8; 32],
    mac_key: [u8; 32],
}

impl OriSyncKey {
    /// Derive independent AEAD and BLAKE3 MAC subkeys from a 32-byte master secret.
    pub fn from_master_secret(master: &[u8; 32]) -> Self {
        let aead_key = blake3::derive_key("ori.crdt.sync.v1:aead_subkey", master);
        let mac_key = blake3::derive_key("ori.crdt.sync.v1:mac_subkey", master);
        Self { aead_key, mac_key }
    }

    pub fn generate() -> Result<Self, OriSyncError> {
        let mut master = [0u8; 32];
        getrandom::fill(&mut master).map_err(|_| OriSyncError::RngFailure)?;
        let key = Self::from_master_secret(&master);
        master.zeroize();
        Ok(key)
    }

    /// Explicitly scrub subkeys from memory and verify all-zero state.
    pub fn scrub(&mut self) -> bool {
        self.aead_key.zeroize();
        self.mac_key.zeroize();
        self.aead_key.iter().all(|&b| b == 0) && self.mac_key.iter().all(|&b| b == 0)
    }
}

impl fmt::Debug for OriSyncKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OriSyncKey([REDACTED])")
    }
}

impl Drop for OriSyncKey {
    fn drop(&mut self) {
        self.aead_key.zeroize();
        self.mac_key.zeroize();
    }
}

/// Derive a deterministic 32-byte pseudonymized routing tag from `owner_actor` for v1 wire parity.
/// Note: unkeyed derivation provides relay routing pseudonymity only (not offline-dictionary secrecy);
/// callers with shared tenant keys should use `derive_keyed_owner_tag` when secrecy is required.
pub fn derive_owner_tag(owner_actor: &str) -> [u8; 32] {
    blake3::derive_key(ORI_OWNER_TAG_CONTEXT, owner_actor.as_bytes())
}

/// Derive a keyed 32-byte routing tag resistant to offline dictionary recovery by untrusted relays.
pub fn derive_keyed_owner_tag(key: &OriSyncKey, owner_actor: &str) -> [u8; 32] {
    let mut h = blake3::Hasher::new_keyed(&key.mac_key);
    h.update(ORI_OWNER_TAG_CONTEXT.as_bytes());
    h.update(owner_actor.as_bytes());
    *h.finalize().as_bytes()
}

/// Zero-relay-plaintext wire frame carrying an E2EE CRDT delta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriSyncFrame {
    pub schema_version: String,
    pub epoch: u64,
    pub seq: u64,
    pub owner_tag: [u8; 32],
    pub nonce: [u8; 12],
    pub ciphertext: Vec<u8>,
    pub blake3_mac: [u8; 32],
}

impl OriSyncFrame {
    /// Seal a CRDT delta into a zero-plaintext wire frame using explicit deterministic nonce.
    pub fn seal_with_nonce(
        key: &OriSyncKey,
        owner_actor: &str,
        epoch: u64,
        seq: u64,
        nonce: [u8; 12],
        delta: &OriCrdtDelta,
    ) -> Result<Self, OriSyncError> {
        if delta.owner_actor != owner_actor {
            return Err(OriSyncError::CrossTenantViolation);
        }
        let plaintext = Zeroizing::new(
            flx_core::to_compact_json_vec(delta)
                .map_err(|e| OriSyncError::MalformedFrame(e.to_string()))?,
        );
        if plaintext.len() > MAX_ORI_SYNC_FRAME_BYTES {
            return Err(OriSyncError::PayloadTooLarge);
        }
        let owner_tag = derive_owner_tag(owner_actor);
        let aad = build_frame_aad(ORI_SYNC_SCHEMA_V1, epoch, seq, &owner_tag, owner_actor);

        let unbound = UnboundKey::new(&CHACHA20_POLY1305, &key.aead_key)
            .map_err(|_| OriSyncError::AeadEncryptionFailed)?;
        let aead = LessSafeKey::new(unbound);
        let mut ciphertext = Zeroizing::new(plaintext.to_vec());
        aead.seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(&aad),
            &mut *ciphertext,
        )
        .map_err(|_| OriSyncError::AeadEncryptionFailed)?;
        let ciphertext = std::mem::take(&mut *ciphertext);

        let blake3_mac = compute_frame_mac(
            &key.mac_key,
            &FrameMacInput {
                schema: ORI_SYNC_SCHEMA_V1,
                epoch,
                seq,
                owner_tag: &owner_tag,
                owner_actor,
                nonce: &nonce,
                ciphertext: &ciphertext,
            },
        );

        Ok(Self {
            schema_version: ORI_SYNC_SCHEMA_V1.to_string(),
            epoch,
            seq,
            owner_tag,
            nonce,
            ciphertext,
            blake3_mac,
        })
    }

    /// Seal a CRDT delta with a CSPRNG nonce.
    pub fn seal(
        key: &OriSyncKey,
        owner_actor: &str,
        epoch: u64,
        seq: u64,
        delta: &OriCrdtDelta,
    ) -> Result<Self, OriSyncError> {
        let mut nonce = [0u8; 12];
        getrandom::fill(&mut nonce).map_err(|_| OriSyncError::RngFailure)?;
        Self::seal_with_nonce(key, owner_actor, epoch, seq, nonce, delta)
    }

    /// Authenticate (`owner_tag` + BLAKE3 MAC) and decrypt frame for `expected_owner_actor`.
    pub fn open(
        &self,
        key: &OriSyncKey,
        expected_owner_actor: &str,
    ) -> Result<OriCrdtDelta, OriSyncError> {
        if self.schema_version != ORI_SYNC_SCHEMA_V1 {
            return Err(OriSyncError::UnsupportedSchema(self.schema_version.clone()));
        }
        if self.ciphertext.len() > MAX_ORI_SYNC_FRAME_BYTES + 16 {
            return Err(OriSyncError::PayloadTooLarge);
        }
        let expected_tag = derive_owner_tag(expected_owner_actor);
        if !ct_eq_32(&self.owner_tag, &expected_tag) {
            return Err(OriSyncError::CrossTenantViolation);
        }
        let expected_mac = compute_frame_mac(
            &key.mac_key,
            &FrameMacInput {
                schema: &self.schema_version,
                epoch: self.epoch,
                seq: self.seq,
                owner_tag: &self.owner_tag,
                owner_actor: expected_owner_actor,
                nonce: &self.nonce,
                ciphertext: &self.ciphertext,
            },
        );
        if !ct_eq_32(&self.blake3_mac, &expected_mac) {
            return Err(OriSyncError::MacVerificationFailed);
        }
        let aad = build_frame_aad(
            &self.schema_version,
            self.epoch,
            self.seq,
            &self.owner_tag,
            expected_owner_actor,
        );
        let unbound = UnboundKey::new(&CHACHA20_POLY1305, &key.aead_key)
            .map_err(|_| OriSyncError::AeadDecryptionFailed)?;
        let aead = LessSafeKey::new(unbound);
        let mut buf = Zeroizing::new(self.ciphertext.clone());
        let plain_len = aead
            .open_in_place(
                Nonce::assume_unique_for_key(self.nonce),
                Aad::from(&aad),
                &mut buf,
            )
            .map_err(|_| OriSyncError::AeadDecryptionFailed)?
            .len();
        buf.truncate(plain_len);
        let plain_str =
            std::str::from_utf8(&buf).map_err(|e| OriSyncError::MalformedFrame(e.to_string()))?;
        let delta: OriCrdtDelta = serde_json::from_str(plain_str)
            .map_err(|e| OriSyncError::MalformedFrame(e.to_string()))?;
        if delta.owner_actor != expected_owner_actor {
            return Err(OriSyncError::CrossTenantViolation);
        }
        Ok(delta)
    }
}

/// Telemetry counters for an `OriSyncChannel`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriSyncStats {
    pub frames_sealed: u64,
    pub frames_opened: u64,
    pub replays_rejected: u64,
    pub stale_epochs_rejected: u64,
    pub cross_tenant_rejected: u64,
    pub mac_failures: u64,
}

/// Stateful E2EE channel enforcing monotonic `epoch`, sliding-window anti-replay, and tenant isolation.
#[derive(Debug)]
pub struct OriSyncChannel {
    owner_actor: String,
    key: OriSyncKey,
    tx_epoch: u64,
    tx_seq: u64,
    rx_epoch: u64,
    replay_window: ReplayWindow,
    stats: OriSyncStats,
}

impl OriSyncChannel {
    pub fn new(
        owner_actor: impl Into<String>,
        key: OriSyncKey,
        initial_epoch: u64,
    ) -> Result<Self, OriSyncError> {
        let owner_actor = owner_actor.into();
        if owner_actor.trim().is_empty() {
            return Err(OriSyncError::InvalidActor("empty owner_actor".into()));
        }
        Ok(Self {
            owner_actor,
            key,
            tx_epoch: initial_epoch.max(1),
            tx_seq: 0,
            rx_epoch: initial_epoch.max(1),
            replay_window: ReplayWindow::new(),
            stats: OriSyncStats::default(),
        })
    }

    /// Advance outbound and inbound epoch (e.g., on key/session rotation or device revocation)
    /// and reset sequence counter and anti-replay window so stale-epoch frames fail immediately.
    pub fn rotate_epoch(&mut self) -> u64 {
        self.tx_epoch = self.tx_epoch.max(self.rx_epoch).saturating_add(1);
        self.tx_seq = 0;
        self.rx_epoch = self.rx_epoch.max(self.tx_epoch);
        self.replay_window = ReplayWindow::new();
        self.tx_epoch
    }

    /// Seal a CRDT delta into the next monotonic E2EE frame.
    pub fn seal_delta(&mut self, delta: &OriCrdtDelta) -> Result<OriSyncFrame, OriSyncError> {
        self.tx_seq = self.tx_seq.saturating_add(1);
        let frame = OriSyncFrame::seal(
            &self.key,
            &self.owner_actor,
            self.tx_epoch,
            self.tx_seq,
            delta,
        )?;
        self.stats.frames_sealed += 1;
        Ok(frame)
    }

    /// Verify tenant isolation, BLAKE3 MAC, AEAD tag, monotonic epoch, and anti-replay window.
    pub fn open_frame(&mut self, frame: &OriSyncFrame) -> Result<OriCrdtDelta, OriSyncError> {
        if frame.epoch < self.rx_epoch {
            self.stats.stale_epochs_rejected += 1;
            return Err(OriSyncError::StaleEpoch);
        }
        let delta = match frame.open(&self.key, &self.owner_actor) {
            Ok(d) => d,
            Err(OriSyncError::CrossTenantViolation) => {
                self.stats.cross_tenant_rejected += 1;
                return Err(OriSyncError::CrossTenantViolation);
            }
            Err(OriSyncError::MacVerificationFailed) => {
                self.stats.mac_failures += 1;
                return Err(OriSyncError::MacVerificationFailed);
            }
            Err(e) => return Err(e),
        };
        if frame.seq == 0 {
            self.stats.replays_rejected += 1;
            return Err(OriSyncError::ReplayDetected);
        }
        if frame.epoch > self.rx_epoch {
            self.rx_epoch = frame.epoch;
            self.replay_window = ReplayWindow::new();
        }
        if self.replay_window.check_and_accept(frame.seq).is_err() {
            self.stats.replays_rejected += 1;
            return Err(OriSyncError::ReplayDetected);
        }
        self.stats.frames_opened += 1;
        Ok(delta)
    }

    pub fn stats(&self) -> OriSyncStats {
        self.stats.clone()
    }
}

fn build_frame_aad(
    schema: &str,
    epoch: u64,
    seq: u64,
    owner_tag: &[u8; 32],
    owner_actor: &str,
) -> Vec<u8> {
    let mut aad = Vec::with_capacity(
        ORI_FRAME_DOMAIN_PREFIX.len() + schema.len() + 16 + 32 + owner_actor.len(),
    );
    aad.extend_from_slice(ORI_FRAME_DOMAIN_PREFIX.as_bytes());
    aad.extend_from_slice(schema.as_bytes());
    aad.extend_from_slice(&epoch.to_be_bytes());
    aad.extend_from_slice(&seq.to_be_bytes());
    aad.extend_from_slice(owner_tag);
    aad.extend_from_slice(owner_actor.as_bytes());
    aad
}

struct FrameMacInput<'a> {
    schema: &'a str,
    epoch: u64,
    seq: u64,
    owner_tag: &'a [u8; 32],
    owner_actor: &'a str,
    nonce: &'a [u8; 12],
    ciphertext: &'a [u8],
}

fn compute_frame_mac(mac_key: &[u8; 32], input: &FrameMacInput<'_>) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_keyed(mac_key);
    hasher.update(ORI_MAC_DOMAIN_PREFIX.as_bytes());
    hasher.update(input.schema.as_bytes());
    hasher.update(&input.epoch.to_be_bytes());
    hasher.update(&input.seq.to_be_bytes());
    hasher.update(input.owner_tag);
    hasher.update(input.owner_actor.as_bytes());
    hasher.update(input.nonce);
    hasher.update(&(input.ciphertext.len() as u64).to_be_bytes());
    hasher.update(input.ciphertext);
    *hasher.finalize().as_bytes()
}

fn ct_eq_32(a: &[u8; 32], b: &[u8; 32]) -> bool {
    blake3::Hash::from(*a) == blake3::Hash::from(*b)
}
