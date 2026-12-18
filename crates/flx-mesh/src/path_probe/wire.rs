//! Compact fixed-length wire framing for nonce-verified UDP loopback/LAN RTT probes.

use thiserror::Error;

/// 4-byte wire magic for `UdpProbePacket`.
pub const UDP_PROBE_MAGIC: [u8; 4] = *b"FLXP";
/// Fixed wire size: `magic(4) + kind(1) + seq(8) + nonce(16) + sent_at_us(8) = 37` bytes.
pub const UDP_PROBE_PACKET_LEN: usize = 37;

/// Probe wire frame kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum UdpProbeKind {
    Ping = 0x01,
    Pong = 0x02,
}

impl UdpProbeKind {
    fn from_u8(raw: u8) -> Option<Self> {
        match raw {
            0x01 => Some(Self::Ping),
            0x02 => Some(Self::Pong),
            _ => None,
        }
    }
}

/// Errors emitted by UDP path probing and path-switching control queues.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum PathProbeError {
    #[error("malformed UDP probe packet: {0}")]
    MalformedPacket(&'static str),
    #[error("UDP probe timed out waiting for matching pong")]
    Timeout,
    #[error("UDP probe nonce or timestamp mismatch")]
    NonceMismatch,
    #[error("replayed UDP probe sequence {seq} rejected")]
    ReplayDetected { seq: u64 },
    #[error("CSPRNG failure generating probe nonce")]
    RngFailure,
    #[error("UDP socket I/O error: {0}")]
    Io(String),
    #[error("reliable control frame queue full (cap {cap})")]
    ControlQueueFull { cap: usize },
}

/// Nonce- and timestamp-bearing UDP probe packet preventing spoofing and replay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UdpProbePacket {
    pub kind: UdpProbeKind,
    pub seq: u64,
    pub nonce: [u8; 16],
    pub sent_at_us: u64,
}

impl UdpProbePacket {
    pub const fn ping(seq: u64, nonce: [u8; 16], sent_at_us: u64) -> Self {
        Self {
            kind: UdpProbeKind::Ping,
            seq,
            nonce,
            sent_at_us,
        }
    }

    pub const fn pong_for(&self) -> Self {
        Self {
            kind: UdpProbeKind::Pong,
            seq: self.seq,
            nonce: self.nonce,
            sent_at_us: self.sent_at_us,
        }
    }

    pub fn encode(&self) -> [u8; UDP_PROBE_PACKET_LEN] {
        let mut out = [0u8; UDP_PROBE_PACKET_LEN];
        out[0..4].copy_from_slice(&UDP_PROBE_MAGIC);
        out[4] = self.kind as u8;
        out[5..13].copy_from_slice(&self.seq.to_be_bytes());
        out[13..29].copy_from_slice(&self.nonce);
        out[29..37].copy_from_slice(&self.sent_at_us.to_be_bytes());
        out
    }

    pub fn decode(buf: &[u8]) -> Result<Self, PathProbeError> {
        if buf.len() != UDP_PROBE_PACKET_LEN {
            return Err(PathProbeError::MalformedPacket("invalid packet length"));
        }
        if buf[0..4] != UDP_PROBE_MAGIC {
            return Err(PathProbeError::MalformedPacket("invalid magic"));
        }
        let kind = UdpProbeKind::from_u8(buf[4])
            .ok_or(PathProbeError::MalformedPacket("unknown probe kind"))?;
        let seq = u64::from_be_bytes([
            buf[5], buf[6], buf[7], buf[8], buf[9], buf[10], buf[11], buf[12],
        ]);
        if seq == 0 {
            return Err(PathProbeError::MalformedPacket("zero sequence number"));
        }
        let mut nonce = [0u8; 16];
        nonce.copy_from_slice(&buf[13..29]);
        let sent_at_us = u64::from_be_bytes([
            buf[29], buf[30], buf[31], buf[32], buf[33], buf[34], buf[35], buf[36],
        ]);
        Ok(Self {
            kind,
            seq,
            nonce,
            sent_at_us,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_roundtrip_and_malformed_rejection() {
        let nonce = [0x5Au8; 16];
        let ping = UdpProbePacket::ping(42, nonce, 123_456);
        let wire = ping.encode();
        assert_eq!(wire.len(), UDP_PROBE_PACKET_LEN);
        assert_eq!(UdpProbePacket::decode(&wire).unwrap(), ping);

        let pong = ping.pong_for();
        assert_eq!(UdpProbePacket::decode(&pong.encode()).unwrap(), pong);

        assert!(matches!(
            UdpProbePacket::decode(&wire[..10]),
            Err(PathProbeError::MalformedPacket(_))
        ));
        let mut bad_magic = wire;
        bad_magic[0] = b'X';
        assert!(matches!(
            UdpProbePacket::decode(&bad_magic),
            Err(PathProbeError::MalformedPacket(_))
        ));
        let mut zero_seq = wire;
        zero_seq[5..13].fill(0);
        assert!(matches!(
            UdpProbePacket::decode(&zero_seq),
            Err(PathProbeError::MalformedPacket(_))
        ));
    }
}
