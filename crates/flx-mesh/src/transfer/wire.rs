//! Bounded wire framing and dynamic-port-0 receiver server for `sovereign.transfer.v1`.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::identity::decode_hex;
use crate::transfer::contract::{TransferResumePlan, UntrustedTransferManifestDto};
use crate::transfer::error::TransferError;
use crate::transfer::storage::TransferPartReceiver;

pub(crate) const WIRE_MAGIC: &[u8; 4] = b"FXT1";
pub(crate) const FRAME_OFFER: u8 = 0x01;
pub(crate) const FRAME_RESUME_PLAN: u8 = 0x02;
pub(crate) const FRAME_CHUNK_SLICE: u8 = 0x03;
pub(crate) const FRAME_CHUNK_ACK: u8 = 0x04;
pub(crate) const FRAME_FINALIZE: u8 = 0x05;
pub(crate) const FRAME_COMPLETE: u8 = 0x06;
pub(crate) const FRAME_ERROR: u8 = 0x07;

pub const CHUNK_SLICE_BYTES: usize = 256 * 1024;
pub const MAX_CONNS_PER_IP: usize = 8;
pub const MAX_GLOBAL_CONNS: usize = 32;
pub(crate) const MAX_CONTROL_FRAME_BYTES: usize = 256 * 1024;
pub(crate) const IO_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct WireOfferPayload {
    pub manifest: serde_json::Value,
    pub chunk_hashes_hex: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct WireResumeResponse {
    pub transfer_id: String,
    pub chunk_bitmap: String,
    pub missing_chunks: Vec<u32>,
    pub skip_zero_bytes: bool,
    pub bytes_remaining: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct WireCompletePayload {
    pub transfer_id: String,
    pub blake3_root: String,
    pub final_rel_path: String,
    pub skipped_zero_bytes: bool,
}

struct ActiveReceiverSession {
    receiver: TransferPartReceiver,
    in_progress_hashers: HashMap<u32, (blake3::Hasher, usize)>,
}

#[derive(Default)]
struct ConnLimiter {
    global: usize,
    per_ip: HashMap<IpAddr, usize>,
}

impl ConnLimiter {
    fn acquire(&mut self, ip: IpAddr) -> bool {
        if self.global >= MAX_GLOBAL_CONNS {
            return false;
        }
        let cur = self.per_ip.get(&ip).copied().unwrap_or(0);
        if cur >= MAX_CONNS_PER_IP {
            return false;
        }
        self.global += 1;
        self.per_ip.insert(ip, cur + 1);
        true
    }

    fn release(&mut self, ip: IpAddr) {
        self.global = self.global.saturating_sub(1);
        if let Some(c) = self.per_ip.get_mut(&ip) {
            *c = c.saturating_sub(1);
            if *c == 0 {
                self.per_ip.remove(&ip);
            }
        }
    }
}

/// Live dynamic-port-0 receiver server for `sovereign.transfer.v1`.
#[derive(Debug)]
pub struct SovereignTransferServer {
    pub listen_addr: SocketAddr,
    shutdown_tx: Option<oneshot::Sender<()>>,
    join: JoinHandle<()>,
}

impl SovereignTransferServer {
    /// Start listening on `bind_addr` (pass port `0` for OS-assigned dynamic port).
    pub async fn start(bind_addr: SocketAddr, dest_root: PathBuf) -> Result<Self, TransferError> {
        let listener = TcpListener::bind(bind_addr).await?;
        let listen_addr = listener.local_addr()?;
        let sessions: Arc<Mutex<HashMap<String, ActiveReceiverSession>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let limiter = Arc::new(Mutex::new(ConnLimiter::default()));
        let (shutdown_tx, mut shutdown_rx) = oneshot::channel();

        let join = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = &mut shutdown_rx => break,
                    accepted = listener.accept() => {
                        let Ok((stream, peer)) = accepted else { break };
                        let allowed = limiter
                            .lock()
                            .map(|mut g| g.acquire(peer.ip()))
                            .unwrap_or(false);
                        if !allowed {
                            drop(stream);
                            continue;
                        }
                        let s_arc = Arc::clone(&sessions);
                        let l_arc = Arc::clone(&limiter);
                        let root = dest_root.clone();
                        tokio::spawn(async move {
                            let _ = handle_server_conn(stream, &root, &s_arc).await;
                            if let Ok(mut g) = l_arc.lock() {
                                g.release(peer.ip());
                            }
                        });
                    }
                }
            }
        });

        Ok(Self {
            listen_addr,
            shutdown_tx: Some(shutdown_tx),
            join,
        })
    }

    pub async fn shutdown(mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        let _ = self.join.await;
    }
}

async fn handle_server_conn(
    mut stream: TcpStream,
    dest_root: &Path,
    sessions: &Arc<Mutex<HashMap<String, ActiveReceiverSession>>>,
) -> Result<(), TransferError> {
    loop {
        let Ok((ftype, payload)) = read_frame(&mut stream, CHUNK_SLICE_BYTES + 256).await else {
            return Ok(());
        };
        match ftype {
            FRAME_OFFER => match handle_offer(dest_root, sessions, &payload) {
                Ok(plan) => {
                    let resp = WireResumeResponse {
                        transfer_id: plan.transfer_id,
                        chunk_bitmap: plan.chunk_bitmap.to_base64url(),
                        missing_chunks: plan.missing_chunks,
                        skip_zero_bytes: plan.skip_zero_bytes,
                        bytes_remaining: plan.bytes_remaining,
                    };
                    write_json_frame(&mut stream, FRAME_RESUME_PLAN, &resp).await?;
                }
                Err(err) => {
                    write_frame(&mut stream, FRAME_ERROR, err.error_code().as_bytes()).await?;
                    return Ok(());
                }
            },
            FRAME_CHUNK_SLICE => {
                if let Some((chunk_idx, ok)) = handle_slice(sessions, &payload) {
                    let mut out = [0u8; 5];
                    out[..4].copy_from_slice(&chunk_idx.to_be_bytes());
                    out[4] = u8::from(ok);
                    write_frame(&mut stream, FRAME_CHUNK_ACK, &out).await?;
                }
            }
            FRAME_FINALIZE => {
                let tid = String::from_utf8_lossy(&payload).to_string();
                match handle_finalize(sessions, &tid) {
                    Ok(done) => write_json_frame(&mut stream, FRAME_COMPLETE, &done).await?,
                    Err(err) => {
                        write_frame(&mut stream, FRAME_ERROR, err.error_code().as_bytes()).await?;
                    }
                }
                return Ok(());
            }
            _ => return Ok(()),
        }
    }
}

fn handle_offer(
    dest_root: &Path,
    sessions: &Arc<Mutex<HashMap<String, ActiveReceiverSession>>>,
    payload: &[u8],
) -> Result<TransferResumePlan, TransferError> {
    let wire: WireOfferPayload = serde_json::from_slice(payload)
        .map_err(|e| TransferError::Protocol(format!("decode offer: {e}")))?;
    let dto: UntrustedTransferManifestDto = serde_json::from_value(wire.manifest)
        .map_err(|e| TransferError::Protocol(format!("decode manifest dto: {e}")))?;
    let manifest = dto.into_validated_manifest(None)?;
    let mut hashes = Vec::with_capacity(wire.chunk_hashes_hex.len());
    for hex_str in &wire.chunk_hashes_hex {
        let raw = decode_hex(hex_str)
            .ok_or_else(|| TransferError::InvalidHash("invalid chunk hash hex".to_string()))?;
        let arr: [u8; 32] = raw
            .try_into()
            .map_err(|_| TransferError::InvalidHash("chunk hash must be 32 bytes".to_string()))?;
        hashes.push(arr);
    }
    let tid = manifest.transfer_id.clone();
    let (receiver, plan) = TransferPartReceiver::prepare(dest_root, manifest, hashes)?;
    let mut guard = sessions
        .lock()
        .map_err(|_| TransferError::Protocol("session lock poisoned".to_string()))?;
    guard.insert(
        tid,
        ActiveReceiverSession {
            receiver,
            in_progress_hashers: HashMap::new(),
        },
    );
    Ok(plan)
}

fn handle_slice(
    sessions: &Arc<Mutex<HashMap<String, ActiveReceiverSession>>>,
    payload: &[u8],
) -> Option<(u32, bool)> {
    if payload.len() < 11 {
        return None;
    }
    let tid_len = u16::from_be_bytes([payload[0], payload[1]]) as usize;
    if payload.len() < 2 + tid_len + 9 {
        return None;
    }
    let tid = std::str::from_utf8(&payload[2..2 + tid_len]).ok()?;
    let hdr = &payload[2 + tid_len..];
    let chunk_idx = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]);
    let slice_off = u32::from_be_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as usize;
    let is_last = hdr[8] == 1;
    let data = &hdr[9..];

    let mut guard = sessions.lock().ok()?;
    let sess = guard.get_mut(tid)?;
    let entry = sess
        .in_progress_hashers
        .entry(chunk_idx)
        .or_insert_with(|| (blake3::Hasher::new(), 0));
    if slice_off != entry.1 {
        sess.in_progress_hashers.remove(&chunk_idx);
        return Some((chunk_idx, false));
    }
    if sess
        .receiver
        .write_chunk_slice(chunk_idx, slice_off, data)
        .is_err()
    {
        sess.in_progress_hashers.remove(&chunk_idx);
        return Some((chunk_idx, false));
    }
    entry.0.update(data);
    entry.1 += data.len();
    if is_last {
        let (hasher, _) = sess.in_progress_hashers.remove(&chunk_idx)?;
        let digest = *hasher.finalize().as_bytes();
        let ok = sess
            .receiver
            .commit_verified_chunk(chunk_idx, digest)
            .is_ok();
        return Some((chunk_idx, ok));
    }
    None
}

fn handle_finalize(
    sessions: &Arc<Mutex<HashMap<String, ActiveReceiverSession>>>,
    tid: &str,
) -> Result<WireCompletePayload, TransferError> {
    let sess = sessions
        .lock()
        .map_err(|_| TransferError::Protocol("session lock poisoned".to_string()))?
        .remove(tid)
        .ok_or_else(|| TransferError::NotFound(tid.to_string()))?;
    let skipped = sess.receiver.skipped_zero_bytes();
    let root = sess.receiver.manifest().blake3_root.clone();
    let rel = sess.receiver.manifest().files[0].rel_path.clone();
    let _final_path = sess.receiver.finalize()?;
    Ok(WireCompletePayload {
        transfer_id: tid.to_string(),
        blake3_root: root,
        final_rel_path: rel,
        skipped_zero_bytes: skipped,
    })
}

pub(crate) fn encode_slice_frame(
    tid: &str,
    chunk_idx: u32,
    slice_off: u32,
    is_last: bool,
    data: &[u8],
) -> Vec<u8> {
    let tb = tid.as_bytes();
    let mut out = Vec::with_capacity(2 + tb.len() + 9 + data.len());
    out.extend_from_slice(&(tb.len() as u16).to_be_bytes());
    out.extend_from_slice(tb);
    out.extend_from_slice(&chunk_idx.to_be_bytes());
    out.extend_from_slice(&slice_off.to_be_bytes());
    out.push(u8::from(is_last));
    out.extend_from_slice(data);
    out
}

pub(crate) async fn write_json_frame<T: Serialize>(
    stream: &mut TcpStream,
    ftype: u8,
    val: &T,
) -> Result<(), TransferError> {
    let bytes = serde_json::to_vec(val).map_err(|e| TransferError::Protocol(e.to_string()))?;
    write_frame(stream, ftype, &bytes).await
}

pub(crate) async fn write_frame(
    stream: &mut TcpStream,
    ftype: u8,
    payload: &[u8],
) -> Result<(), TransferError> {
    let mut hdr = [0u8; 9];
    hdr[..4].copy_from_slice(WIRE_MAGIC);
    hdr[4] = ftype;
    hdr[5..9].copy_from_slice(&(payload.len() as u32).to_be_bytes());
    tokio::time::timeout(IO_TIMEOUT, async {
        stream.write_all(&hdr).await?;
        stream.write_all(payload).await?;
        stream.flush().await
    })
    .await
    .map_err(|_| TransferError::Protocol("frame write timeout".to_string()))??;
    Ok(())
}

pub(crate) async fn read_frame(
    stream: &mut TcpStream,
    max_len: usize,
) -> Result<(u8, Vec<u8>), TransferError> {
    let mut hdr = [0u8; 9];
    tokio::time::timeout(IO_TIMEOUT, stream.read_exact(&mut hdr))
        .await
        .map_err(|_| TransferError::Protocol("frame header timeout".to_string()))??;
    if &hdr[..4] != WIRE_MAGIC {
        return Err(TransferError::Protocol(
            "invalid transfer wire magic".to_string(),
        ));
    }
    let len = u32::from_be_bytes([hdr[5], hdr[6], hdr[7], hdr[8]]) as usize;
    if len > max_len {
        return Err(TransferError::BudgetExceeded(format!(
            "frame payload {len} exceeds cap {max_len}"
        )));
    }
    let mut body = vec![0u8; len];
    tokio::time::timeout(IO_TIMEOUT, stream.read_exact(&mut body))
        .await
        .map_err(|_| TransferError::Protocol("frame body timeout".to_string()))??;
    Ok((hdr[4], body))
}
