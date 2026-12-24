//! Wave 15A Independent Security Audit Negative-Control Regression Suite (`flx-mesh`):
//! - P1-2 (RSI #12): Pre-read `meta.len() > MAX_PART_META_BYTES` OOM guard, `.bak` symlink
//!   fail-closed refusal, and strong `PartMetaState` schema validation preserving healthy `.bak`.
//! - P1-4: 10 GiB (`5120` chunks) compact binary `FRAME_HASH_BATCH` framing, per-connection 1-offer
//!   cap, duplicate active `FRAME_OFFER` rejection, and `in_progress_hashers <= MAX_PARALLEL_LANES`.
//! - P1-5: UDP discovery pre-eviction per-IP/global PPS rate limits and anti-cross-IP `node_id` hijack.
//! - P2-5: Loopback-only default enforcement on `SovereignTransferServer::start`.

use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::os::unix::fs::symlink;
use std::path::PathBuf;

use flx_core::QosClass;
use flx_core::config::read_regular_file_nofollow_bounded;
use flx_mesh::{
    HASH_BATCH_MAX_COUNT, LanAnnounceFrame, LanPeerRegistry, MAX_DISCOVERY_PPS_PER_IP,
    MAX_PARALLEL_LANES, MAX_PART_META_BYTES, MIN_CHUNK_SIZE_BYTES, SOVEREIGN_TRANSFER_SCHEMA_V1,
    SovereignTransferServer, TransferCarrier, TransferPartReceiver,
    build_manifest_from_sandbox_file, decode_hash_batch, encode_announce_datagram,
    encode_hash_batch,
};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

fn temp_dir(tag: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("flx-w15a-audit-mesh-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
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

#[test]
fn p1_2_rsi12_oversized_meta_bak_symlink_and_strong_schema_guard() {
    let dir = temp_dir("p1-2");
    let src = dir.join("src");
    let dst = dir.join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&dst).unwrap();

    // Create 3 MiB file (3 x 1 MiB chunks) and commit chunks 0 & 1 so `.bak` holds chunk 0.
    let raw = vec![0x5Au8; 3 * 1024 * 1024];
    fs::write(src.join("sample.bin"), &raw).unwrap();
    let tid = "p12-rsi12-test-0001";
    let (manifest, hashes) = build_manifest_from_sandbox_file(
        &src,
        "sample.bin",
        tid,
        MIN_CHUNK_SIZE_BYTES,
        TransferCarrier::LanWifi,
        QosClass::Bulk,
    )
    .unwrap();

    let (mut recv, _) =
        TransferPartReceiver::prepare(&dst, manifest.clone(), hashes.clone()).unwrap();
    assert!(!recv.write_verified_chunk(0, &raw[..1024 * 1024]).unwrap());
    assert!(
        !recv
            .write_verified_chunk(1, &raw[1024 * 1024..2 * 1024 * 1024])
            .unwrap()
    );
    let meta_path = recv.meta_path().to_path_buf();
    let bak_path = flx_core::backup_path_for(&meta_path);
    drop(recv);
    assert!(bak_path.exists());

    // 1. Overwrite primary `.meta.json` with valid-JSON-but-invalid-schema `{}`:
    //    re-preparing MUST recover chunk 0 from `.bak` and MUST NOT rotate `{}` over `.bak`.
    fs::write(&meta_path, b"{}").unwrap();
    let (recv2, plan2) =
        TransferPartReceiver::prepare(&dst, manifest.clone(), hashes.clone()).unwrap();
    assert_eq!(plan2.completed_chunks, 1);
    assert_eq!(plan2.missing_chunks, vec![1, 2]);
    let bak_after = fs::read_to_string(&bak_path).unwrap();
    assert_ne!(
        bak_after.trim(),
        "{}",
        "invalid-schema JSON must not overwrite healthy .bak"
    );
    drop(recv2);

    // 2. Oversized `.meta.json` (> MAX_PART_META_BYTES) without `.bak` -> rejected pre-read!
    let _ = fs::remove_file(&bak_path);
    let oversized = vec![b' '; (MAX_PART_META_BYTES as usize) + 4096];
    fs::write(&meta_path, &oversized).unwrap();
    assert!(read_regular_file_nofollow_bounded(&meta_path, MAX_PART_META_BYTES).is_err());
    let err = TransferPartReceiver::prepare(&dst, manifest.clone(), hashes.clone()).unwrap_err();
    assert_eq!(err.error_code(), "BUDGET_EXCEEDED");

    // 3. Corrupt primary `.meta.json` + symlink `.meta.json.bak` -> fail-closed SYMLINK_REFUSED!
    fs::write(&meta_path, b"{corrupt").unwrap();
    symlink(src.join("sample.bin"), &bak_path).unwrap();
    let sym_err =
        TransferPartReceiver::prepare(&dst, manifest.clone(), hashes.clone()).unwrap_err();
    assert_eq!(sym_err.error_code(), "SYMLINK_REFUSED");

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn p1_4_and_p2_5_wire_dos_10gib_hash_batches_and_loopback_default() {
    let dir = temp_dir("p1-4");
    let src = dir.join("src");
    let dst = dir.join("dst");
    fs::create_dir_all(&src).unwrap();
    fs::create_dir_all(&dst).unwrap();

    // P2-5: Non-loopback cleartext bind MUST be refused fail-closed.
    let bad_bind = SovereignTransferServer::start(
        SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0),
        dst.clone(),
    )
    .await
    .unwrap_err();
    assert_eq!(bad_bind.error_code(), "UNTRUSTED_CALLER");

    // P1-4a: 10 GiB spec (5120 x 2 MiB chunks) encodes into 2 compact batches each <= 131 KiB.
    let fake_10gib_hashes: Vec<[u8; 32]> = (0..5120u32)
        .map(|i| *blake3::hash(&i.to_le_bytes()).as_bytes())
        .collect();
    let b1 = encode_hash_batch(0, &fake_10gib_hashes[..HASH_BATCH_MAX_COUNT]).unwrap();
    let b2 = encode_hash_batch(
        HASH_BATCH_MAX_COUNT as u32,
        &fake_10gib_hashes[HASH_BATCH_MAX_COUNT..],
    )
    .unwrap();
    assert!(b1.len() <= 131_080);
    assert!(b2.len() <= 131_080);
    let (s1, d1) = decode_hash_batch(&b1).unwrap();
    let (s2, d2) = decode_hash_batch(&b2).unwrap();
    assert_eq!((s1, d1.len(), s2, d2.len()), (0, 4096, 4096, 1024));

    // P1-4b: Live server DoS bounds (1 offer per conn, no duplicate active offer, <= 4 active hashers).
    let payload = vec![0x33u8; 5 * 1024 * 1024]; // 5 x 1 MiB chunks
    fs::write(src.join("five.bin"), &payload).unwrap();
    let tid = "p14-wire-dos-0001";
    let (manifest, hashes) = build_manifest_from_sandbox_file(
        &src,
        "five.bin",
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

    // Open control connection 1 and send valid OFFER + HASH_BATCH.
    let mut ctrl1 = TcpStream::connect(server.listen_addr).await.unwrap();
    let offer_bytes = serde_json::to_vec(&json!({ "manifest": manifest })).unwrap();
    write_wire_frame(&mut ctrl1, 0x01, &offer_bytes).await;
    write_wire_frame(&mut ctrl1, 0x08, &encode_hash_batch(0, &hashes).unwrap()).await;
    let (resp_t, _) = read_wire_frame(&mut ctrl1).await;
    assert_eq!(resp_t, 0x02, "expected FRAME_RESUME_PLAN");

    // Duplicate active OFFER for same `tid` from conn 2 MUST fail with DUPLICATE_TRANSFER_ID.
    let mut ctrl2 = TcpStream::connect(server.listen_addr).await.unwrap();
    write_wire_frame(&mut ctrl2, 0x01, &offer_bytes).await;
    let (dup_t, dup_body) = read_wire_frame(&mut ctrl2).await;
    assert_eq!(dup_t, 0x07);
    assert_eq!(dup_body, b"DUPLICATE_TRANSFER_ID");

    // Unbounded hasher flood: open 4 partial chunks (allowed), then 5th MUST be rejected (`status=0`).
    let mut lane = TcpStream::connect(server.listen_addr).await.unwrap();
    let tb = tid.as_bytes();
    for chunk_idx in 0..(MAX_PARALLEL_LANES as u32 + 1) {
        let mut frame = Vec::new();
        frame.extend_from_slice(&(tb.len() as u16).to_be_bytes());
        frame.extend_from_slice(tb);
        frame.extend_from_slice(&chunk_idx.to_be_bytes());
        frame.extend_from_slice(&0u32.to_be_bytes()); // slice_off = 0
        frame.push(0); // is_last = false
        frame.push(0x42); // 1 byte
        write_wire_frame(&mut lane, 0x03, &frame).await;
    }
    let (ack_t, ack_body) = read_wire_frame(&mut lane).await;
    assert_eq!(ack_t, 0x04);
    assert_eq!(
        u32::from_be_bytes([ack_body[0], ack_body[1], ack_body[2], ack_body[3]]),
        MAX_PARALLEL_LANES as u32
    );
    assert_eq!(ack_body[4], 0, "5th concurrent hasher must be rejected");

    // Second OFFER on same conn 1 MUST be rejected with BUDGET_EXCEEDED.
    write_wire_frame(&mut ctrl1, 0x01, &offer_bytes).await;
    let (spam_t, spam_body) = read_wire_frame(&mut ctrl1).await;
    assert_eq!(spam_t, 0x07);
    assert_eq!(spam_body, b"BUDGET_EXCEEDED");

    drop(lane);
    drop(ctrl2);
    drop(ctrl1);
    server.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn p1_5_udp_discovery_rate_limit_and_anti_cross_ip_node_id_hijack() {
    let mut reg = LanPeerRegistry::new(30_000);
    let victim_ip = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10));
    let attacker_ip = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 99));

    let leg_frame = encode_announce_datagram(&LanAnnounceFrame {
        schema_version: SOVEREIGN_TRANSFER_SCHEMA_V1.to_string(),
        node_id: "node-victim".to_string(),
        device_name: "Studio-Mac".to_string(),
        pubkey_fingerprint: "fp-victim-1".to_string(),
        transfer_port: 41234,
        carriers: vec![TransferCarrier::LanWifi],
        announced_at_unix_ms: 10_000,
    })
    .unwrap();
    assert!(reg.ingest_datagram(&leg_frame, victim_ip, 10_000).is_ok());

    // Cross-IP hijack reusing `node-victim` MUST be rejected fail-closed.
    let hijack_frame = encode_announce_datagram(&LanAnnounceFrame {
        schema_version: SOVEREIGN_TRANSFER_SCHEMA_V1.to_string(),
        node_id: "node-victim".to_string(),
        device_name: "Evil-Box".to_string(),
        pubkey_fingerprint: "fp-attacker-9".to_string(),
        transfer_port: 49999,
        carriers: vec![TransferCarrier::LanWifi],
        announced_at_unix_ms: 10_500,
    })
    .unwrap();
    let err = reg
        .ingest_datagram(&hijack_frame, attacker_ip, 10_500)
        .unwrap_err();
    assert_eq!(err.error_code(), "UNTRUSTED_CALLER");
    let peers = reg.list();
    assert_eq!(peers.len(), 1);
    assert_eq!(peers[0].source_ip, victim_ip);
    assert_eq!(peers[0].transfer_port, 41234);
    assert_eq!(peers[0].pubkey_fingerprint, "fp-victim-1");

    // Per-IP PPS rate limit (enforced BEFORE eviction/JSON parse even on garbage datagrams).
    let flood_ip = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 77));
    for _ in 0..MAX_DISCOVERY_PPS_PER_IP {
        let e = reg
            .ingest_datagram(b"GARBAGE", flood_ip, 11_000)
            .unwrap_err();
        assert_eq!(e.error_code(), "PROTOCOL_ERROR");
    }
    let rl_err = reg
        .ingest_datagram(&leg_frame, flood_ip, 11_000)
        .unwrap_err();
    assert_eq!(rl_err.error_code(), "BUDGET_EXCEEDED");
}
