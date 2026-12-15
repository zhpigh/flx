//! Multi-lane parallel chunked sender engine (`sovereign.transfer.v1`):
//! - 2–4 parallel chunk lanes streaming 256 KiB slices (`< 2 MiB` RAM, strictly `< 8 MB`).
//! - Compact binary `FRAME_HASH_BATCH` offer supporting 10 GiB+ files within 256 KiB control frames.
//! - Bitmap-driven resume (sends ONLY missing chunks) and 0-byte instant skip.
//! - Lock-free 4-lane QoS preemption yielding `Bulk` to `Control/Signaling/RealtimeAv`.

use std::collections::VecDeque;
use std::io::{Read, Seek, SeekFrom};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde::Serialize;
use tokio::net::TcpStream;

use crate::transfer::contract::{TransferCarrier, TransferManifest};
use crate::transfer::error::TransferError;
use crate::transfer::manifest_io::expected_chunk_len;
use crate::transfer::path_guard::{open_regular_file_nofollow, resolve_confined_path};
use crate::transfer::qos_arbiter::TransferQosArbiter;
use crate::transfer::wire_codec::{
    CHUNK_SLICE_BYTES, FRAME_CHUNK_ACK, FRAME_CHUNK_SLICE, FRAME_COMPLETE, FRAME_ERROR,
    FRAME_FINALIZE, FRAME_HASH_BATCH, FRAME_OFFER, FRAME_RESUME_PLAN, HASH_BATCH_MAX_COUNT,
    IO_TIMEOUT, MAX_CONTROL_FRAME_BYTES, WireCompletePayload, WireOfferPayload, WireResumeResponse,
    encode_hash_batch, encode_slice_frame, read_frame, write_frame, write_json_frame,
};

pub const DEFAULT_PARALLEL_LANES: usize = 4;
pub const MAX_PARALLEL_LANES: usize = 4;

/// Verified transfer completion receipt returned to caller (`Serialize`-only, RSI #06).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SovereignTransferReceipt {
    pub transfer_id: String,
    pub blake3_root: String,
    pub carrier: TransferCarrier,
    pub total_bytes: u64,
    pub bytes_transferred: u64,
    pub chunks_transferred: u32,
    pub skipped_zero_bytes: bool,
    pub lanes_used: usize,
    pub bulk_qos_yields: u64,
    pub elapsed_ms: u64,
}

/// Client execution options for `send_sandbox_file`.
#[derive(Debug, Clone)]
pub struct TransferClientConfig {
    pub parallel_lanes: usize,
    pub max_chunks_before_drop: Option<usize>,
    pub qos_arbiter: Option<Arc<TransferQosArbiter>>,
    pub owner_actor: Option<String>,
}

impl Default for TransferClientConfig {
    fn default() -> Self {
        Self {
            parallel_lanes: DEFAULT_PARALLEL_LANES,
            max_chunks_before_drop: None,
            qos_arbiter: None,
            owner_actor: None,
        }
    }
}

/// Stream a sandboxed file to `server_addr` over `1..=4` parallel chunk lanes with
/// `chunk_bitmap` resume, 0-byte skip, `< 8 MB` constant RAM, and lock-free QoS yield.
pub async fn send_sandbox_file(
    server_addr: SocketAddr,
    sandbox_root: &Path,
    manifest: &TransferManifest,
    chunk_hashes: &[[u8; 32]],
    cfg: TransferClientConfig,
) -> Result<SovereignTransferReceipt, TransferError> {
    let started = Instant::now();
    let arbiter = cfg
        .qos_arbiter
        .unwrap_or_else(|| Arc::new(TransferQosArbiter::new()));
    let lanes = cfg.parallel_lanes.clamp(1, MAX_PARALLEL_LANES);
    let abs_src = resolve_confined_path(sandbox_root, &manifest.files[0].rel_path)?;
    drop(open_regular_file_nofollow(&abs_src)?);

    let mut ctrl = tokio::time::timeout(IO_TIMEOUT, TcpStream::connect(server_addr))
        .await
        .map_err(|_| TransferError::Protocol("connect timeout".to_string()))??;
    let offer = WireOfferPayload {
        manifest: serde_json::to_value(manifest)
            .map_err(|e| TransferError::Protocol(e.to_string()))?,
        owner_actor: cfg.owner_actor.clone(),
    };
    write_json_frame(&mut ctrl, FRAME_OFFER, &offer).await?;
    for (batch_idx, chunk_slice) in chunk_hashes.chunks(HASH_BATCH_MAX_COUNT).enumerate() {
        let start_idx = (batch_idx * HASH_BATCH_MAX_COUNT) as u32;
        let encoded = encode_hash_batch(start_idx, chunk_slice)?;
        write_frame(&mut ctrl, FRAME_HASH_BATCH, &encoded).await?;
    }

    let (ftype, resp_bytes) = read_frame(&mut ctrl, MAX_CONTROL_FRAME_BYTES).await?;
    if ftype == FRAME_ERROR {
        return Err(TransferError::Protocol(
            String::from_utf8_lossy(&resp_bytes).to_string(),
        ));
    }
    if ftype != FRAME_RESUME_PLAN {
        return Err(TransferError::Protocol("expected RESUME_PLAN".to_string()));
    }
    let resume: WireResumeResponse = flx_core::parse_json_utf8(&resp_bytes)
        .map_err(|e| TransferError::Protocol(format!("decode resume plan: {e}")))?;

    if resume.skip_zero_bytes || resume.missing_chunks.is_empty() {
        write_frame(&mut ctrl, FRAME_FINALIZE, manifest.transfer_id.as_bytes()).await?;
        let (ct, _) = read_frame(&mut ctrl, MAX_CONTROL_FRAME_BYTES).await?;
        if ct != FRAME_COMPLETE {
            return Err(TransferError::Protocol("finalize failed".to_string()));
        }
        return Ok(SovereignTransferReceipt {
            transfer_id: manifest.transfer_id.clone(),
            blake3_root: manifest.blake3_root.clone(),
            carrier: manifest.carrier,
            total_bytes: manifest.total_bytes,
            bytes_transferred: 0,
            chunks_transferred: 0,
            skipped_zero_bytes: resume.skip_zero_bytes,
            lanes_used: 0,
            bulk_qos_yields: arbiter.bulk_yields(),
            elapsed_ms: started.elapsed().as_millis() as u64,
        });
    }

    let mut work_list = resume.missing_chunks;
    let truncated_for_drop = if let Some(limit) = cfg.max_chunks_before_drop
        && limit < work_list.len()
    {
        work_list.truncate(limit);
        true
    } else {
        false
    };
    let active_lanes = lanes.min(work_list.len()).max(1);
    let queue = Arc::new(Mutex::new(VecDeque::from(work_list)));
    let bytes_sent = Arc::new(AtomicU64::new(0));
    let chunks_sent = Arc::new(AtomicUsize::new(0));

    let mut handles = Vec::with_capacity(active_lanes);
    for _ in 0..active_lanes {
        let q = Arc::clone(&queue);
        let src = abs_src.clone();
        let tid = manifest.transfer_id.clone();
        let total = manifest.total_bytes;
        let csize = manifest.chunk_size_bytes;
        let qos = manifest.qos_class;
        let arb = Arc::clone(&arbiter);
        let b_cnt = Arc::clone(&bytes_sent);
        let c_cnt = Arc::clone(&chunks_sent);
        handles.push(tokio::spawn(async move {
            let mut stream = tokio::time::timeout(IO_TIMEOUT, TcpStream::connect(server_addr))
                .await
                .map_err(|_| TransferError::Protocol("lane connect timeout".to_string()))??;
            let mut file = open_regular_file_nofollow(&src)?;
            let mut buf = vec![0u8; CHUNK_SLICE_BYTES];
            loop {
                let next = q.lock().ok().and_then(|mut g| g.pop_front());
                let Some(chunk_idx) = next else { break };
                let chunk_len = expected_chunk_len(total, csize, chunk_idx);
                let chunk_off = (chunk_idx as u64).saturating_mul(csize as u64);
                file.seek(SeekFrom::Start(chunk_off))?;

                let mut sent_in_chunk = 0usize;
                while sent_in_chunk < chunk_len {
                    arb.yield_if_preempted(qos).await;
                    let want = (chunk_len - sent_in_chunk).min(buf.len());
                    file.read_exact(&mut buf[..want])?;
                    let is_last = sent_in_chunk + want == chunk_len;
                    let payload = encode_slice_frame(
                        &tid,
                        chunk_idx,
                        sent_in_chunk as u32,
                        is_last,
                        &buf[..want],
                    );
                    write_frame(&mut stream, FRAME_CHUNK_SLICE, &payload).await?;
                    sent_in_chunk += want;
                    b_cnt.fetch_add(want as u64, Ordering::Relaxed);
                }
                let (ack_t, ack_body) = read_frame(&mut stream, 64).await?;
                if ack_t != FRAME_CHUNK_ACK || ack_body.len() < 5 || ack_body[4] != 1 {
                    return Err(TransferError::IntegrityMismatch(format!(
                        "receiver rejected chunk {chunk_idx}"
                    )));
                }
                c_cnt.fetch_add(1, Ordering::Relaxed);
            }
            Ok::<(), TransferError>(())
        }));
    }

    for h in handles {
        h.await
            .map_err(|e| TransferError::Protocol(format!("lane join error: {e}")))??;
    }

    if truncated_for_drop {
        return Err(TransferError::Protocol(
            "simulated mid-transfer disconnect before finalize".to_string(),
        ));
    }

    write_frame(&mut ctrl, FRAME_FINALIZE, manifest.transfer_id.as_bytes()).await?;
    let (ct, body) = read_frame(&mut ctrl, MAX_CONTROL_FRAME_BYTES).await?;
    if ct != FRAME_COMPLETE {
        return Err(TransferError::IntegrityMismatch(
            String::from_utf8_lossy(&body).to_string(),
        ));
    }
    let _done: WireCompletePayload = flx_core::parse_json_utf8(&body)
        .map_err(|e| TransferError::Protocol(format!("decode complete: {e}")))?;

    Ok(SovereignTransferReceipt {
        transfer_id: manifest.transfer_id.clone(),
        blake3_root: manifest.blake3_root.clone(),
        carrier: manifest.carrier,
        total_bytes: manifest.total_bytes,
        bytes_transferred: bytes_sent.load(Ordering::Relaxed),
        chunks_transferred: chunks_sent.load(Ordering::Relaxed) as u32,
        skipped_zero_bytes: false,
        lanes_used: active_lanes,
        bulk_qos_yields: arbiter.bulk_yields(),
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}
