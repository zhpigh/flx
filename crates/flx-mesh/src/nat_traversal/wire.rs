//! AEAD-encrypted (`ChaCha20-Poly1305`), circle-isolated UDP wire protocol (`FLXN`)
//! for double-symmetric NAT hole-punching handshakes, encrypted relay forwarding,
//! direct RTT probing, and zero-drop ordered control frames.

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use thiserror::Error;

use crate::circle::CircleRootKey;

/// 4-byte wire magic for double-symmetric NAT traversal frames.
pub const NAT_TRAVERSAL_MAGIC: [u8; 4] = *b"FLXN";
/// Current wire protocol version.
pub const NAT_TRAVERSAL_VERSION: u8 = 1;
/// Fixed authenticated header length (`4+1+1+8+16+8+8+8+12+2 = 68` bytes).
pub const NAT_TRAVERSAL_HEADER_LEN: usize = 68;
/// Poly1305 AEAD tag length.
pub const NAT_TRAVERSAL_AEAD_TAG_LEN: usize = 16;
/// Maximum plaintext payload per frame (keeps full datagram <= 1236 bytes, inside MTU).
pub const MAX_TRAVERSAL_PAYLOAD_BYTES: usize = 1_152;

const CIRCLE_TAG_DOMAIN: &[u8] = b"flx-nat-traversal-circle-tag-v1";
const AEAD_KEY_DOMAIN: &[u8] = b"flx-nat-traversal-chacha20-key-v1";

/// Wire & session errors for double-symmetric NAT traversal (fail-closed).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum NatTraversalError {
    #[error("malformed nat traversal frame: {0}")]
    MalformedFrame(&'static str),
    #[error("cross-circle packet rejected fail-closed")]
    CrossCircleRejected,
    #[error("invalid AEAD authentication tag or forged packet")]
    InvalidAuth,
    #[error("control send timed out waiting for peer ack")]
    Timeout,
    #[error("csprng failure")]
    EntropyFailure,
    #[error("io error: {0}")]
    Io(String),
}

/// Discriminator for authenticated `FLXN` UDP frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum NatTraversalFrameKind {
    PunchSyn = 0x01,
    PunchSynAck = 0x02,
    PunchAck = 0x03,
    ProbePing = 0x04,
    ProbePong = 0x05,
    ControlData = 0x06,
    ControlAck = 0x07,
    RelayRegister = 0x08,
    RelayRegisterAck = 0x09,
}

impl NatTraversalFrameKind {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0x01 => Some(Self::PunchSyn),
            0x02 => Some(Self::PunchSynAck),
            0x03 => Some(Self::PunchAck),
            0x04 => Some(Self::ProbePing),
            0x05 => Some(Self::ProbePong),
            0x06 => Some(Self::ControlData),
            0x07 => Some(Self::ControlAck),
            0x08 => Some(Self::RelayRegister),
            0x09 => Some(Self::RelayRegisterAck),
            _ => None,
        }
    }
}

/// Non-secret routing header peeked by zero-knowledge UDP relays (holds ZERO plaintext).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TraversalRelayHeader {
    pub kind: NatTraversalFrameKind,
    pub circle_tag: [u8; 8],
    pub sender_tag: [u8; 8],
    pub target_tag: [u8; 8],
}

/// Peek unencrypted routing tags strictly for zero-knowledge relay forwarding.
pub fn peek_traversal_relay_header(buf: &[u8]) -> Option<TraversalRelayHeader> {
    if buf.len() < NAT_TRAVERSAL_HEADER_LEN + NAT_TRAVERSAL_AEAD_TAG_LEN
        || buf[0..4] != NAT_TRAVERSAL_MAGIC
        || buf[4] != NAT_TRAVERSAL_VERSION
    {
        return None;
    }
    let kind = NatTraversalFrameKind::from_u8(buf[5])?;
    let mut circle_tag = [0u8; 8];
    let mut sender_tag = [0u8; 8];
    let mut target_tag = [0u8; 8];
    circle_tag.copy_from_slice(&buf[6..14]);
    sender_tag.copy_from_slice(&buf[30..38]);
    target_tag.copy_from_slice(&buf[38..46]);
    Some(TraversalRelayHeader {
        kind,
        circle_tag,
        sender_tag,
        target_tag,
    })
}

/// Derive a non-secret 8-byte circle isolation tag bound to `(circle_key, circle_id)`.
pub fn derive_traversal_circle_tag(circle_key: &CircleRootKey, circle_id: &str) -> [u8; 8] {
    let digest = circle_key.authenticate_frame(circle_id, CIRCLE_TAG_DOMAIN);
    let mut tag = [0u8; 8];
    tag.copy_from_slice(&digest[..8]);
    tag
}

fn derive_aead_key(circle_key: &CircleRootKey, circle_id: &str) -> LessSafeKey {
    let raw = circle_key.authenticate_frame(circle_id, AEAD_KEY_DOMAIN);
    let unbound = UnboundKey::new(&CHACHA20_POLY1305, &raw).expect("32-byte ChaCha20 key");
    LessSafeKey::new(unbound)
}

/// Authenticated and AEAD-encrypted UDP traversal frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NatTraversalFrame {
    pub kind: NatTraversalFrameKind,
    pub circle_tag: [u8; 8],
    pub session_id: [u8; 16],
    pub sender_tag: [u8; 8],
    pub target_tag: [u8; 8],
    pub seq: u64,
    pub nonce: [u8; 12],
    pub payload: Vec<u8>,
}

impl NatTraversalFrame {
    /// Seal `self` into an authenticated AEAD UDP datagram (header is AAD, payload is encrypted).
    pub fn seal(
        &self,
        circle_key: &CircleRootKey,
        circle_id: &str,
    ) -> Result<Vec<u8>, NatTraversalError> {
        if self.payload.len() > MAX_TRAVERSAL_PAYLOAD_BYTES {
            return Err(NatTraversalError::MalformedFrame("payload exceeds max"));
        }
        let ct_len = self.payload.len() + NAT_TRAVERSAL_AEAD_TAG_LEN;
        let ct_len_u16 = u16::try_from(ct_len)
            .map_err(|_| NatTraversalError::MalformedFrame("ciphertext exceeds u16"))?;
        let tag = derive_traversal_circle_tag(circle_key, circle_id);

        let mut header = [0u8; NAT_TRAVERSAL_HEADER_LEN];
        header[0..4].copy_from_slice(&NAT_TRAVERSAL_MAGIC);
        header[4] = NAT_TRAVERSAL_VERSION;
        header[5] = self.kind as u8;
        header[6..14].copy_from_slice(&tag);
        header[14..30].copy_from_slice(&self.session_id);
        header[30..38].copy_from_slice(&self.sender_tag);
        header[38..46].copy_from_slice(&self.target_tag);
        header[46..54].copy_from_slice(&self.seq.to_be_bytes());
        header[54..66].copy_from_slice(&self.nonce);
        header[66..68].copy_from_slice(&ct_len_u16.to_be_bytes());

        let mut ciphertext = self.payload.clone();
        let aead_key = derive_aead_key(circle_key, circle_id);
        aead_key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(self.nonce),
                Aad::from(&header),
                &mut ciphertext,
            )
            .map_err(|_| NatTraversalError::InvalidAuth)?;

        let mut out = Vec::with_capacity(NAT_TRAVERSAL_HEADER_LEN + ciphertext.len());
        out.extend_from_slice(&header);
        out.extend_from_slice(&ciphertext);
        Ok(out)
    }

    /// Verify circle isolation tag (constant-time) and decrypt/authenticate AEAD payload (fail-closed).
    pub fn open(
        buf: &[u8],
        circle_key: &CircleRootKey,
        circle_id: &str,
    ) -> Result<Self, NatTraversalError> {
        if buf.len() < NAT_TRAVERSAL_HEADER_LEN + NAT_TRAVERSAL_AEAD_TAG_LEN {
            return Err(NatTraversalError::MalformedFrame("truncated frame"));
        }
        if buf[0..4] != NAT_TRAVERSAL_MAGIC {
            return Err(NatTraversalError::MalformedFrame("invalid magic"));
        }
        if buf[4] != NAT_TRAVERSAL_VERSION {
            return Err(NatTraversalError::MalformedFrame("unsupported version"));
        }
        let kind = NatTraversalFrameKind::from_u8(buf[5])
            .ok_or(NatTraversalError::MalformedFrame("unknown frame kind"))?;
        let ct_len = u16::from_be_bytes([buf[66], buf[67]]) as usize;
        let max_ct = MAX_TRAVERSAL_PAYLOAD_BYTES + NAT_TRAVERSAL_AEAD_TAG_LEN;
        if !(NAT_TRAVERSAL_AEAD_TAG_LEN..=max_ct).contains(&ct_len)
            || buf.len() != NAT_TRAVERSAL_HEADER_LEN + ct_len
        {
            return Err(NatTraversalError::MalformedFrame("invalid ciphertext len"));
        }

        let mut circle_tag = [0u8; 8];
        circle_tag.copy_from_slice(&buf[6..14]);
        let expected_tag = derive_traversal_circle_tag(circle_key, circle_id);
        if !constant_time_eq_8(&circle_tag, &expected_tag) {
            return Err(NatTraversalError::CrossCircleRejected);
        }

        let mut nonce = [0u8; 12];
        nonce.copy_from_slice(&buf[54..66]);
        let mut work = buf[NAT_TRAVERSAL_HEADER_LEN..].to_vec();
        let aead_key = derive_aead_key(circle_key, circle_id);
        let plaintext = aead_key
            .open_in_place(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(&buf[..NAT_TRAVERSAL_HEADER_LEN]),
                &mut work,
            )
            .map_err(|_| NatTraversalError::InvalidAuth)?;
        let payload = plaintext.to_vec();

        let mut session_id = [0u8; 16];
        session_id.copy_from_slice(&buf[14..30]);
        let mut sender_tag = [0u8; 8];
        sender_tag.copy_from_slice(&buf[30..38]);
        let mut target_tag = [0u8; 8];
        target_tag.copy_from_slice(&buf[38..46]);
        let seq = u64::from_be_bytes([
            buf[46], buf[47], buf[48], buf[49], buf[50], buf[51], buf[52], buf[53],
        ]);
        Ok(Self {
            kind,
            circle_tag,
            session_id,
            sender_tag,
            target_tag,
            seq,
            nonce,
            payload,
        })
    }
}

fn constant_time_eq_8(a: &[u8; 8], b: &[u8; 8]) -> bool {
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aead_wire_roundtrip_hides_plaintext_and_rejects_forged_or_cross_circle() {
        let key_personal = CircleRootKey::derive(&[0x88u8; 32], "personal", &[0x11u8; 32]);
        let key_work = CircleRootKey::derive(&[0x88u8; 32], "work", &[0x22u8; 32]);
        let secret = b"SUPER-SECRET-DOUBLE-SYMMETRIC-CONTROL";
        let frame = NatTraversalFrame {
            kind: NatTraversalFrameKind::ControlData,
            circle_tag: [0u8; 8],
            session_id: [0xABu8; 16],
            sender_tag: *b"PEER_A01",
            target_tag: *b"PEER_B02",
            seq: 7,
            nonce: [0x33u8; 12],
            payload: secret.to_vec(),
        };
        let wire = frame.seal(&key_personal, "personal").unwrap();
        assert!(!wire.windows(secret.len()).any(|w| w == secret));

        let opened = NatTraversalFrame::open(&wire, &key_personal, "personal").unwrap();
        assert_eq!(opened.seq, 7);
        assert_eq!(opened.payload, secret);

        assert_eq!(
            NatTraversalFrame::open(&wire, &key_work, "work"),
            Err(NatTraversalError::CrossCircleRejected)
        );
        let mut tampered = wire;
        tampered[NAT_TRAVERSAL_HEADER_LEN] ^= 0xFF;
        assert_eq!(
            NatTraversalFrame::open(&tampered, &key_personal, "personal"),
            Err(NatTraversalError::InvalidAuth)
        );
    }
}
