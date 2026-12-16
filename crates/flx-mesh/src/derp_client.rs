//! Async TCP client state machine for the lightweight DERP-equivalent `MeshRelayServer`.

use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::time::timeout;

use crate::derp_state::{
    DerpClientState, DerpFrame, MAX_DERP_FRAME_BYTES, open_derp_payload, seal_derp_payload,
};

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
    pub async fn connect(
        server_addr: SocketAddr,
        peer_key: [u8; 32],
        region_id: u16,
        wait: Duration,
    ) -> Result<Self, Error> {
        let stream = timeout(wait, TcpStream::connect(server_addr))
            .await
            .map_err(|_| Error::new(ErrorKind::TimedOut, "DERP connect timed out"))??;
        let _ = stream.set_nodelay(true);
        let (mut rd, mut wr) = stream.into_split();
        let reg = DerpFrame::Register {
            peer_key,
            region_id,
        }
        .encode()?;
        wr.write_all(&reg).await?;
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
