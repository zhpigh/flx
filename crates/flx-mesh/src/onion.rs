//! L4 FLX-100 3-Hop Separation-of-Powers Onion Blind Router (`OnionRouter` / `OnionPacket`).
//!
//! Supports 1 to 3 hops (`Entry -> Relay -> Exit`) with independent per-hop ephemeral X25519
//! key exchange, BLAKE3 layer key derivation, and ChaCha20-Poly1305 AEAD bound to the target
//! `hop_id` and ephemeral public key:
//! - Entry knows only the initiator and `next_hop` (Relay); blind to final target & payload.
//! - Relay knows only `next_hop` (Exit); blind to initiator, final target, & payload (zero disk).
//! - Exit sees only `final_target` and plaintext payload; blind to initiator & Entry.
//! - Any single-byte tampering or cross-hop reflection is rejected immediately by Poly1305 AEAD.

use std::collections::HashSet;
use std::fmt;

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use thiserror::Error;
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroize;

use crate::onion_wire::{
    LAYER_ROLE_EXIT, LAYER_ROLE_FORWARD, decode_layer, derive_hop_id, derive_layer_key,
    encode_layer, seal_onion_layer, validate_addr,
};
pub use crate::onion_wire::{
    MAX_ONION_ADDR_LEN, MAX_ONION_PACKET_BYTES, ONION_AEAD_TAG_LEN, ONION_HEADER_LEN,
    ONION_VERSION, OnionPacket,
};

pub const MIN_ONION_HOPS: usize = 1;
pub const MAX_ONION_HOPS: usize = 3;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum OnionError {
    #[error("invalid hop count {0} (must be between {MIN_ONION_HOPS} and {MAX_ONION_HOPS})")]
    InvalidHopCount(usize),
    #[error("duplicate hop id or public key in onion circuit (anti-loop/reflection)")]
    DuplicateHop,
    #[error("onion target or next_hop address is empty or exceeds {MAX_ONION_ADDR_LEN} bytes")]
    InvalidAddress,
    #[error("CSPRNG failure while constructing onion layer")]
    RngFailure,
    #[error("invalid X25519 contributory shared secret (low-order point)")]
    LowOrderPoint,
    #[error("onion packet target hop mismatch (cross-hop redirect or reflection rejected)")]
    HopMismatch,
    #[error("onion packet ephemeral key matches local static key (reflection rejected)")]
    ReflectionDetected,
    #[error("onion layer AEAD authentication failed")]
    AuthFailed,
    #[error("malformed onion packet or layer payload")]
    MalformedPacket,
    #[error("onion packet exceeds maximum wire size ({0} bytes)")]
    PacketTooLarge(usize),
}

/// Static X25519 identity of an onion hop node (private scalar zeroized on drop).
pub struct OnionNodeKeypair {
    hop_id: [u8; 8],
    secret: StaticSecret,
    public: [u8; 32],
}

impl fmt::Debug for OnionNodeKeypair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OnionNodeKeypair")
            .field("hop_id", &self.hop_id)
            .field("public_prefix", &&self.public[..4])
            .finish_non_exhaustive()
    }
}

impl OnionNodeKeypair {
    pub fn generate(label: &str) -> Result<Self, OnionError> {
        let mut raw = [0u8; 32];
        getrandom::fill(&mut raw).map_err(|_| OnionError::RngFailure)?;
        let secret = StaticSecret::from(raw);
        raw.zeroize();
        let public = PublicKey::from(&secret).to_bytes();
        let hop_id = derive_hop_id(label, &public);
        Ok(Self {
            hop_id,
            secret,
            public,
        })
    }

    pub fn from_secret_bytes(label: &str, mut raw: [u8; 32]) -> Self {
        let secret = StaticSecret::from(raw);
        raw.zeroize();
        let public = PublicKey::from(&secret).to_bytes();
        let hop_id = derive_hop_id(label, &public);
        Self {
            hop_id,
            secret,
            public,
        }
    }

    pub const fn hop_id(&self) -> [u8; 8] {
        self.hop_id
    }

    pub const fn public_key_bytes(&self) -> [u8; 32] {
        self.public
    }

    pub fn spec(&self, next_addr: impl Into<String>) -> OnionHopSpec {
        OnionHopSpec {
            hop_id: self.hop_id,
            public_key: self.public,
            next_addr: next_addr.into(),
        }
    }

    fn diffie_hellman(&self, eph_pub: &[u8; 32]) -> Result<[u8; 32], OnionError> {
        let shared = self.secret.diffie_hellman(&PublicKey::from(*eph_pub));
        let bytes = shared.to_bytes();
        if !shared.was_contributory() || bytes.iter().all(|&b| b == 0) {
            return Err(OnionError::LowOrderPoint);
        }
        Ok(bytes)
    }
}

/// Public routing descriptor for one hop in an onion circuit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnionHopSpec {
    pub hop_id: [u8; 8],
    pub public_key: [u8; 32],
    /// For Entry/Relay: address of the immediate next hop. Unused for Exit (replaced by `final_target`).
    pub next_addr: String,
}

/// Strict least-privilege result produced when a hop peels its own onion layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PeelOutcome {
    /// Entry or Relay: sees ONLY the next hop address and opaque inner ciphertext.
    Forward {
        next_hop: String,
        inner_packet: OnionPacket,
    },
    /// Exit: sees ONLY the final target and plaintext payload (zero initiator metadata).
    DeliverExit {
        final_target: String,
        payload: Vec<u8>,
    },
}

/// Stateless, zero-disk 1..=3 hop onion packet constructor and peeler.
#[derive(Debug, Default, Clone, Copy)]
pub struct OnionRouter;

impl OnionRouter {
    /// Wrap `payload` for `final_target` through 1..=3 distinct hops (`hops[0]` = Entry,
    /// `hops[last]` = Exit). Each layer gets a fresh ephemeral X25519 keypair and CSPRNG nonce.
    pub fn wrap(
        hops: &[OnionHopSpec],
        final_target: &str,
        payload: &[u8],
    ) -> Result<OnionPacket, OnionError> {
        if !(MIN_ONION_HOPS..=MAX_ONION_HOPS).contains(&hops.len()) {
            return Err(OnionError::InvalidHopCount(hops.len()));
        }
        validate_addr(final_target)?;
        let mut seen_ids = HashSet::with_capacity(hops.len());
        let mut seen_pubs = HashSet::with_capacity(hops.len());
        for hop in hops {
            if !seen_ids.insert(hop.hop_id) || !seen_pubs.insert(hop.public_key) {
                return Err(OnionError::DuplicateHop);
            }
        }

        let last_idx = hops.len() - 1;
        let mut exit_plain = encode_layer(LAYER_ROLE_EXIT, final_target, payload)?;
        let mut current_pkt = seal_onion_layer(&hops[last_idx], &exit_plain)?;
        exit_plain.zeroize();

        for idx in (0..last_idx).rev() {
            validate_addr(&hops[idx].next_addr)?;
            let inner_wire = current_pkt.to_bytes();
            let mut fwd_plain =
                encode_layer(LAYER_ROLE_FORWARD, &hops[idx].next_addr, &inner_wire)?;
            current_pkt = seal_onion_layer(&hops[idx], &fwd_plain)?;
            fwd_plain.zeroize();
        }
        Ok(current_pkt)
    }

    /// Peel a single onion layer using `local_keypair` (pure in-RAM; zero disk state).
    pub fn peel(
        local_keypair: &OnionNodeKeypair,
        packet: &OnionPacket,
    ) -> Result<PeelOutcome, OnionError> {
        if packet.version != ONION_VERSION {
            return Err(OnionError::MalformedPacket);
        }
        if packet.target_hop_id != local_keypair.hop_id() {
            return Err(OnionError::HopMismatch);
        }
        if packet.ephemeral_pub == local_keypair.public_key_bytes() {
            return Err(OnionError::ReflectionDetected);
        }
        if packet.ciphertext.len() < ONION_AEAD_TAG_LEN
            || packet.ciphertext.len() > MAX_ONION_PACKET_BYTES
        {
            return Err(OnionError::MalformedPacket);
        }

        let mut shared = local_keypair.diffie_hellman(&packet.ephemeral_pub)?;
        let mut layer_key = derive_layer_key(
            &shared,
            &packet.ephemeral_pub,
            &local_keypair.public_key_bytes(),
            &packet.target_hop_id,
            &packet.nonce,
        );
        shared.zeroize();

        let aad = packet.header_bytes();
        let unbound =
            UnboundKey::new(&CHACHA20_POLY1305, &layer_key).map_err(|_| OnionError::AuthFailed)?;
        layer_key.zeroize();
        let aead_key = LessSafeKey::new(unbound);

        let mut buf = packet.ciphertext.clone();
        let plain_slice = aead_key
            .open_in_place(
                Nonce::assume_unique_for_key(packet.nonce),
                Aad::from(&aad),
                &mut buf,
            )
            .map_err(|_| OnionError::AuthFailed)?;
        let plain_len = plain_slice.len();
        buf.truncate(plain_len);

        let outcome = decode_layer(&buf);
        buf.zeroize();
        outcome
    }
}
