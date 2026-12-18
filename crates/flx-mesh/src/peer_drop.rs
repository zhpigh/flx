//! `PeerDrop` — End-to-End AEAD-Encrypted Chunked P2P Direct File Transfer
//! with per-chunk + whole-file SHA-256 verification and rate-limit backpressure.

use std::io::{Error, ErrorKind};
use std::time::{Duration, Instant};

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const MAX_PEERDROP_CHUNK_BYTES: usize = 64 * 1024;
pub const MAX_PEERDROP_FILE_BYTES: u64 = 512 * 1024 * 1024;
const PEERDROP_MAGIC: &[u8; 4] = b"FLXP";

/// Transfer configuration (chunk size + optional token-bucket rate limit in bytes/sec).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerDropConfig {
    pub chunk_size: usize,
    pub max_bytes_per_sec: Option<u64>,
}

impl Default for PeerDropConfig {
    fn default() -> Self {
        Self {
            chunk_size: 16 * 1024,
            max_bytes_per_sec: None,
        }
    }
}

/// Verified receipt returned after a complete `PeerDrop` file transfer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerDropReceipt {
    pub file_name: String,
    pub total_bytes: u64,
    pub chunks_verified: u64,
    pub sha256_hex: String,
    pub elapsed_ms: u64,
}

#[derive(Debug, Serialize, Deserialize)]
struct PeerDropHeader {
    file_name: String,
    total_bytes: u64,
    expected_sha256: String,
    salt: [u8; 4],
}

/// Send `data` end-to-end encrypted over `io` using ChaCha20-Poly1305, per-chunk SHA-256,
/// whole-file SHA-256, and optional rate-limit backpressure.
pub async fn peer_drop_send<W: AsyncWrite + Unpin>(
    io: &mut W,
    file_name: &str,
    data: &[u8],
    shared_key: &[u8; 32],
    cfg: PeerDropConfig,
) -> Result<PeerDropReceipt, Error> {
    let total_bytes = data.len() as u64;
    if total_bytes > MAX_PEERDROP_FILE_BYTES {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "file exceeds PeerDrop size cap",
        ));
    }
    let chunk_size = cfg.chunk_size.clamp(256, MAX_PEERDROP_CHUNK_BYTES);
    let mut salt = [0u8; 4];
    getrandom::fill(&mut salt).map_err(|_| Error::other("csprng failure"))?;

    let whole_sha = crate::identity::encode_hex(&Sha256::digest(data));
    let header = PeerDropHeader {
        file_name: file_name.to_string(),
        total_bytes,
        expected_sha256: whole_sha.clone(),
        salt,
    };
    let hdr_bytes = flx_core::to_compact_json_vec(&header)
        .map_err(|e| Error::new(ErrorKind::InvalidData, e.to_string()))?;
    if hdr_bytes.len() > 4096 {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "PeerDrop header too large",
        ));
    }

    let started = Instant::now();
    io.write_all(PEERDROP_MAGIC).await?;
    io.write_all(&(hdr_bytes.len() as u16).to_be_bytes())
        .await?;
    io.write_all(&hdr_bytes).await?;

    let aead_key = LessSafeKey::new(
        UnboundKey::new(&CHACHA20_POLY1305, shared_key)
            .map_err(|_| Error::other("invalid PeerDrop key"))?,
    );

    let mut chunks_sent = 0u64;
    let mut bytes_sent = 0u64;
    for (idx, chunk) in data.chunks(chunk_size).enumerate() {
        let seq = idx as u64;
        let chunk_sha = Sha256::digest(chunk);
        let mut plain = Vec::with_capacity(32 + chunk.len());
        plain.extend_from_slice(&chunk_sha);
        plain.extend_from_slice(chunk);

        let nonce = make_chunk_nonce(salt, seq);
        let aad = seq.to_be_bytes();
        aead_key
            .seal_in_place_append_tag(nonce, Aad::from(&aad), &mut plain)
            .map_err(|_| Error::other("PeerDrop AEAD seal error"))?;

        io.write_all(&seq.to_be_bytes()).await?;
        io.write_all(&(plain.len() as u32).to_be_bytes()).await?;
        io.write_all(&plain).await?;

        chunks_sent += 1;
        bytes_sent += chunk.len() as u64;

        // Rate-limit backpressure pacing
        if let Some(limit_bps) = cfg.max_bytes_per_sec
            && limit_bps > 0
        {
            let expected_elapsed = Duration::from_secs_f64(bytes_sent as f64 / limit_bps as f64);
            let actual = started.elapsed();
            if expected_elapsed > actual {
                tokio::time::sleep(expected_elapsed - actual).await;
            }
        }
    }
    io.flush().await?;

    Ok(PeerDropReceipt {
        file_name: file_name.to_string(),
        total_bytes,
        chunks_verified: chunks_sent,
        sha256_hex: whole_sha,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

/// Receive and decrypt a `PeerDrop` stream, verifying every chunk AEAD tag, per-chunk SHA-256,
/// and whole-file SHA-256 before returning the verified bytes and receipt.
pub async fn peer_drop_recv<R: AsyncRead + Unpin>(
    io: &mut R,
    shared_key: &[u8; 32],
) -> Result<(Vec<u8>, PeerDropReceipt), Error> {
    let started = Instant::now();
    let mut magic = [0u8; 4];
    io.read_exact(&mut magic).await?;
    if &magic != PEERDROP_MAGIC {
        return Err(Error::new(ErrorKind::InvalidData, "invalid PeerDrop magic"));
    }

    let mut hdr_len_buf = [0u8; 2];
    io.read_exact(&mut hdr_len_buf).await?;
    let hdr_len = u16::from_be_bytes(hdr_len_buf) as usize;
    if hdr_len == 0 || hdr_len > 4096 {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "invalid PeerDrop header length",
        ));
    }
    let mut hdr_bytes = vec![0u8; hdr_len];
    io.read_exact(&mut hdr_bytes).await?;
    let header: PeerDropHeader = flx_core::parse_json_utf8(&hdr_bytes)
        .map_err(|_| Error::new(ErrorKind::InvalidData, "malformed PeerDrop header"))?;
    if header.total_bytes > MAX_PEERDROP_FILE_BYTES {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "PeerDrop declared file size exceeds cap",
        ));
    }

    let aead_key = LessSafeKey::new(
        UnboundKey::new(&CHACHA20_POLY1305, shared_key)
            .map_err(|_| Error::other("invalid PeerDrop key"))?,
    );

    let mut out = Vec::with_capacity(header.total_bytes.min(1024 * 1024) as usize);
    let mut whole_hasher = Sha256::new();
    let mut expected_seq = 0u64;

    while (out.len() as u64) < header.total_bytes {
        let mut seq_buf = [0u8; 8];
        let mut len_buf = [0u8; 4];
        io.read_exact(&mut seq_buf).await?;
        io.read_exact(&mut len_buf).await?;
        let seq = u64::from_be_bytes(seq_buf);
        if seq != expected_seq {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "out-of-order PeerDrop chunk sequence",
            ));
        }
        let ct_len = u32::from_be_bytes(len_buf) as usize;
        // Minimum encrypted chunk is 32B chunk SHA-256 + >=1B payload + 16B AEAD tag = 49B.
        // Rejecting 0-byte chunks prevents an authenticated peer from spinning the receive loop forever.
        let max_ct = MAX_PEERDROP_CHUNK_BYTES + 32 + 16;
        if !(49..=max_ct).contains(&ct_len) {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "invalid or empty PeerDrop chunk length",
            ));
        }
        let mut ct = vec![0u8; ct_len];
        io.read_exact(&mut ct).await?;

        let nonce = make_chunk_nonce(header.salt, seq);
        let aad = seq.to_be_bytes();
        let plain = aead_key
            .open_in_place(nonce, Aad::from(&aad), &mut ct)
            .map_err(|_| Error::new(ErrorKind::PermissionDenied, "PeerDrop AEAD verify failed"))?;
        if plain.len() <= 32 {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "PeerDrop decrypted chunk missing payload bytes",
            ));
        }
        let expected_chunk_sha = &plain[..32];
        let payload = &plain[32..];
        let actual_chunk_sha = Sha256::digest(payload);
        if actual_chunk_sha.as_slice() != expected_chunk_sha {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "PeerDrop per-chunk SHA-256 mismatch",
            ));
        }

        let new_len = (out.len() as u64)
            .checked_add(payload.len() as u64)
            .ok_or_else(|| Error::new(ErrorKind::InvalidData, "PeerDrop size overflow"))?;
        if new_len > header.total_bytes {
            return Err(Error::new(
                ErrorKind::InvalidData,
                "PeerDrop payload exceeded declared total_bytes",
            ));
        }
        whole_hasher.update(payload);
        out.extend_from_slice(payload);
        expected_seq += 1;
    }

    let actual_whole_sha = crate::identity::encode_hex(&whole_hasher.finalize());
    if actual_whole_sha != header.expected_sha256 {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "PeerDrop whole-file SHA-256 verification failed",
        ));
    }

    Ok((
        out,
        PeerDropReceipt {
            file_name: header.file_name,
            total_bytes: header.total_bytes,
            chunks_verified: expected_seq,
            sha256_hex: actual_whole_sha,
            elapsed_ms: started.elapsed().as_millis() as u64,
        },
    ))
}

fn make_chunk_nonce(salt: [u8; 4], seq: u64) -> Nonce {
    let mut raw = [0u8; 12];
    raw[..4].copy_from_slice(&salt);
    raw[4..12].copy_from_slice(&seq.to_be_bytes());
    Nonce::assume_unique_for_key(raw)
}
