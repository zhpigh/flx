//! ChaCha20-Poly1305 encrypted TCP relay client with 64-frame LRU anti-replay,
//! AEAD recipient/reflection binding, and domain-separated v2 handshake auth.

use std::collections::VecDeque;
use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

pub use crate::MeshLinkTruth;
use crate::pairing::{derive_routing_tag, derive_server_verifier};
pub use crate::relay_hub::{
    CTRL_MAGIC_ACK, CTRL_MAGIC_CONTROL, CTRL_MAGIC_PING, CTRL_MAGIC_PONG,
    DEFAULT_RESUME_GRACE_SECS, LocalMeshRelay, MAX_RELAY_FRAME_BYTES, RELAY_V2_MAGIC, RelayConfig,
    RelayStats,
};
use crate::replay::{ReplayError, ReplayWindowTable};
pub use crate::roaming::{LocalStunServer, probe_stun_reflexive_addr};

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
    replay_windows: ReplayWindowTable,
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

    /// Connect or resume via domain-separated `wire_auth` & `group_wire_auth` (never plaintext token).
    pub async fn connect_v2(
        relay_addr: SocketAddr,
        wire_auth: [u8; 32],
        group_wire_auth: [u8; 32],
        net_key: [u8; 32],
        last_acked_seq: u64,
    ) -> Result<Self, Error> {
        let my_tag = derive_routing_tag(&derive_server_verifier(&wire_auth));
        Self::connect_v2_with_claimed_tag(
            relay_addr,
            my_tag,
            wire_auth,
            group_wire_auth,
            net_key,
            last_acked_seq,
        )
        .await
    }

    /// Low-level v2 connect with an explicit `claimed_tag` (used for anti-hijacking negative tests).
    pub async fn connect_v2_with_claimed_tag(
        relay_addr: SocketAddr,
        claimed_tag: [u8; 8],
        wire_auth: [u8; 32],
        group_wire_auth: [u8; 32],
        net_key: [u8; 32],
        last_acked_seq: u64,
    ) -> Result<Self, Error> {
        let ack = last_acked_seq.to_be_bytes();
        let hs = [
            &RELAY_V2_MAGIC[..],
            &claimed_tag,
            &wire_auth,
            &group_wire_auth,
            &ack,
        ]
        .concat();
        Self::connect_with_handshake(relay_addr, claimed_tag, net_key, &hs).await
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
            replay_windows: ReplayWindowTable::default(),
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

    /// Seal a data frame into wire bytes without sending (useful for wire-level security tests).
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
        let (len, seq) = (12u32.to_be_bytes(), acked_seq.to_be_bytes());
        self.stream
            .write_all(&[len.as_slice(), &CTRL_MAGIC_ACK, &seq].concat())
            .await
    }

    /// Send a priority `PING` on the control channel and measure `PONG` RTT.
    pub async fn ping(&mut self, wait: Duration) -> Result<Duration, Error> {
        let mut nonce = [0u8; 8];
        getrandom::fill(&mut nonce).map_err(|_| Error::other("csprng failure"))?;
        let started = Instant::now();
        let (len, ts) = (20u32.to_be_bytes(), 0u64.to_be_bytes());
        self.stream
            .write_all(&[len.as_slice(), &CTRL_MAGIC_PING, &nonce, &ts].concat())
            .await?;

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
        let deadline = Instant::now() + wait;
        loop {
            if let Some(item) = self.pending_data.pop_front() {
                return Ok(item);
            }
            let rem = remaining(deadline, "relay recv timed out")?;
            match self.read_and_decode_one(rem).await? {
                DecodedWire::Data(src, plain) => return Ok((src, plain)),
                DecodedWire::Control(s, q, p) => self.pending_control.push_back((s, q, p)),
                DecodedWire::Pong(_) => {}
            }
        }
    }

    pub async fn recv_control_encrypted(
        &mut self,
        wait: Duration,
    ) -> Result<([u8; 8], u64, Vec<u8>), Error> {
        let deadline = Instant::now() + wait;
        loop {
            if let Some(item) = self.pending_control.pop_front() {
                return Ok(item);
            }
            let rem = remaining(deadline, "relay control recv timed out")?;
            match self.read_and_decode_one(rem).await? {
                DecodedWire::Control(src, seq, plain) => return Ok((src, seq, plain)),
                DecodedWire::Data(s, p) => self.pending_data.push_back((s, p)),
                DecodedWire::Pong(_) => {}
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
            let (dst, src) = (copy_arr::<8>(&body[4..12]), copy_arr::<8>(&body[20..28]));
            self.verify_peer_binding(dst, src)?;
            let ctrl_seq = u64::from_be_bytes(copy_arr::<8>(&body[12..20]));
            let plain = self.aead_open_with_replay(
                src,
                copy_arr::<12>(&body[28..40]),
                &body[0..28],
                &body[40..],
            )?;
            return Ok(DecodedWire::Control(src, ctrl_seq, plain));
        }
        if body_len < 44 {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "invalid relay data frame length",
            ));
        }
        let (dst, src) = (copy_arr::<8>(&body[0..8]), copy_arr::<8>(&body[8..16]));
        self.verify_peer_binding(dst, src)?;
        let plain = self.aead_open_with_replay(
            src,
            copy_arr::<12>(&body[16..28]),
            &body[0..16],
            &body[28..],
        )?;
        Ok(DecodedWire::Data(src, plain))
    }

    /// P1-3: Reject frames reflected back from self or redirected from another recipient.
    fn verify_peer_binding(&self, dst_tag: [u8; 8], src_tag: [u8; 8]) -> Result<(), Error> {
        if dst_tag != self.my_tag {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                "relay recipient mismatch",
            ));
        }
        if src_tag == self.my_tag {
            return Err(Error::new(
                ErrorKind::PermissionDenied,
                "relay reflection rejected",
            ));
        }
        Ok(())
    }

    fn next_nonce(&mut self) -> Result<(u64, [u8; 12]), Error> {
        if self.seq == u64::MAX {
            return Err(Error::other("relay nonce counter exhausted"));
        }
        let seq = self.seq;
        self.seq += 1;
        let mut nonce = [0u8; 12];
        nonce[..4].copy_from_slice(&self.session_salt);
        nonce[4..12].copy_from_slice(&seq.to_be_bytes());
        Ok((seq, nonce))
    }

    fn aead_key(&self) -> Result<LessSafeKey, Error> {
        let ub = UnboundKey::new(&CHACHA20_POLY1305, &self.net_key)
            .map_err(|_| Error::other("aead key error"))?;
        Ok(LessSafeKey::new(ub))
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
        let key_id = (src_tag, copy_arr::<4>(&nonce[..4]));
        let seq = u64::from_be_bytes(copy_arr::<8>(&nonce[4..12]));
        self.replay_windows
            .check(key_id, seq)
            .map_err(replay_io_error)?;

        let mut ct = ciphertext.to_vec();
        let plain = self
            .aead_key()?
            .open_in_place(Nonce::assume_unique_for_key(nonce), Aad::from(aad), &mut ct)
            .map_err(|_| Error::new(ErrorKind::PermissionDenied, "relay AEAD auth failed"))?
            .to_vec();
        self.replay_windows.commit(key_id, seq);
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
