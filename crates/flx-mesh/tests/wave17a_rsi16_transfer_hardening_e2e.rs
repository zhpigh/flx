//! Wave 17A RSI #16 `sovereign.transfer.v1` Symmetric Security Hardening Suite (`flx-mesh`):
//! - `owner_actor` staging & landing isolation (blocks cross-tenant overwrites & 0-byte probing),
//! - pre-finalize full ancestor symlink re-verification (TOCTOU defense),
//! - fresh empty `.flxpart` forced all-zero bitmap,
//! - finalize strict on-disk BLAKE3 Merkle root streaming recomputation (no `expected_chunk_hashes` fallback),
//! - atomic lock-held `offer_transfer` reservation + `Finalizing` / cross-actor cancel isolation.

use std::fs::{self, OpenOptions};
use std::io::{Seek, SeekFrom, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::time::Duration;

use flx_core::QosClass;
use flx_mesh::{
    MIN_CHUNK_SIZE_BYTES, SovereignTransferServer, TransferCarrier, TransferPartReceiver,
    TransferState, build_manifest_from_sandbox_file, encode_hash_batch,
};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

fn make_temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("flx-w17a-rsi16-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn e2e_1_rsi16_owner_actor_isolation_zero_bitmap_disk_recompute_and_ancestor_symlink_toctou() {
    let dir = make_temp_dir("storage");
    let src = dir.join("src");
    let dst = dir.join("dst");
    fs::create_dir_all(src.join("docs")).unwrap();
    fs::create_dir_all(&dst).unwrap();

    let payload = vec![0x66u8; 2 * 1024 * 1024]; // 2 x 1 MiB chunks
    fs::write(src.join("docs/report.bin"), &payload).unwrap();
    let (mut manifest_a, hashes) = build_manifest_from_sandbox_file(
        &src,
        "docs/report.bin",
        "rsi16-tenant-a-0001",
        MIN_CHUNK_SIZE_BYTES,
        TransferCarrier::LanWifi,
        QosClass::Bulk,
    )
    .unwrap();

    // Fresh `.flxpart` forces all-zero bitmap even if manifest claims bits set
    manifest_a.chunk_bitmap.set(0).unwrap();
    let (mut recv_a, plan_a) = TransferPartReceiver::prepare_for_actor(
        &dst,
        "human:alice",
        manifest_a.clone(),
        hashes.clone(),
    )
    .unwrap();
    assert_eq!(plan_a.completed_chunks, 0);
    assert_eq!(recv_a.manifest().chunk_bitmap.completed_count(), 0);
    recv_a
        .write_verified_chunk(0, &payload[..1024 * 1024])
        .unwrap();
    recv_a
        .write_verified_chunk(1, &payload[1024 * 1024..])
        .unwrap();
    let landed_a = recv_a.finalize().unwrap();
    assert!(landed_a.exists());

    // Cross-tenant actor B (`human:bob`) offering identical rel_path + BLAKE3 MUST NOT
    // trigger 0-byte instant skip and MUST NOT overwrite Alice's file!
    let (mut manifest_b, _) = build_manifest_from_sandbox_file(
        &src,
        "docs/report.bin",
        "rsi16-tenant-b-0002",
        MIN_CHUNK_SIZE_BYTES,
        TransferCarrier::LanWifi,
        QosClass::Bulk,
    )
    .unwrap();
    manifest_b.chunk_bitmap.set(0).unwrap();
    let (mut recv_b, plan_b) =
        TransferPartReceiver::prepare_for_actor(&dst, "human:bob", manifest_b, hashes.clone())
            .unwrap();
    assert!(!plan_b.skip_zero_bytes);
    assert_eq!(plan_b.completed_chunks, 0);
    assert_ne!(recv_b.final_path(), landed_a.as_path());

    // Disk byte tamper AFTER all chunks committed -> finalize MUST recompute from disk bytes
    // (never fall back to `expected_chunk_hashes`) and reject with INTEGRITY_MISMATCH!
    recv_b
        .write_verified_chunk(0, &payload[..1024 * 1024])
        .unwrap();
    recv_b
        .write_verified_chunk(1, &payload[1024 * 1024..])
        .unwrap();
    let part_b = recv_b.part_path().to_path_buf();
    let mut tamper = OpenOptions::new().write(true).open(&part_b).unwrap();
    tamper.seek(SeekFrom::Start(4096)).unwrap();
    tamper.write_all(&[0xFF]).unwrap();
    tamper.sync_all().unwrap();
    drop(tamper);
    let tamper_err = recv_b.finalize().unwrap_err();
    assert_eq!(tamper_err.error_code(), "INTEGRITY_MISMATCH");

    // TOCTOU ancestor directory symlink swap between `prepare()` and `finalize()` -> SYMLINK_REFUSED!
    let outside = dir.join("outside");
    fs::create_dir_all(&outside).unwrap();
    let (manifest_c, _) = build_manifest_from_sandbox_file(
        &src,
        "docs/report.bin",
        "rsi16-toctou-c-0003",
        MIN_CHUNK_SIZE_BYTES,
        TransferCarrier::LanWifi,
        QosClass::Bulk,
    )
    .unwrap();
    let (mut recv_c, _) =
        TransferPartReceiver::prepare_for_actor(&dst, "human:carol", manifest_c, hashes).unwrap();
    recv_c
        .write_verified_chunk(0, &payload[..1024 * 1024])
        .unwrap();
    recv_c
        .write_verified_chunk(1, &payload[1024 * 1024..])
        .unwrap();
    let docs_dir = recv_c.final_path().parent().unwrap().to_path_buf();
    let part_backup = dir.join("moved_part");
    fs::rename(recv_c.part_path(), &part_backup).unwrap();
    fs::remove_dir_all(&docs_dir).unwrap();
    symlink(&outside, &docs_dir).unwrap();
    let toctou_err = recv_c.finalize().unwrap_err();
    assert_eq!(toctou_err.error_code(), "SYMLINK_REFUSED");
    assert!(!outside.join("report.bin").exists());

    let _ = fs::remove_dir_all(&dir);
}

async fn write_wire_frame(stream: &mut TcpStream, ftype: u8, payload: &[u8]) {
    let mut hdr = [0u8; 9];
    hdr[..4].copy_from_slice(b"FXT1");
    hdr[4] = ftype;
    hdr[5..9].copy_from_slice(&(payload.len() as u32).to_be_bytes());
    stream.write_all(&hdr).await.unwrap();
    stream.write_all(payload).await.unwrap();
    stream.flush().await.unwrap();
}

async fn read_wire_frame(stream: &mut TcpStream) -> (u8, Vec<u8>) {
    let mut hdr = [0u8; 9];
    stream.read_exact(&mut hdr).await.unwrap();
    assert_eq!(&hdr[..4], b"FXT1");
    let len = u32::from_be_bytes([hdr[5], hdr[6], hdr[7], hdr[8]]) as usize;
    let mut body = vec![0u8; len];
    stream.read_exact(&mut body).await.unwrap();
    (hdr[4], body)
}

#[tokio::test]
async fn e2e_2_rsi16_atomic_offer_reservation_and_cancel_isolation() {
    let dir = make_temp_dir("wire");
    let src = dir.join("src");
    let dst = dir.join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&dst).unwrap();

    let payload = vec![0x44u8; MIN_CHUNK_SIZE_BYTES as usize];
    fs::write(src.join("race.bin"), &payload).unwrap();
    let tid = "rsi16-race-offer-0001";
    let (manifest, hashes) = build_manifest_from_sandbox_file(
        &src,
        "race.bin",
        tid,
        MIN_CHUNK_SIZE_BYTES,
        TransferCarrier::LanWifi,
        QosClass::Bulk,
    )
    .unwrap();

    let server = SovereignTransferServer::start(
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
        dst.clone(),
    )
    .await
    .unwrap();

    // Conn 1 sends FRAME_OFFER ONLY (server atomically inserts `Reserving` BEFORE reading hash batch!)
    let mut c1 = TcpStream::connect(server.listen_addr).await.unwrap();
    let offer =
        serde_json::to_vec(&json!({ "manifest": manifest, "owner_actor": "human:alice" })).unwrap();
    write_wire_frame(&mut c1, 0x01, &offer).await;
    tokio::time::sleep(Duration::from_millis(25)).await;
    assert_eq!(server.session_state(tid), Some(TransferState::Offered));

    // Concurrent duplicate OFFER from Conn 2 while Conn 1 is still `Reserving` MUST fail immediately
    let mut c2 = TcpStream::connect(server.listen_addr).await.unwrap();
    write_wire_frame(&mut c2, 0x01, &offer).await;
    let (t2, body2) = read_wire_frame(&mut c2).await;
    assert_eq!(t2, 0x07);
    assert_eq!(body2, b"DUPLICATE_TRANSFER_ID");

    // Cancelling while `Reserving` is refused fail-closed
    assert_eq!(
        server
            .cancel_session(tid, Some("human:alice"))
            .unwrap_err()
            .error_code(),
        "PROTOCOL_ERROR"
    );

    // Conn 1 finishes hash batch -> transitions to Active (`InProgress`)
    write_wire_frame(&mut c1, 0x08, &encode_hash_batch(0, &hashes).unwrap()).await;
    let (t1, _) = read_wire_frame(&mut c1).await;
    assert_eq!(t1, 0x02);
    assert_eq!(server.session_state(tid), Some(TransferState::InProgress));

    // Cross-actor cancel by Bob MUST be refused with uniform `NOT_FOUND` (anti-oracle); owner Alice cancel succeeds
    assert_eq!(
        server
            .cancel_session(tid, Some("human:bob"))
            .unwrap_err()
            .error_code(),
        "NOT_FOUND"
    );
    assert!(server.cancel_session(tid, Some("human:alice")).is_ok());

    drop(c2);
    drop(c1);
    server.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
