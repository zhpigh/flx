//! Wire framing and per-hop ChaCha20-Poly1305 cryptographic layer helpers for `OnionRouter`.

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroize;

use crate::onion::{OnionError, OnionHopSpec, PeelOutcome};

pub const ONION_VERSION: u8 = 1;
pub const ONION_HEADER_LEN: usize = 1 + 8 + 32 + 12; // 53 bytes
pub const ONION_AEAD_TAG_LEN: usize = 16;
pub const MAX_ONION_PACKET_BYTES: usize = 128 * 1024;
pub const MAX_ONION_ADDR_LEN: usize = 512;

pub(crate) const LAYER_ROLE_FORWARD: u8 = 0x01;
pub(crate) const LAYER_ROLE_EXIT: u8 = 0x02;

/// Wire-encoded multi-layer onion packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnionPacket {
    pub version: u8,
    pub target_hop_id: [u8; 8],
    pub ephemeral_pub: [u8; 32],
    pub nonce: [u8; 12],
    pub ciphertext: Vec<u8>,
}

impl OnionPacket {
    pub fn header_bytes(&self) -> [u8; ONION_HEADER_LEN] {
        let mut out = [0u8; ONION_HEADER_LEN];
        out[0] = self.version;
        out[1..9].copy_from_slice(&self.target_hop_id);
        out[9..41].copy_from_slice(&self.ephemeral_pub);
        out[41..53].copy_from_slice(&self.nonce);
        out
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(ONION_HEADER_LEN + self.ciphertext.len());
        out.extend_from_slice(&self.header_bytes());
        out.extend_from_slice(&self.ciphertext);
        out
    }

    pub fn from_bytes(raw: &[u8]) -> Result<Self, OnionError> {
        if raw.len() > MAX_ONION_PACKET_BYTES {
            return Err(OnionError::PacketTooLarge(raw.len()));
        }
        if raw.len() < ONION_HEADER_LEN + ONION_AEAD_TAG_LEN || raw[0] != ONION_VERSION {
            return Err(OnionError::MalformedPacket);
        }
        let mut target_hop_id = [0u8; 8];
        target_hop_id.copy_from_slice(&raw[1..9]);
        let mut ephemeral_pub = [0u8; 32];
        ephemeral_pub.copy_from_slice(&raw[9..41]);
        let mut nonce = [0u8; 12];
        nonce.copy_from_slice(&raw[41..53]);
        Ok(Self {
            version: raw[0],
            target_hop_id,
            ephemeral_pub,
            nonce,
            ciphertext: raw[ONION_HEADER_LEN..].to_vec(),
        })
    }
}

pub(crate) fn validate_addr(addr: &str) -> Result<(), OnionError> {
    if addr.is_empty() || addr.len() > MAX_ONION_ADDR_LEN {
        return Err(OnionError::InvalidAddress);
    }
    Ok(())
}

pub(crate) fn derive_hop_id(label: &str, pubkey: &[u8; 32]) -> [u8; 8] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"flx-onion-v1-hop-id:");
    hasher.update(label.as_bytes());
    hasher.update(pubkey);
    let digest = hasher.finalize();
    let mut id = [0u8; 8];
    id.copy_from_slice(&digest.as_bytes()[..8]);
    id
}

pub(crate) fn derive_layer_key(
    shared: &[u8; 32],
    eph_pub: &[u8; 32],
    hop_pub: &[u8; 32],
    hop_id: &[u8; 8],
    nonce: &[u8; 12],
) -> [u8; 32] {
    let mut material = [0u8; 32 + 32 + 32 + 8 + 12];
    material[0..32].copy_from_slice(shared);
    material[32..64].copy_from_slice(eph_pub);
    material[64..96].copy_from_slice(hop_pub);
    material[96..104].copy_from_slice(hop_id);
    material[104..116].copy_from_slice(nonce);
    let key = blake3::derive_key("flx-onion-v1-layer-aead-key", &material);
    material.zeroize();
    key
}

pub(crate) fn seal_onion_layer(
    hop: &OnionHopSpec,
    plaintext: &[u8],
) -> Result<OnionPacket, OnionError> {
    if plaintext.len() + ONION_HEADER_LEN + ONION_AEAD_TAG_LEN > MAX_ONION_PACKET_BYTES {
        return Err(OnionError::PacketTooLarge(plaintext.len()));
    }
    let mut eph_raw = [0u8; 32];
    getrandom::fill(&mut eph_raw).map_err(|_| OnionError::RngFailure)?;
    let eph_secret = StaticSecret::from(eph_raw);
    eph_raw.zeroize();
    let ephemeral_pub = PublicKey::from(&eph_secret).to_bytes();

    let shared_obj = eph_secret.diffie_hellman(&PublicKey::from(hop.public_key));
    let mut shared = shared_obj.to_bytes();
    if !shared_obj.was_contributory() || shared.iter().all(|&b| b == 0) {
        shared.zeroize();
        return Err(OnionError::LowOrderPoint);
    }

    let mut nonce = [0u8; 12];
    getrandom::fill(&mut nonce).map_err(|_| OnionError::RngFailure)?;

    let mut layer_key = derive_layer_key(
        &shared,
        &ephemeral_pub,
        &hop.public_key,
        &hop.hop_id,
        &nonce,
    );
    shared.zeroize();

    let mut packet = OnionPacket {
        version: ONION_VERSION,
        target_hop_id: hop.hop_id,
        ephemeral_pub,
        nonce,
        ciphertext: Vec::with_capacity(plaintext.len() + ONION_AEAD_TAG_LEN),
    };
    let aad = packet.header_bytes();
    let unbound =
        UnboundKey::new(&CHACHA20_POLY1305, &layer_key).map_err(|_| OnionError::AuthFailed)?;
    layer_key.zeroize();
    let aead_key = LessSafeKey::new(unbound);

    packet.ciphertext.extend_from_slice(plaintext);
    aead_key
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(&aad),
            &mut packet.ciphertext,
        )
        .map_err(|_| OnionError::AuthFailed)?;
    Ok(packet)
}

pub(crate) fn encode_layer(role: u8, addr: &str, body: &[u8]) -> Result<Vec<u8>, OnionError> {
    validate_addr(addr)?;
    let addr_len = u16::try_from(addr.len()).map_err(|_| OnionError::InvalidAddress)?;
    let body_len = u32::try_from(body.len()).map_err(|_| OnionError::PacketTooLarge(body.len()))?;
    let mut out = Vec::with_capacity(1 + 2 + addr.len() + 4 + body.len());
    out.push(role);
    out.extend_from_slice(&addr_len.to_be_bytes());
    out.extend_from_slice(addr.as_bytes());
    out.extend_from_slice(&body_len.to_be_bytes());
    out.extend_from_slice(body);
    Ok(out)
}

pub(crate) fn decode_layer(raw: &[u8]) -> Result<PeelOutcome, OnionError> {
    if raw.len() < 1 + 2 + 4 {
        return Err(OnionError::MalformedPacket);
    }
    let role = raw[0];
    let addr_len = u16::from_be_bytes([raw[1], raw[2]]) as usize;
    if addr_len == 0 || addr_len > MAX_ONION_ADDR_LEN {
        return Err(OnionError::MalformedPacket);
    }
    let body_len_offset = 3usize
        .checked_add(addr_len)
        .ok_or(OnionError::MalformedPacket)?;
    let body_offset = body_len_offset
        .checked_add(4)
        .ok_or(OnionError::MalformedPacket)?;
    if body_offset > raw.len() {
        return Err(OnionError::MalformedPacket);
    }
    let addr = std::str::from_utf8(&raw[3..body_len_offset])
        .map_err(|_| OnionError::MalformedPacket)?
        .to_string();
    let body_len = u32::from_be_bytes([
        raw[body_len_offset],
        raw[body_len_offset + 1],
        raw[body_len_offset + 2],
        raw[body_len_offset + 3],
    ]) as usize;
    let end = body_offset
        .checked_add(body_len)
        .ok_or(OnionError::MalformedPacket)?;
    if end != raw.len() {
        return Err(OnionError::MalformedPacket);
    }
    let body = &raw[body_offset..end];
    match role {
        LAYER_ROLE_FORWARD => Ok(PeelOutcome::Forward {
            next_hop: addr,
            inner_packet: OnionPacket::from_bytes(body)?,
        }),
        LAYER_ROLE_EXIT => Ok(PeelOutcome::DeliverExit {
            final_target: addr,
            payload: body.to_vec(),
        }),
        _ => Err(OnionError::MalformedPacket),
    }
}
