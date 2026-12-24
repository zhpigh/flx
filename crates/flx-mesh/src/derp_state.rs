//! Wire protocol codec, quotas, rate-limiter, E2EE helpers, and state definitions
//! for the lightweight stateless DERP-equivalent relay engine (`MeshRelayServer`).

use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use serde::{Deserialize, Serialize};

/// 5-byte magic prefix for DERP-equivalent control/data frames (`FLXD1`).
pub const DERP_MAGIC: [u8; 5] = *b"FLXD1";
/// Maximum total wire frame payload bytes (64 KiB).
pub const MAX_DERP_FRAME_BYTES: usize = 65_536;

const KIND_REGISTER: u8 = 0x01;
const KIND_REGISTER_ACK: u8 = 0x02;
const KIND_SEND_PACKET: u8 = 0x03;
const KIND_RECV_PACKET: u8 = 0x04;
const KIND_KEEP_ALIVE: u8 = 0x05;
const KIND_KEEP_ALIVE_ACK: u8 = 0x06;
const KIND_PEER_GONE: u8 = 0x07;
const KIND_QUOTA_EXCEEDED: u8 = 0x08;
const KIND_AUTH_CHALLENGE: u8 = 0x09;
const KIND_REGISTER_AUTH: u8 = 0x0A;

/// Client state machine for `DerpRelayClient`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DerpClientState {
    Disconnected,
    Registering,
    Ready,
    Throttled,
    Closed,
}

/// Wire frame exchanged between `DerpRelayClient` and `MeshRelayServer`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DerpFrame {
    Register {
        peer_key: [u8; 32],
        region_id: u16,
    },
    RegisterAck {
        accepted: bool,
        server_region_id: u16,
        reason_code: u8,
    },
    SendPacket {
        dst_peer: [u8; 32],
        ciphertext: Vec<u8>,
    },
    RecvPacket {
        src_peer: [u8; 32],
        ciphertext: Vec<u8>,
    },
    KeepAlive {
        nonce: [u8; 8],
    },
    KeepAliveAck {
        nonce: [u8; 8],
    },
    PeerGone {
        peer_key: [u8; 32],
    },
    QuotaExceeded {
        retry_after_ms: u32,
    },
    AuthChallenge {
        server_region_id: u16,
        challenge: [u8; 32],
    },
    RegisterAuth {
        peer_key: [u8; 32],
        region_id: u16,
        signer_pubkey: [u8; 32],
        signature: [u8; 64],
    },
}

impl DerpFrame {
    /// Encode as `[u32 be body_len][5-byte magic][u8 kind][payload]`.
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        let mut body = Vec::with_capacity(48);
        body.extend_from_slice(&DERP_MAGIC);
        match self {
            Self::Register {
                peer_key,
                region_id,
            } => {
                body.push(KIND_REGISTER);
                body.extend_from_slice(peer_key);
                body.extend_from_slice(&region_id.to_be_bytes());
            }
            Self::RegisterAck {
                accepted,
                server_region_id,
                reason_code,
            } => {
                body.push(KIND_REGISTER_ACK);
                body.push(u8::from(*accepted));
                body.extend_from_slice(&server_region_id.to_be_bytes());
                body.push(*reason_code);
            }
            Self::SendPacket {
                dst_peer,
                ciphertext,
            } => {
                body.push(KIND_SEND_PACKET);
                body.extend_from_slice(dst_peer);
                body.extend_from_slice(ciphertext);
            }
            Self::RecvPacket {
                src_peer,
                ciphertext,
            } => {
                body.push(KIND_RECV_PACKET);
                body.extend_from_slice(src_peer);
                body.extend_from_slice(ciphertext);
            }
            Self::KeepAlive { nonce } => {
                body.push(KIND_KEEP_ALIVE);
                body.extend_from_slice(nonce);
            }
            Self::KeepAliveAck { nonce } => {
                body.push(KIND_KEEP_ALIVE_ACK);
                body.extend_from_slice(nonce);
            }
            Self::PeerGone { peer_key } => {
                body.push(KIND_PEER_GONE);
                body.extend_from_slice(peer_key);
            }
            Self::QuotaExceeded { retry_after_ms } => {
                body.push(KIND_QUOTA_EXCEEDED);
                body.extend_from_slice(&retry_after_ms.to_be_bytes());
            }
            Self::AuthChallenge {
                server_region_id,
                challenge,
            } => {
                body.push(KIND_AUTH_CHALLENGE);
                body.extend_from_slice(&server_region_id.to_be_bytes());
                body.extend_from_slice(challenge);
            }
            Self::RegisterAuth {
                peer_key,
                region_id,
                signer_pubkey,
                signature,
            } => {
                body.push(KIND_REGISTER_AUTH);
                body.extend_from_slice(peer_key);
                body.extend_from_slice(&region_id.to_be_bytes());
                body.extend_from_slice(signer_pubkey);
                body.extend_from_slice(signature);
            }
        }
        if body.len() > MAX_DERP_FRAME_BYTES {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "DERP frame exceeds maximum size",
            ));
        }
        let mut wire = Vec::with_capacity(4 + body.len());
        wire.extend_from_slice(&(body.len() as u32).to_be_bytes());
        wire.extend_from_slice(&body);
        Ok(wire)
    }

    /// Decode a DERP body (without the 4-byte length prefix).
    pub fn decode_body(body: &[u8]) -> Result<Self, Error> {
        if body.len() < 6 || body.len() > MAX_DERP_FRAME_BYTES || body[0..5] != DERP_MAGIC {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "invalid DERP frame magic or size",
            ));
        }
        let kind = body[5];
        let p = &body[6..];
        match kind {
            KIND_REGISTER if p.len() == 34 => Ok(Self::Register {
                peer_key: copy_32(&p[0..32]),
                region_id: u16::from_be_bytes([p[32], p[33]]),
            }),
            KIND_REGISTER_ACK if p.len() == 4 => Ok(Self::RegisterAck {
                accepted: p[0] != 0,
                server_region_id: u16::from_be_bytes([p[1], p[2]]),
                reason_code: p[3],
            }),
            KIND_SEND_PACKET if p.len() >= 32 => Ok(Self::SendPacket {
                dst_peer: copy_32(&p[0..32]),
                ciphertext: p[32..].to_vec(),
            }),
            KIND_RECV_PACKET if p.len() >= 32 => Ok(Self::RecvPacket {
                src_peer: copy_32(&p[0..32]),
                ciphertext: p[32..].to_vec(),
            }),
            KIND_KEEP_ALIVE if p.len() == 8 => Ok(Self::KeepAlive {
                nonce: copy_8(&p[0..8]),
            }),
            KIND_KEEP_ALIVE_ACK if p.len() == 8 => Ok(Self::KeepAliveAck {
                nonce: copy_8(&p[0..8]),
            }),
            KIND_PEER_GONE if p.len() == 32 => Ok(Self::PeerGone {
                peer_key: copy_32(&p[0..32]),
            }),
            KIND_QUOTA_EXCEEDED if p.len() == 4 => Ok(Self::QuotaExceeded {
                retry_after_ms: u32::from_be_bytes([p[0], p[1], p[2], p[3]]),
            }),
            KIND_AUTH_CHALLENGE if p.len() == 34 => Ok(Self::AuthChallenge {
                server_region_id: u16::from_be_bytes([p[0], p[1]]),
                challenge: copy_32(&p[2..34]),
            }),
            KIND_REGISTER_AUTH if p.len() == 130 => {
                let mut sig = [0u8; 64];
                sig.copy_from_slice(&p[66..130]);
                Ok(Self::RegisterAuth {
                    peer_key: copy_32(&p[0..32]),
                    region_id: u16::from_be_bytes([p[32], p[33]]),
                    signer_pubkey: copy_32(&p[34..66]),
                    signature: sig,
                })
            }
            _ => Err(Error::new(
                ErrorKind::InvalidData,
                "unsupported or malformed DERP frame",
            )),
        }
    }
}

/// Seal a peer-to-peer plaintext payload with ChaCha20-Poly1305 before handing it to DERP.
/// Returns `[12-byte nonce][ciphertext + 16-byte tag]` so the DERP server sees zero plaintext.
pub fn seal_derp_payload(
    src_peer: &[u8; 32],
    dst_peer: &[u8; 32],
    e2ee_key: &[u8; 32],
    nonce: [u8; 12],
    plaintext: &[u8],
) -> Result<Vec<u8>, Error> {
    let aad = build_derp_aad(src_peer, dst_peer);
    let ub = UnboundKey::new(&CHACHA20_POLY1305, e2ee_key)
        .map_err(|_| Error::other("invalid DERP E2EE key"))?;
    let key = LessSafeKey::new(ub);
    let mut ct = plaintext.to_vec();
    key.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce),
        Aad::from(&aad),
        &mut ct,
    )
    .map_err(|_| Error::other("DERP E2EE seal failed"))?;
    let mut out = Vec::with_capacity(12 + ct.len());
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    Ok(out)
}

/// Open a DERP-forwarded E2EE ciphertext blob at the receiving peer.
pub fn open_derp_payload(
    src_peer: &[u8; 32],
    dst_peer: &[u8; 32],
    e2ee_key: &[u8; 32],
    blob: &[u8],
) -> Result<Vec<u8>, Error> {
    if blob.len() < 28 {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "truncated DERP ciphertext blob",
        ));
    }
    let mut nonce = [0u8; 12];
    nonce.copy_from_slice(&blob[0..12]);
    let aad = build_derp_aad(src_peer, dst_peer);
    let ub = UnboundKey::new(&CHACHA20_POLY1305, e2ee_key)
        .map_err(|_| Error::other("invalid DERP E2EE key"))?;
    let key = LessSafeKey::new(ub);
    let mut ct = blob[12..].to_vec();
    let plain = key
        .open_in_place(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(&aad),
            &mut ct,
        )
        .map_err(|_| Error::new(ErrorKind::PermissionDenied, "DERP E2EE auth failed"))?;
    Ok(plain.to_vec())
}

/// Configuration for the lightweight stateless DERP-equivalent `MeshRelayServer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeshRelayServerConfig {
    pub listen_addr: SocketAddr,
    pub region_id: u16,
    pub max_total_peers: usize,
    pub max_conns_per_ip: usize,
    pub max_packets_per_sec_per_peer: u32,
    pub max_bytes_per_sec_per_peer: u64,
    pub idle_timeout: Duration,
    pub handshake_timeout: Duration,
    pub per_peer_queue_cap: usize,
    pub max_frame_bytes: usize,
    pub require_self_signed_peer_key: bool,
}

impl MeshRelayServerConfig {
    pub fn loopback() -> Self {
        Self {
            listen_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
            region_id: 1,
            max_total_peers: 1024,
            max_conns_per_ip: 16,
            max_packets_per_sec_per_peer: 500,
            max_bytes_per_sec_per_peer: 4 * 1024 * 1024,
            idle_timeout: Duration::from_secs(60),
            handshake_timeout: Duration::from_secs(5),
            per_peer_queue_cap: 64,
            max_frame_bytes: MAX_DERP_FRAME_BYTES,
            require_self_signed_peer_key: false,
        }
    }
}

/// Live telemetry snapshot for `MeshRelayServer`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeshRelayServerStats {
    pub active_peers: usize,
    pub total_connections: u64,
    pub rejected_conn_quota: u64,
    pub forwarded_packets: u64,
    pub forwarded_bytes: u64,
    pub dropped_rate_limited: u64,
    pub dropped_unknown_peer: u64,
    pub dropped_slow_consumer: u64,
    pub reaped_idle_peers: u64,
}

/// Per-peer 1-second tumbling window packet & byte rate limiter.
#[derive(Debug, Clone)]
pub(crate) struct PeerRateLimiter {
    window_start: Instant,
    packets: u32,
    bytes: u64,
}

impl PeerRateLimiter {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            window_start: now,
            packets: 0,
            bytes: 0,
        }
    }

    pub(crate) fn try_consume(
        &mut self,
        byte_len: u64,
        now: Instant,
        max_packets: u32,
        max_bytes: u64,
    ) -> Result<(), u32> {
        let elapsed = now.duration_since(self.window_start);
        if elapsed >= Duration::from_secs(1) {
            self.window_start = now;
            self.packets = 0;
            self.bytes = 0;
        }
        if self.packets >= max_packets || self.bytes.saturating_add(byte_len) > max_bytes {
            let rem_ms = Duration::from_secs(1)
                .saturating_sub(elapsed)
                .as_millis()
                .max(1) as u32;
            return Err(rem_ms);
        }
        self.packets += 1;
        self.bytes = self.bytes.saturating_add(byte_len);
        Ok(())
    }
}

fn build_derp_aad(src_peer: &[u8; 32], dst_peer: &[u8; 32]) -> Vec<u8> {
    let mut aad = Vec::with_capacity(14 + 64);
    aad.extend_from_slice(b"flx-derp-e2ee:");
    aad.extend_from_slice(src_peer);
    aad.extend_from_slice(dst_peer);
    aad
}

fn copy_32(s: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    out.copy_from_slice(&s[..32]);
    out
}

fn copy_8(s: &[u8]) -> [u8; 8] {
    let mut out = [0u8; 8];
    out.copy_from_slice(&s[..8]);
    out
}
