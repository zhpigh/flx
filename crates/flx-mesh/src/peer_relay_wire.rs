//! Wire codec, candidate selection, and MAC-authenticated registration for `PeerAssistedRelayNode`.

use std::io::{Error, ErrorKind};
use std::net::SocketAddr;

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use serde::{Deserialize, Serialize};

use crate::nat_traversal::DetailedNatType;

/// Wire magic for an E2EE peer-assisted relayed data frame (`FLXPR1`).
pub const PEER_RELAY_MAGIC: [u8; 6] = *b"FLXPR1";
/// Wire magic for authenticated peer registration with a helper node (`FLXPRR`).
pub const PEER_RELAY_REG_MAGIC: [u8; 6] = *b"FLXPRR";
/// Wire magic for helper registration acknowledgement (`FLXPRA`).
pub const PEER_RELAY_ACK_MAGIC: [u8; 6] = *b"FLXPRA";
/// Wire length of an authenticated `FLXPRR` registration datagram (`6 + 8 + 12 + 32`).
pub const PEER_RELAY_AUTH_REG_LEN: usize = 58;
/// Maximum ciphertext payload bytes inside a single UDP peer-assisted relay envelope.
pub const MAX_PEER_RELAY_PAYLOAD: usize = 1350;

/// Trust-circle candidate node evaluated for peer-assisted auto-relay eligibility.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerRelayCandidate {
    pub peer_id: String,
    pub endpoint: SocketAddr,
    pub nat_type: DetailedNatType,
    pub rtt_ms: u32,
    pub trusted: bool,
    pub connected: bool,
    pub relay_opt_in: bool,
}

/// Select the best eligible trust-circle helper node for dual-Symmetric NAT peers.
pub fn select_peer_relay_helper(candidates: &[PeerRelayCandidate]) -> Option<PeerRelayCandidate> {
    candidates
        .iter()
        .filter(|c| {
            c.trusted && c.connected && c.relay_opt_in && c.nat_type.can_assist_peer_relay()
        })
        .min_by_key(|c| {
            let tier = match c.nat_type {
                DetailedNatType::OpenInternet => 0u8,
                DetailedNatType::FullCone => 1u8,
                DetailedNatType::RestrictedCone => 2u8,
                _ => 9u8,
            };
            (tier, c.rtt_ms, c.peer_id.as_str())
        })
        .cloned()
}

/// End-to-end encrypted UDP envelope forwarded opaquely by a helper peer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerRelayEnvelope {
    pub src_tag: [u8; 8],
    pub dst_tag: [u8; 8],
    pub nonce: [u8; 12],
    pub ciphertext: Vec<u8>,
}

impl PeerRelayEnvelope {
    /// Seal plaintext with pairwise `e2ee_key` (ChaCha20-Poly1305) bound to `(magic, src_tag, dst_tag)`.
    pub fn seal_e2ee(
        src_tag: [u8; 8],
        dst_tag: [u8; 8],
        e2ee_key: &[u8; 32],
        nonce: [u8; 12],
        plaintext: &[u8],
    ) -> Result<Self, Error> {
        if src_tag == dst_tag {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "cannot relay to self tag",
            ));
        }
        if plaintext.len() + 16 > MAX_PEER_RELAY_PAYLOAD {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "peer relay plaintext exceeds MTU budget",
            ));
        }
        let aad = build_aad(src_tag, dst_tag);
        let ub = UnboundKey::new(&CHACHA20_POLY1305, e2ee_key)
            .map_err(|_| Error::other("invalid e2ee key"))?;
        let key = LessSafeKey::new(ub);
        let mut ct = plaintext.to_vec();
        key.seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(&aad),
            &mut ct,
        )
        .map_err(|_| Error::other("e2ee seal failed"))?;
        Ok(Self {
            src_tag,
            dst_tag,
            nonce,
            ciphertext: ct,
        })
    }

    /// Open and authenticate an E2EE envelope at the destination peer.
    pub fn open_e2ee(
        &self,
        expected_dst_tag: [u8; 8],
        e2ee_key: &[u8; 32],
    ) -> Result<Vec<u8>, Error> {
        if self.dst_tag != expected_dst_tag {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                "peer relay recipient mismatch",
            ));
        }
        if self.src_tag == self.dst_tag {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                "peer relay reflection rejected",
            ));
        }
        let aad = build_aad(self.src_tag, self.dst_tag);
        let ub = UnboundKey::new(&CHACHA20_POLY1305, e2ee_key)
            .map_err(|_| Error::other("invalid e2ee key"))?;
        let key = LessSafeKey::new(ub);
        let mut ct = self.ciphertext.clone();
        let plain = key
            .open_in_place(
                Nonce::assume_unique_for_key(self.nonce),
                Aad::from(&aad),
                &mut ct,
            )
            .map_err(|_| Error::new(ErrorKind::PermissionDenied, "peer relay AEAD auth failed"))?;
        Ok(plain.to_vec())
    }

    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        if self.ciphertext.len() > MAX_PEER_RELAY_PAYLOAD {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "peer relay ciphertext too large",
            ));
        }
        let mut out = Vec::with_capacity(36 + self.ciphertext.len());
        out.extend_from_slice(&PEER_RELAY_MAGIC);
        out.extend_from_slice(&self.src_tag);
        out.extend_from_slice(&self.dst_tag);
        out.extend_from_slice(&self.nonce);
        out.extend_from_slice(&(self.ciphertext.len() as u16).to_be_bytes());
        out.extend_from_slice(&self.ciphertext);
        Ok(out)
    }

    pub fn decode(buf: &[u8]) -> Result<Self, Error> {
        if buf.len() < 36 || buf[0..6] != PEER_RELAY_MAGIC {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "invalid peer relay envelope header",
            ));
        }
        let ct_len = u16::from_be_bytes([buf[34], buf[35]]) as usize;
        if ct_len > MAX_PEER_RELAY_PAYLOAD || 36 + ct_len != buf.len() {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "invalid peer relay ciphertext length",
            ));
        }
        let mut src_tag = [0u8; 8];
        let mut dst_tag = [0u8; 8];
        let mut nonce = [0u8; 12];
        src_tag.copy_from_slice(&buf[6..14]);
        dst_tag.copy_from_slice(&buf[14..22]);
        nonce.copy_from_slice(&buf[22..34]);
        Ok(Self {
            src_tag,
            dst_tag,
            nonce,
            ciphertext: buf[36..].to_vec(),
        })
    }
}

/// Compute keyed BLAKE3 registration MAC binding `(FLXPRR || peer_tag || reg_nonce)`.
pub(crate) fn compute_reg_mac(
    auth_key: &[u8; 32],
    peer_tag: [u8; 8],
    reg_nonce: [u8; 12],
) -> [u8; 32] {
    let mut h = blake3::Hasher::new_keyed(auth_key);
    h.update(b"flx-peer-relay-reg-v1:");
    h.update(&PEER_RELAY_REG_MAGIC);
    h.update(&peer_tag);
    h.update(&reg_nonce);
    *h.finalize().as_bytes()
}

/// Encode a 58-byte MAC-authenticated peer registration datagram for `PeerAssistedRelayNode`.
pub fn encode_peer_relay_register(
    peer_tag: [u8; 8],
    auth_key: &[u8; 32],
    reg_nonce: [u8; 12],
) -> [u8; PEER_RELAY_AUTH_REG_LEN] {
    let mac = compute_reg_mac(auth_key, peer_tag, reg_nonce);
    let mut out = [0u8; PEER_RELAY_AUTH_REG_LEN];
    out[0..6].copy_from_slice(&PEER_RELAY_REG_MAGIC);
    out[6..14].copy_from_slice(&peer_tag);
    out[14..26].copy_from_slice(&reg_nonce);
    out[26..58].copy_from_slice(&mac);
    out
}

fn build_aad(src_tag: [u8; 8], dst_tag: [u8; 8]) -> [u8; 22] {
    let mut aad = [0u8; 22];
    aad[0..6].copy_from_slice(&PEER_RELAY_MAGIC);
    aad[6..14].copy_from_slice(&src_tag);
    aad[14..22].copy_from_slice(&dst_tag);
    aad
}
