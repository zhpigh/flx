//! Async TCP client state machine for the lightweight DERP-equivalent `MeshRelayServer`.

use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use ring::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::time::timeout;
use zeroize::Zeroize;

use crate::derp_state::{
    DERP_MAGIC, DerpClientState, DerpFrame, MAX_DERP_FRAME_BYTES, open_derp_payload,
    seal_derp_payload,
};
use crate::identity::PeerIdentity;

pub(crate) fn build_derp_auth_payload(
    region_id: u16,
    challenge: &[u8; 32],
    peer_key: &[u8; 32],
) -> [u8; 71] {
    let mut msg = [0u8; 71];
    msg[0..5].copy_from_slice(&DERP_MAGIC);
    msg[5..7].copy_from_slice(&region_id.to_be_bytes());
    msg[7..39].copy_from_slice(challenge);
    msg[39..71].copy_from_slice(peer_key);
    msg
}

pub(crate) fn verify_derp_auth_sig(
    signer_pubkey: &[u8; 32],
    region_id: u16,
    challenge: &[u8; 32],
    peer_key: &[u8; 32],
    signature: &[u8; 64],
) -> bool {
    if signer_pubkey.iter().all(|&b| b == 0) {
        return false;
    }
    let msg = build_derp_auth_payload(region_id, challenge, peer_key);
    UnparsedPublicKey::new(&ED25519, signer_pubkey)
        .verify(&msg, signature)
        .is_ok()
}

pub(crate) const DERP_WRITE_TIMEOUT: Duration = Duration::from_secs(5);

pub(crate) async fn authenticate_derp_peer(
    rd: &mut OwnedReadHalf,
    wr: &mut OwnedWriteHalf,
    cfg: &crate::derp_state::MeshRelayServerConfig,
    global_stop: &mut tokio::sync::watch::Receiver<bool>,
) -> Result<([u8; 32], [u8; 32]), u8> {
    if *global_stop.borrow() {
        return Err(0);
    }
    let mut challenge = [0u8; 32];
    if getrandom::fill(&mut challenge).is_err() {
        return Err(0);
    }
    let Ok(chal_wire) = (DerpFrame::AuthChallenge {
        server_region_id: cfg.region_id,
        challenge,
    })
    .encode() else {
        return Err(0);
    };
    if !write_all_with_stop(wr, &chal_wire, global_stop, None).await || *global_stop.borrow() {
        return Err(0);
    }
    let reg = tokio::select! {
        biased;
        _ = global_stop.changed() => None,
        res = read_derp_frame(rd, cfg.handshake_timeout, cfg.max_frame_bytes) => res.ok(),
    };
    let Some(DerpFrame::RegisterAuth {
        peer_key,
        region_id,
        signer_pubkey,
        signature,
    }) = reg
    else {
        return Err(2);
    };
    let self_proof_ok = !cfg.require_self_signed_peer_key || signer_pubkey == peer_key;
    if !self_proof_ok
        || !verify_derp_auth_sig(&signer_pubkey, region_id, &challenge, &peer_key, &signature)
    {
        return Err(2);
    }
    Ok((peer_key, signer_pubkey))
}

pub(crate) async fn send_reject_ack(
    wr: &mut OwnedWriteHalf,
    server_region_id: u16,
    reason_code: u8,
    global_stop: &mut tokio::sync::watch::Receiver<bool>,
) {
    if let Ok(rej) = (DerpFrame::RegisterAck {
        accepted: false,
        server_region_id,
        reason_code,
    })
    .encode()
    {
        let _ = write_all_with_stop(wr, &rej, global_stop, None).await;
    }
}

pub(crate) async fn write_all_with_stop(
    wr: &mut OwnedWriteHalf,
    wire: &[u8],
    global_stop: &mut tokio::sync::watch::Receiver<bool>,
    peer_stop: Option<&mut tokio::sync::watch::Receiver<bool>>,
) -> bool {
    if *global_stop.borrow() || peer_stop.as_ref().is_some_and(|p| *p.borrow()) {
        return false;
    }
    match peer_stop {
        Some(p_stop) => tokio::select! {
            biased;
            _ = global_stop.changed() => false,
            _ = p_stop.changed() => false,
            res = timeout(DERP_WRITE_TIMEOUT, wr.write_all(wire)) => matches!(res, Ok(Ok(()))),
        },
        None => tokio::select! {
            biased;
            _ = global_stop.changed() => false,
            res = timeout(DERP_WRITE_TIMEOUT, wr.write_all(wire)) => matches!(res, Ok(Ok(()))),
        },
    }
}

pub(crate) async fn write_loop(
    wr: &mut OwnedWriteHalf,
    rx: &mut tokio::sync::mpsc::Receiver<Vec<u8>>,
    global_stop: &mut tokio::sync::watch::Receiver<bool>,
    peer_stop: &mut tokio::sync::watch::Receiver<bool>,
) {
    loop {
        if *global_stop.borrow() || *peer_stop.borrow() {
            break;
        }
        tokio::select! {
            biased;
            _ = global_stop.changed() => break,
            _ = peer_stop.changed() => break,
            msg = rx.recv() => {
                let Some(wire) = msg else { break };
                if !write_all_with_stop(wr, &wire, global_stop, Some(peer_stop)).await {
                    break;
                }
            }
        }
    }
}

pub(crate) async fn read_derp_frame(
    rd: &mut OwnedReadHalf,
    wait: Duration,
    max_frame_bytes: usize,
) -> Result<DerpFrame, Error> {
    let mut len_buf = [0u8; 4];
    timeout(wait, rd.read_exact(&mut len_buf))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "DERP read timed out"))??;
    let body_len = u32::from_be_bytes(len_buf) as usize;
    let limit = max_frame_bytes.min(MAX_DERP_FRAME_BYTES);
    if body_len < 6 || body_len > limit {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "DERP frame length out of bounds",
        ));
    }
    let mut body = vec![0u8; body_len];
    timeout(wait, rd.read_exact(&mut body))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "DERP body read timed out"))??;
    DerpFrame::decode_body(&body)
}

/// Async TCP client state machine for `MeshRelayServer`.
#[derive(Debug)]
pub struct DerpRelayClient {
    peer_key: [u8; 32],
    state: DerpClientState,
    server_region_id: u16,
    rd: OwnedReadHalf,
    wr: OwnedWriteHalf,
}

impl DerpRelayClient {
    /// Connect using a sovereign `PeerIdentity` (Ed25519 self-proof: `peer_key == signer_pubkey`).
    pub async fn connect_with_identity(
        server_addr: SocketAddr,
        identity: &PeerIdentity,
        region_id: u16,
        wait: Duration,
    ) -> Result<Self, Error> {
        let peer_key: [u8; 32] = identity
            .pubkey_bytes()
            .try_into()
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "invalid Ed25519 pubkey length"))?;
        Self::connect_with_signer(server_addr, peer_key, region_id, wait, peer_key, |msg| {
            let mut sig = [0u8; 64];
            let raw = identity.sign(msg);
            if raw.len() == 64 {
                sig.copy_from_slice(&raw);
            }
            sig
        })
        .await
    }

    pub async fn connect(
        server_addr: SocketAddr,
        peer_key: [u8; 32],
        region_id: u16,
        wait: Duration,
    ) -> Result<Self, Error> {
        let mut seed = [0u8; 32];
        getrandom::fill(&mut seed).map_err(|_| Error::other("csprng failure"))?;
        let kp = Ed25519KeyPair::from_seed_unchecked(&seed)
            .map_err(|_| Error::other("ed25519 keygen failed"))?;
        seed.zeroize();
        let mut signer_pub = [0u8; 32];
        signer_pub.copy_from_slice(kp.public_key().as_ref());
        Self::connect_with_signer(server_addr, peer_key, region_id, wait, signer_pub, |msg| {
            let mut sig = [0u8; 64];
            sig.copy_from_slice(kp.sign(msg).as_ref());
            sig
        })
        .await
    }

    async fn connect_with_signer(
        server_addr: SocketAddr,
        peer_key: [u8; 32],
        region_id: u16,
        wait: Duration,
        signer_pubkey: [u8; 32],
        sign_fn: impl FnOnce(&[u8]) -> [u8; 64],
    ) -> Result<Self, Error> {
        let stream = timeout(wait, TcpStream::connect(server_addr))
            .await
            .map_err(|_| Error::new(ErrorKind::TimedOut, "DERP connect timed out"))??;
        let _ = stream.set_nodelay(true);
        let (mut rd, mut wr) = stream.into_split();
        let challenge = match read_derp_frame(&mut rd, wait, MAX_DERP_FRAME_BYTES).await? {
            DerpFrame::AuthChallenge { challenge, .. } => challenge,
            _ => {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    "expected DERP auth challenge",
                ));
            }
        };
        let auth_msg = build_derp_auth_payload(region_id, &challenge, &peer_key);
        let signature = sign_fn(&auth_msg);
        let reg = DerpFrame::RegisterAuth {
            peer_key,
            region_id,
            signer_pubkey,
            signature,
        }
        .encode()?;
        timeout(wait, wr.write_all(&reg))
            .await
            .map_err(|_| Error::new(ErrorKind::TimedOut, "DERP register write timed out"))??;
        match read_derp_frame(&mut rd, wait, MAX_DERP_FRAME_BYTES).await? {
            DerpFrame::RegisterAck {
                accepted: true,
                server_region_id,
                ..
            } => Ok(Self {
                peer_key,
                state: DerpClientState::Ready,
                server_region_id,
                rd,
                wr,
            }),
            DerpFrame::RegisterAck {
                accepted: false,
                reason_code,
                ..
            } => Err(Error::new(
                ErrorKind::PermissionDenied,
                format!("DERP registration rejected (reason={reason_code})"),
            )),
            _ => Err(Error::new(
                ErrorKind::InvalidData,
                "unexpected DERP handshake reply",
            )),
        }
    }

    pub fn state(&self) -> DerpClientState {
        self.state
    }

    pub fn server_region_id(&self) -> u16 {
        self.server_region_id
    }

    /// Seal `plaintext` end-to-end with ChaCha20-Poly1305 and transmit through `MeshRelayServer`.
    pub async fn send_encrypted(
        &mut self,
        dst_peer: [u8; 32],
        e2ee_key: &[u8; 32],
        plaintext: &[u8],
    ) -> Result<(), Error> {
        let mut nonce = [0u8; 12];
        getrandom::fill(&mut nonce).map_err(|_| Error::other("csprng failure"))?;
        let ciphertext = seal_derp_payload(&self.peer_key, &dst_peer, e2ee_key, nonce, plaintext)?;
        self.send_raw_ciphertext(dst_peer, ciphertext).await
    }

    pub async fn send_raw_ciphertext(
        &mut self,
        dst_peer: [u8; 32],
        ciphertext: Vec<u8>,
    ) -> Result<(), Error> {
        let wire = DerpFrame::SendPacket {
            dst_peer,
            ciphertext,
        }
        .encode()?;
        self.wr.write_all(&wire).await
    }

    pub async fn recv_frame(&mut self, wait: Duration) -> Result<DerpFrame, Error> {
        let frame = read_derp_frame(&mut self.rd, wait, MAX_DERP_FRAME_BYTES).await?;
        if matches!(frame, DerpFrame::QuotaExceeded { .. }) {
            self.state = DerpClientState::Throttled;
        }
        Ok(frame)
    }

    pub async fn recv_encrypted(
        &mut self,
        e2ee_key: &[u8; 32],
        wait: Duration,
    ) -> Result<([u8; 32], Vec<u8>), Error> {
        match self.recv_frame(wait).await? {
            DerpFrame::RecvPacket {
                src_peer,
                ciphertext,
            } => {
                let plain = open_derp_payload(&src_peer, &self.peer_key, e2ee_key, &ciphertext)?;
                Ok((src_peer, plain))
            }
            DerpFrame::QuotaExceeded { retry_after_ms } => Err(Error::new(
                ErrorKind::WouldBlock,
                format!("DERP peer throttled; retry after {retry_after_ms}ms"),
            )),
            other => Err(Error::new(
                ErrorKind::InvalidData,
                format!("expected RecvPacket, got {other:?}"),
            )),
        }
    }

    pub async fn keepalive(&mut self, wait: Duration) -> Result<Duration, Error> {
        let mut nonce = [0u8; 8];
        getrandom::fill(&mut nonce).map_err(|_| Error::other("csprng failure"))?;
        let started = Instant::now();
        let wire = DerpFrame::KeepAlive { nonce }.encode()?;
        self.wr.write_all(&wire).await?;
        match self.recv_frame(wait).await? {
            DerpFrame::KeepAliveAck { nonce: reply } if reply == nonce => Ok(started.elapsed()),
            _ => Err(Error::new(
                ErrorKind::InvalidData,
                "unexpected DERP keepalive reply",
            )),
        }
    }
}
