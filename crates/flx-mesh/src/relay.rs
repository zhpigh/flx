//! ChaCha20-Poly1305 encrypted TCP relay client with 64-frame anti-replay & priority control.
//!
//! Combines:
//! - Fresh 4-byte CSPRNG `session_salt` per connection (prevents AEAD nonce reuse on reconnect, L-012)
//! - Per-`(src_tag, session_salt)` 64-frame sliding `ReplayWindow` checked pre-AEAD, committed post-auth
//! - Priority `PING`/`PONG` heartbeat RTT probe and AEAD-protected resumable `CONTROL` frames (`FLXC`)

use std::collections::{HashMap, VecDeque};
use std::io::{Error, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

pub use crate::MeshLinkTruth;
pub use crate::relay_hub::{
    CTRL_MAGIC_ACK, CTRL_MAGIC_CONTROL, CTRL_MAGIC_PING, CTRL_MAGIC_PONG,
    DEFAULT_RESUME_GRACE_SECS, LocalMeshRelay, MAX_RELAY_FRAME_BYTES, RELAY_V2_MAGIC,
};
use crate::replay::{ReplayError, ReplayWindow};
pub use crate::roaming::{LocalStunServer, probe_stun_reflexive_addr};

const MAX_REPLAY_WINDOWS: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RelayConfig {
    pub listen_addr: SocketAddr,
    pub resume_grace: Duration,
    pub data_queue_cap: usize,
    pub resume_cache_cap: usize,
}

impl RelayConfig {
    pub fn loopback() -> Self {
        Self::new(
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
            Duration::from_secs(DEFAULT_RESUME_GRACE_SECS),
        )
    }

    pub fn new(listen_addr: SocketAddr, resume_grace: Duration) -> Self {
        Self {
            listen_addr,
            resume_grace,
            data_queue_cap: 64,
            resume_cache_cap: 64,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RelayStats {
    pub active_peers: usize,
    pub dormant_sessions: usize,
    pub resumed_sessions: u64,
    pub expired_sessions: u64,
    pub dropped_slow_frames: u64,
    pub pongs_sent: u64,
}

enum DecodedWire {
    Pong([u8; 8]),
    Data([u8; 8], Vec<u8>),
    Control([u8; 8], u64, Vec<u8>),
}

/// Authenticated ChaCha20-Poly1305 client for `LocalMeshRelay`.
#[derive(Debug)]
pub struct MeshRelayClient {
    my_tag: [u8; 8],
    net_key: [u8; 32],
    session_salt: [u8; 4],
    stream: TcpStream,
    seq: u64,
    replay_windows: HashMap<([u8; 8], [u8; 4]), ReplayWindow>,
    pending_data: VecDeque<([u8; 8], Vec<u8>)>,
    pending_control: VecDeque<([u8; 8], u64, Vec<u8>)>,
}

impl MeshRelayClient {
    pub async fn connect(
        relay_addr: SocketAddr,
        my_tag: [u8; 8],
        net_key: [u8; 32],
    ) -> Result<Self, Error> {
        Self::connect_with_handshake(relay_addr, my_tag, net_key, &my_tag).await
    }

    /// Connect or resume using SHA-256 `token_hash` (never plaintext token) and `last_acked_seq`.
    pub async fn connect_v2(
        relay_addr: SocketAddr,
        token_hash: [u8; 32],
        net_key: [u8; 32],
        last_acked_seq: u64,
    ) -> Result<Self, Error> {
        let mut hs = Vec::with_capacity(48);
        hs.extend_from_slice(&RELAY_V2_MAGIC);
        hs.extend_from_slice(&token_hash);
        hs.extend_from_slice(&last_acked_seq.to_be_bytes());
        Self::connect_with_handshake(relay_addr, copy_arr::<8>(&token_hash[..8]), net_key, &hs)
            .await
    }

    async fn connect_with_handshake(
        relay_addr: SocketAddr,
        my_tag: [u8; 8],
        net_key: [u8; 32],
        handshake: &[u8],
    ) -> Result<Self, Error> {
        let mut session_salt = [0u8; 4];
        getrandom::fill(&mut session_salt).map_err(|_| Error::other("csprng failure"))?;
        let mut stream = TcpStream::connect(relay_addr).await?;
        let _ = stream.set_nodelay(true);
        stream.write_all(handshake).await?;
        Ok(Self {
            my_tag,
            net_key,
            session_salt,
            stream,
            seq: 1,
            replay_windows: HashMap::new(),
            pending_data: VecDeque::new(),
            pending_control: VecDeque::new(),
        })
    }

    pub fn my_tag(&self) -> [u8; 8] {
        self.my_tag
    }

    pub fn session_salt(&self) -> [u8; 4] {
        self.session_salt
    }

    /// Seal a data frame into wire bytes without sending (useful for wire-level replay/reorder tests).
    pub fn seal_data_wire(
        &mut self,
        dst_tag: [u8; 8],
        plaintext: &[u8],
    ) -> Result<(u64, Vec<u8>), Error> {
        let aad = [dst_tag.as_slice(), &self.my_tag].concat();
        self.seal_wire_with_aad(&aad, plaintext)
    }

    pub async fn send_raw_wire(&mut self, wire: &[u8]) -> Result<(), Error> {
        self.stream.write_all(wire).await
    }

    pub async fn send_encrypted(
        &mut self,
        dst_tag: [u8; 8],
        plaintext: &[u8],
    ) -> Result<(), Error> {
        let (_, wire) = self.seal_data_wire(dst_tag, plaintext)?;
        self.stream.write_all(&wire).await
    }

    /// Send an E2E AEAD-encrypted high-priority resumable control frame (`FLXC`).
    pub async fn send_control_encrypted(
        &mut self,
        dst_tag: [u8; 8],
        ctrl_seq: u64,
        plaintext: &[u8],
    ) -> Result<(), Error> {
        let seq_b = ctrl_seq.to_be_bytes();
        let aad = [
            CTRL_MAGIC_CONTROL.as_slice(),
            &dst_tag,
            &seq_b,
            &self.my_tag,
        ]
        .concat();
        let (_, wire) = self.seal_wire_with_aad(&aad, plaintext)?;
        self.stream.write_all(&wire).await
    }

    fn seal_wire_with_aad(
        &mut self,
        aad: &[u8],
        plaintext: &[u8],
    ) -> Result<(u64, Vec<u8>), Error> {
        if plaintext.len() > MAX_RELAY_FRAME_BYTES - 80 {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "relay payload too large",
            ));
        }
        let (seq, nonce) = self.next_nonce()?;
        let ct = self.aead_seal(nonce, aad, plaintext)?;
        let body_len = aad
            .len()
            .checked_add(12)
            .and_then(|v| v.checked_add(ct.len()))
            .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "relay length overflow"))?;
        let len_b = (body_len as u32).to_be_bytes();
        Ok((seq, [len_b.as_slice(), aad, &nonce, &ct].concat()))
    }

    /// Acknowledge control frames up to `acked_seq` so the relay trims its resume cache.
    pub async fn ack_control(&mut self, acked_seq: u64) -> Result<(), Error> {
        let wire = [
            &12u32.to_be_bytes()[..],
            &CTRL_MAGIC_ACK,
            &acked_seq.to_be_bytes(),
        ]
        .concat();
        self.stream.write_all(&wire).await
    }

    /// Send a priority `PING` on the control channel and measure `PONG` RTT.
    pub async fn ping(&mut self, wait: Duration) -> Result<Duration, Error> {
        let mut nonce = [0u8; 8];
        getrandom::fill(&mut nonce).map_err(|_| Error::other("csprng failure"))?;
        let started = Instant::now();
        let wire = [
            &20u32.to_be_bytes()[..],
            &CTRL_MAGIC_PING,
            &nonce,
            &0u64.to_be_bytes(),
        ]
        .concat();
        self.stream.write_all(&wire).await?;

        let deadline = started + wait;
        loop {
            let rem = remaining(deadline, "relay ping timed out")?;
            match self.read_and_decode_one(rem).await? {
                DecodedWire::Pong(reply) if reply == nonce => return Ok(started.elapsed()),
                DecodedWire::Pong(_) => continue,
                DecodedWire::Data(src, plain) => self.pending_data.push_back((src, plain)),
                DecodedWire::Control(src, seq, plain) => {
                    self.pending_control.push_back((src, seq, plain));
                }
            }
        }
    }

    pub async fn recv_encrypted(&mut self, wait: Duration) -> Result<([u8; 8], Vec<u8>), Error> {
        if let Some(item) = self.pending_data.pop_front() {
            return Ok(item);
        }
        let deadline = Instant::now() + wait;
        loop {
            let rem = remaining(deadline, "relay recv timed out")?;
            match self.read_and_decode_one(rem).await? {
                DecodedWire::Data(src, plain) => return Ok((src, plain)),
                DecodedWire::Control(src, seq, plain) => {
                    self.pending_control.push_back((src, seq, plain));
                }
                DecodedWire::Pong(_) => continue,
            }
        }
    }

    pub async fn recv_control_encrypted(
        &mut self,
        wait: Duration,
    ) -> Result<([u8; 8], u64, Vec<u8>), Error> {
        if let Some(item) = self.pending_control.pop_front() {
            return Ok(item);
        }
        let deadline = Instant::now() + wait;
        loop {
            let rem = remaining(deadline, "relay control recv timed out")?;
            match self.read_and_decode_one(rem).await? {
                DecodedWire::Control(src, seq, plain) => return Ok((src, seq, plain)),
                DecodedWire::Data(src, plain) => self.pending_data.push_back((src, plain)),
                DecodedWire::Pong(_) => continue,
            }
        }
    }

    async fn read_and_decode_one(&mut self, wait: Duration) -> Result<DecodedWire, Error> {
        let mut len_buf = [0u8; 4];
        timeout(wait, self.stream.read_exact(&mut len_buf))
            .await
            .map_err(|_| Error::new(ErrorKind::TimedOut, "relay recv timed out"))??;
        let body_len = u32::from_be_bytes(len_buf) as usize;
        if !(20..=MAX_RELAY_FRAME_BYTES).contains(&body_len) {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "invalid relay frame length",
            ));
        }
        let mut body = vec![0u8; body_len];
        timeout(wait, self.stream.read_exact(&mut body))
            .await
            .map_err(|_| Error::new(ErrorKind::TimedOut, "relay body timed out"))??;

        if body_len == 20 && body[0..4] == CTRL_MAGIC_PONG {
            return Ok(DecodedWire::Pong(copy_arr::<8>(&body[4..12])));
        }
        if body_len >= 56 && body[0..4] == CTRL_MAGIC_CONTROL {
            let ctrl_seq = u64::from_be_bytes(copy_arr::<8>(&body[12..20]));
            let src_tag = copy_arr::<8>(&body[20..28]);
            let nonce = copy_arr::<12>(&body[28..40]);
            let plain = self.aead_open_with_replay(src_tag, nonce, &body[0..28], &body[40..])?;
            return Ok(DecodedWire::Control(src_tag, ctrl_seq, plain));
        }
        if body_len < 44 {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "invalid relay data frame length",
            ));
        }
        let src_tag = copy_arr::<8>(&body[8..16]);
        let nonce = copy_arr::<12>(&body[16..28]);
        let plain = self.aead_open_with_replay(src_tag, nonce, &body[0..16], &body[28..])?;
        Ok(DecodedWire::Data(src_tag, plain))
    }

    fn next_nonce(&mut self) -> Result<(u64, [u8; 12]), Error> {
        if self.seq == u64::MAX {
            return Err(Error::other(
                "relay session nonce counter exhausted; reconnect required",
            ));
        }
        let seq = self.seq;
        self.seq += 1;
        let mut nonce_bytes = [0u8; 12];
        nonce_bytes[..4].copy_from_slice(&self.session_salt);
        nonce_bytes[4..12].copy_from_slice(&seq.to_be_bytes());
        Ok((seq, nonce_bytes))
    }

    fn aead_key(&self) -> Result<LessSafeKey, Error> {
        Ok(LessSafeKey::new(
            UnboundKey::new(&CHACHA20_POLY1305, &self.net_key)
                .map_err(|_| Error::other("aead key error"))?,
        ))
    }

    fn aead_seal(&self, nonce: [u8; 12], aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, Error> {
        let mut ct = plaintext.to_vec();
        self.aead_key()?
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(aad), &mut ct)
            .map_err(|_| Error::other("aead seal error"))?;
        Ok(ct)
    }

    fn aead_open_with_replay(
        &mut self,
        src_tag: [u8; 8],
        nonce: [u8; 12],
        aad: &[u8],
        ciphertext: &[u8],
    ) -> Result<Vec<u8>, Error> {
        let salt = copy_arr::<4>(&nonce[..4]);
        let seq = u64::from_be_bytes(copy_arr::<8>(&nonce[4..12]));
        if let Some(win) = self.replay_windows.get(&(src_tag, salt)) {
            win.check(seq).map_err(replay_io_error)?;
        } else if seq == 0 {
            return Err(replay_io_error(ReplayError::ZeroSequence));
        }

        let mut ct = ciphertext.to_vec();
        let plain = self
            .aead_key()?
            .open_in_place(Nonce::assume_unique_for_key(nonce), Aad::from(aad), &mut ct)
            .map_err(|_| Error::new(ErrorKind::PermissionDenied, "relay AEAD auth failed"))?
            .to_vec();

        if self.replay_windows.len() >= MAX_REPLAY_WINDOWS
            && !self.replay_windows.contains_key(&(src_tag, salt))
        {
            self.replay_windows.clear();
        }
        self.replay_windows
            .entry((src_tag, salt))
            .or_default()
            .commit(seq);
        Ok(plain)
    }
}

fn copy_arr<const N: usize>(slice: &[u8]) -> [u8; N] {
    let mut out = [0u8; N];
    out.copy_from_slice(&slice[..N]);
    out
}

fn remaining(deadline: Instant, msg: &'static str) -> Result<Duration, Error> {
    deadline
        .checked_duration_since(Instant::now())
        .ok_or_else(|| Error::new(ErrorKind::TimedOut, msg))
}

fn replay_io_error(err: ReplayError) -> Error {
    Error::new(ErrorKind::PermissionDenied, err.to_string())
}
