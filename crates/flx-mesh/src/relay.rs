//! Real UDP STUN responder and 443-style ChaCha20-Poly1305 encrypted TCP relay.

use std::collections::HashMap;
use std::io::{Error, ErrorKind};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::{Mutex, mpsc};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use crate::nat::{STUN_BINDING_REQUEST, STUN_BINDING_SUCCESS, StunPacket};

pub const MAX_RELAY_FRAME_BYTES: usize = 65_536;

/// End-state truth for every Mesh link (never claims Verified before real probe receipt).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MeshLinkTruth {
    #[default]
    PendingVerify,
    Connecting,
    DirectVerified,
    RelayedVerified,
    Degraded,
    Offline,
}

/// Real local RFC 5389 UDP STUN Binding responder bound to loopback for E2E NAT traversal tests.
#[derive(Debug)]
pub struct LocalStunServer {
    pub listen_addr: SocketAddr,
    task: JoinHandle<()>,
}

impl LocalStunServer {
    pub async fn start_loopback() -> Result<Self, Error> {
        let sock = UdpSocket::bind("127.0.0.1:0").await?;
        let listen_addr = sock.local_addr()?;
        let task = tokio::spawn(async move {
            let mut buf = [0u8; 1500];
            while let Ok((n, peer)) = sock.recv_from(&mut buf).await {
                if let Ok(req) = StunPacket::decode(&buf[..n])
                    && req.msg_type == STUN_BINDING_REQUEST
                {
                    let resp = StunPacket::binding_success(req.transaction_id, peer).encode();
                    let _ = sock.send_to(&resp, peer).await;
                }
            }
        });
        Ok(Self { listen_addr, task })
    }

    pub fn shutdown(self) {
        self.task.abort();
    }
}

/// Send a real RFC 5389 STUN Binding Request over `sock` and return the observed reflexive `SocketAddr`.
pub async fn probe_stun_reflexive_addr(
    sock: &UdpSocket,
    stun_server: SocketAddr,
    wait: Duration,
) -> Result<SocketAddr, Error> {
    let mut tx_id = [0u8; 12];
    getrandom::fill(&mut tx_id).map_err(|_| Error::other("csprng failure"))?;
    let req = StunPacket::binding_request(tx_id).encode();
    sock.send_to(&req, stun_server).await?;
    let mut buf = [0u8; 1500];
    let (n, _) = timeout(wait, sock.recv_from(&mut buf))
        .await
        .map_err(|_| Error::new(ErrorKind::TimedOut, "STUN probe timed out"))??;
    let resp = StunPacket::decode(&buf[..n])?;
    if resp.msg_type != STUN_BINDING_SUCCESS || resp.transaction_id != tx_id {
        return Err(Error::new(ErrorKind::InvalidData, "mismatched STUN reply"));
    }
    resp.xor_mapped_addr.ok_or_else(|| {
        Error::new(
            ErrorKind::InvalidData,
            "STUN reply missing XOR-MAPPED-ADDRESS",
        )
    })
}

/// Real local 443-style TCP encrypted relay forwarding opaque AEAD frames by 8-byte peer tag.
#[derive(Debug)]
pub struct LocalMeshRelay {
    pub listen_addr: SocketAddr,
    task: JoinHandle<()>,
}

type PeerTxMap = Arc<Mutex<HashMap<[u8; 8], mpsc::Sender<Vec<u8>>>>>;

impl LocalMeshRelay {
    pub async fn start_loopback() -> Result<Self, Error> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let listen_addr = listener.local_addr()?;
        let peers: PeerTxMap = Arc::new(Mutex::new(HashMap::new()));
        let task = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let peers_clone = Arc::clone(&peers);
                tokio::spawn(async move {
                    let _ = handle_relay_client(stream, peers_clone).await;
                });
            }
        });
        Ok(Self { listen_addr, task })
    }

    pub fn shutdown(self) {
        self.task.abort();
    }
}

async fn handle_relay_client(stream: TcpStream, peers: PeerTxMap) -> Result<(), Error> {
    let (mut rd, mut wr) = stream.into_split();
    let mut my_tag = [0u8; 8];
    rd.read_exact(&mut my_tag).await?;

    let (tx, mut rx) = mpsc::channel::<Vec<u8>>(64);
    peers.lock().await.insert(my_tag, tx);

    let writer = tokio::spawn(async move {
        while let Some(frame) = rx.recv().await {
            if wr.write_all(&frame).await.is_err() {
                break;
            }
        }
    });

    loop {
        let mut len_buf = [0u8; 4];
        if rd.read_exact(&mut len_buf).await.is_err() {
            break;
        }
        let body_len = u32::from_be_bytes(len_buf) as usize;
        if !(28..=MAX_RELAY_FRAME_BYTES).contains(&body_len) {
            break;
        }
        let mut body = vec![0u8; body_len];
        if rd.read_exact(&mut body).await.is_err() {
            break;
        }
        let mut dst_tag = [0u8; 8];
        dst_tag.copy_from_slice(&body[0..8]);
        let mut wire = Vec::with_capacity(4 + body_len);
        wire.extend_from_slice(&len_buf);
        wire.extend_from_slice(&body);
        if let Some(dst_tx) = peers.lock().await.get(&dst_tag).cloned() {
            let _ = dst_tx.try_send(wire);
        }
    }

    peers.lock().await.remove(&my_tag);
    writer.abort();
    Ok(())
}

/// Authenticated ChaCha20-Poly1305 client for `LocalMeshRelay`.
/// Generates a fresh 4-byte CSPRNG `session_salt` per connection to prevent AEAD nonce reuse on reconnect (L-012).
#[derive(Debug)]
pub struct MeshRelayClient {
    my_tag: [u8; 8],
    net_key: [u8; 32],
    session_salt: [u8; 4],
    stream: TcpStream,
    seq: u64,
}

impl MeshRelayClient {
    pub async fn connect(
        relay_addr: SocketAddr,
        my_tag: [u8; 8],
        net_key: [u8; 32],
    ) -> Result<Self, Error> {
        let mut session_salt = [0u8; 4];
        getrandom::fill(&mut session_salt).map_err(|_| Error::other("csprng failure"))?;
        let mut stream = TcpStream::connect(relay_addr).await?;
        stream.write_all(&my_tag).await?;
        Ok(Self {
            my_tag,
            net_key,
            session_salt,
            stream,
            seq: 1,
        })
    }

    pub fn session_salt(&self) -> [u8; 4] {
        self.session_salt
    }

    pub async fn send_encrypted(
        &mut self,
        dst_tag: [u8; 8],
        plaintext: &[u8],
    ) -> Result<(), Error> {
        if plaintext.len() > MAX_RELAY_FRAME_BYTES - 64 {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "relay payload too large",
            ));
        }
        if self.seq == u64::MAX {
            return Err(Error::other(
                "relay session nonce counter exhausted; reconnect required",
            ));
        }
        let mut nonce_bytes = [0u8; 12];
        nonce_bytes[..4].copy_from_slice(&self.session_salt);
        nonce_bytes[4..12].copy_from_slice(&self.seq.to_be_bytes());
        self.seq += 1;

        let key = LessSafeKey::new(
            UnboundKey::new(&CHACHA20_POLY1305, &self.net_key)
                .map_err(|_| Error::other("aead key error"))?,
        );
        let mut aad = [0u8; 16];
        aad[..8].copy_from_slice(&dst_tag);
        aad[8..16].copy_from_slice(&self.my_tag);
        let mut ct = plaintext.to_vec();
        key.seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce_bytes),
            Aad::from(&aad),
            &mut ct,
        )
        .map_err(|_| Error::other("aead seal error"))?;

        let body_len = 8usize
            .checked_add(8)
            .and_then(|v| v.checked_add(12))
            .and_then(|v| v.checked_add(ct.len()))
            .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "relay length overflow"))?;
        let mut wire = Vec::with_capacity(4 + body_len);
        wire.extend_from_slice(&(body_len as u32).to_be_bytes());
        wire.extend_from_slice(&dst_tag);
        wire.extend_from_slice(&self.my_tag);
        wire.extend_from_slice(&nonce_bytes);
        wire.extend_from_slice(&ct);
        self.stream.write_all(&wire).await
    }

    pub async fn recv_encrypted(&mut self, wait: Duration) -> Result<([u8; 8], Vec<u8>), Error> {
        let mut len_buf = [0u8; 4];
        timeout(wait, self.stream.read_exact(&mut len_buf))
            .await
            .map_err(|_| Error::new(ErrorKind::TimedOut, "relay recv timed out"))??;
        let body_len = u32::from_be_bytes(len_buf) as usize;
        if !(44..=MAX_RELAY_FRAME_BYTES).contains(&body_len) {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "invalid relay frame length",
            ));
        }
        let mut body = vec![0u8; body_len];
        timeout(wait, self.stream.read_exact(&mut body))
            .await
            .map_err(|_| Error::new(ErrorKind::TimedOut, "relay body timed out"))??;

        let mut dst_tag = [0u8; 8];
        let mut src_tag = [0u8; 8];
        let mut nonce_bytes = [0u8; 12];
        dst_tag.copy_from_slice(&body[0..8]);
        src_tag.copy_from_slice(&body[8..16]);
        nonce_bytes.copy_from_slice(&body[16..28]);

        let key = LessSafeKey::new(
            UnboundKey::new(&CHACHA20_POLY1305, &self.net_key)
                .map_err(|_| Error::other("aead key error"))?,
        );
        let mut aad = [0u8; 16];
        aad[..8].copy_from_slice(&dst_tag);
        aad[8..16].copy_from_slice(&src_tag);
        let mut ct = body[28..].to_vec();
        let plain = key
            .open_in_place(
                Nonce::assume_unique_for_key(nonce_bytes),
                Aad::from(&aad),
                &mut ct,
            )
            .map_err(|_| Error::new(ErrorKind::PermissionDenied, "relay AEAD auth failed"))?;
        Ok((src_tag, plain.to_vec()))
    }
}
