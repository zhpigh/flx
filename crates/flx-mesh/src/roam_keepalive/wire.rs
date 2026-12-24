//! Circle-authenticated wire framing (`FLXR`) for `< 300ms` roaming keepalive & NAT rebind.

use crate::circle::CircleRootKey;

use super::types::{RoamError, RoamPathSlot};

/// 4-byte wire magic for authenticated roaming migration, probe, and control frames.
pub const ROAM_WIRE_MAGIC: [u8; 4] = *b"FLXR";
/// Current wire protocol version.
pub const ROAM_WIRE_VERSION: u8 = 1;
/// Fixed header length: `magic(4)+ver(1)+kind(1)+slot(1)+ctag(8)+sid(16)+epoch(8)+seq(8)+nonce(16)+len(2)`.
pub const ROAM_WIRE_HEADER_LEN: usize = 65;
/// Trailing keyed BLAKE3 authentication tag length.
pub const ROAM_WIRE_MAC_LEN: usize = 32;
/// Maximum payload bytes per frame (keeps full datagram <= 1249 bytes, inside standard MTU).
pub const MAX_ROAM_PAYLOAD_BYTES: usize = 1_152;

const ROAM_CIRCLE_TAG_DOMAIN: &[u8] = b"flx-roam-circle-tag-v1";
const ROAM_WIRE_MAC_DOMAIN: &[u8] = b"flx-roam-wire-v1:";

/// Wire frame discriminator for authenticated roaming control plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum RoamFrameKind {
    MigrateInit = 0x01,
    MigrateChallenge = 0x02,
    MigrateConfirm = 0x03,
    MigrateAck = 0x04,
    ProbePing = 0x05,
    ProbePong = 0x06,
    ControlData = 0x07,
    ControlAck = 0x08,
}

impl RoamFrameKind {
    pub const fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0x01 => Some(Self::MigrateInit),
            0x02 => Some(Self::MigrateChallenge),
            0x03 => Some(Self::MigrateConfirm),
            0x04 => Some(Self::MigrateAck),
            0x05 => Some(Self::ProbePing),
            0x06 => Some(Self::ProbePong),
            0x07 => Some(Self::ControlData),
            0x08 => Some(Self::ControlAck),
            _ => None,
        }
    }

    pub const fn is_migration(self) -> bool {
        matches!(
            self,
            Self::MigrateInit | Self::MigrateChallenge | Self::MigrateConfirm | Self::MigrateAck
        )
    }
}

/// Derive a non-secret 8-byte circle isolation tag from `CircleRootKey` and `circle_id`.
pub fn derive_roam_circle_tag(circle_key: &CircleRootKey, circle_id: &str) -> [u8; 8] {
    let digest = circle_key.authenticate_frame(circle_id, ROAM_CIRCLE_TAG_DOMAIN);
    let mut tag = [0u8; 8];
    tag.copy_from_slice(&digest[..8]);
    tag
}

/// Peek frame kind strictly for local drop telemetry (never trusted for authorization).
pub fn peek_roam_frame_kind(buf: &[u8]) -> Option<RoamFrameKind> {
    if buf.len() >= ROAM_WIRE_HEADER_LEN + ROAM_WIRE_MAC_LEN && buf[0..4] == ROAM_WIRE_MAGIC {
        RoamFrameKind::from_u8(buf[5])
    } else {
        None
    }
}

/// Authenticated wire frame for migration challenges/confirmations, UDP probes, and control data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoamWireFrame {
    pub kind: RoamFrameKind,
    pub path_slot: RoamPathSlot,
    pub circle_tag: [u8; 8],
    pub session_id: [u8; 16],
    pub migration_epoch: u64,
    pub seq: u64,
    pub nonce: [u8; 16],
    pub payload: Vec<u8>,
}

impl RoamWireFrame {
    /// Serialize and sign the frame with a domain-separated keyed BLAKE3 circle MAC.
    pub fn encode_signed(
        &self,
        circle_key: &CircleRootKey,
        circle_id: &str,
    ) -> Result<Vec<u8>, RoamError> {
        if self.migration_epoch == 0 {
            return Err(RoamError::MalformedFrame("zero migration epoch"));
        }
        if self.payload.len() > MAX_ROAM_PAYLOAD_BYTES {
            return Err(RoamError::MalformedFrame("payload exceeds maximum"));
        }
        let len_u16 = u16::try_from(self.payload.len())
            .map_err(|_| RoamError::MalformedFrame("payload exceeds u16"))?;
        let tag = derive_roam_circle_tag(circle_key, circle_id);
        let body_len = ROAM_WIRE_HEADER_LEN + self.payload.len();
        let mut out = Vec::with_capacity(body_len + ROAM_WIRE_MAC_LEN);
        out.extend_from_slice(&ROAM_WIRE_MAGIC);
        out.push(ROAM_WIRE_VERSION);
        out.push(self.kind as u8);
        out.push(self.path_slot as u8);
        out.extend_from_slice(&tag);
        out.extend_from_slice(&self.session_id);
        out.extend_from_slice(&self.migration_epoch.to_be_bytes());
        out.extend_from_slice(&self.seq.to_be_bytes());
        out.extend_from_slice(&self.nonce);
        out.extend_from_slice(&len_u16.to_be_bytes());
        out.extend_from_slice(&self.payload);

        let mac = compute_wire_mac(circle_key, circle_id, &out);
        out.extend_from_slice(&mac);
        Ok(out)
    }

    /// Decode and verify circle isolation tag and constant-time keyed BLAKE3 MAC (fail-closed).
    pub fn decode_verified(
        buf: &[u8],
        circle_key: &CircleRootKey,
        circle_id: &str,
    ) -> Result<Self, RoamError> {
        if buf.len() < ROAM_WIRE_HEADER_LEN + ROAM_WIRE_MAC_LEN {
            return Err(RoamError::MalformedFrame("truncated roam frame"));
        }
        if buf[0..4] != ROAM_WIRE_MAGIC {
            return Err(RoamError::MalformedFrame("invalid roam magic"));
        }
        if buf[4] != ROAM_WIRE_VERSION {
            return Err(RoamError::MalformedFrame("unsupported roam version"));
        }
        let kind = RoamFrameKind::from_u8(buf[5])
            .ok_or(RoamError::MalformedFrame("unknown roam frame kind"))?;
        let path_slot = RoamPathSlot::from_u8(buf[6])
            .ok_or(RoamError::MalformedFrame("unknown roam path slot"))?;
        let payload_len = u16::from_be_bytes([buf[63], buf[64]]) as usize;
        if payload_len > MAX_ROAM_PAYLOAD_BYTES
            || buf.len() != ROAM_WIRE_HEADER_LEN + payload_len + ROAM_WIRE_MAC_LEN
        {
            return Err(RoamError::MalformedFrame("invalid payload length"));
        }
        let migration_epoch = u64::from_be_bytes([
            buf[31], buf[32], buf[33], buf[34], buf[35], buf[36], buf[37], buf[38],
        ]);
        if migration_epoch == 0 {
            return Err(RoamError::MalformedFrame("zero migration epoch"));
        }

        let body_end = ROAM_WIRE_HEADER_LEN + payload_len;
        let mut mac = [0u8; ROAM_WIRE_MAC_LEN];
        mac.copy_from_slice(&buf[body_end..]);
        let mac_ok = verify_wire_mac(circle_key, circle_id, &buf[..body_end], &mac);

        let mut circle_tag = [0u8; 8];
        circle_tag.copy_from_slice(&buf[7..15]);
        let expected_tag = derive_roam_circle_tag(circle_key, circle_id);
        let tag_ok = constant_time_eq_8(&circle_tag, &expected_tag);

        if !tag_ok {
            return Err(RoamError::CrossCircleRejected);
        }
        if !mac_ok {
            return Err(RoamError::InvalidAuth);
        }

        let mut session_id = [0u8; 16];
        session_id.copy_from_slice(&buf[15..31]);
        let seq = u64::from_be_bytes([
            buf[39], buf[40], buf[41], buf[42], buf[43], buf[44], buf[45], buf[46],
        ]);
        let mut nonce = [0u8; 16];
        nonce.copy_from_slice(&buf[47..63]);
        Ok(Self {
            kind,
            path_slot,
            circle_tag,
            session_id,
            migration_epoch,
            seq,
            nonce,
            payload: buf[ROAM_WIRE_HEADER_LEN..body_end].to_vec(),
        })
    }
}

fn compute_wire_mac(circle_key: &CircleRootKey, circle_id: &str, body: &[u8]) -> [u8; 32] {
    let mut auth_buf = Vec::with_capacity(ROAM_WIRE_MAC_DOMAIN.len() + body.len());
    auth_buf.extend_from_slice(ROAM_WIRE_MAC_DOMAIN);
    auth_buf.extend_from_slice(body);
    circle_key.authenticate_frame(circle_id, &auth_buf)
}

fn verify_wire_mac(
    circle_key: &CircleRootKey,
    circle_id: &str,
    body: &[u8],
    mac: &[u8; 32],
) -> bool {
    let mut auth_buf = Vec::with_capacity(ROAM_WIRE_MAC_DOMAIN.len() + body.len());
    auth_buf.extend_from_slice(ROAM_WIRE_MAC_DOMAIN);
    auth_buf.extend_from_slice(body);
    circle_key.verify_frame(circle_id, &auth_buf, mac)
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
    fn wire_roundtrip_tamper_and_cross_circle_fail_closed() {
        let k_personal = CircleRootKey::derive(&[0x11u8; 32], "personal", &[0x22u8; 32]);
        let k_work = CircleRootKey::derive(&[0x11u8; 32], "work", &[0x33u8; 32]);
        let frame = RoamWireFrame {
            kind: RoamFrameKind::MigrateInit,
            path_slot: RoamPathSlot::Direct,
            circle_tag: [0u8; 8],
            session_id: [0x84u8; 16],
            migration_epoch: 2,
            seq: 0,
            nonce: [0xABu8; 16],
            payload: b"hello".to_vec(),
        };
        let wire = frame.encode_signed(&k_personal, "personal").unwrap();
        let decoded = RoamWireFrame::decode_verified(&wire, &k_personal, "personal").unwrap();
        assert_eq!(decoded.kind, RoamFrameKind::MigrateInit);
        assert_eq!(decoded.migration_epoch, 2);
        assert_eq!(decoded.payload, b"hello");

        assert_eq!(
            RoamWireFrame::decode_verified(&wire, &k_work, "work"),
            Err(RoamError::CrossCircleRejected)
        );
        let mut tampered = wire;
        tampered[ROAM_WIRE_HEADER_LEN] ^= 0x01;
        assert_eq!(
            RoamWireFrame::decode_verified(&tampered, &k_personal, "personal"),
            Err(RoamError::InvalidAuth)
        );
    }
}
