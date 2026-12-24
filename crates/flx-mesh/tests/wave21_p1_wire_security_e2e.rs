//! Wave 21 Zero-Mock Transfer Wire P1-2 Regression Suite:
//! - `FRAME_FINALIZE` enforces `is_valid_identifier_slug` & `owned_tid` connection ownership
//! - `FRAME_CANCEL` passes connection's `owned_actor` and rejects foreign connections uniformly
//! - `cancel_session` enforces `owner_actor` synchronously under outer lock (no `try_lock` fail-open)
//!   with uniform `NOT_FOUND` across tenants.

use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::time::Duration;

use flx_core::QosClass;
use flx_mesh::{
    DEFAULT_CHUNK_SIZE_BYTES, SovereignTransferServer, TransferCarrier, TransferState,
    build_manifest_from_sandbox_file, encode_hash_batch,
};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("flx-w21-mesh-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

async fn write_wire_frame(s: &mut TcpStream, ftype: u8, payload: &[u8]) {
    let mut hdr = [0u8; 9];
    hdr[..4].copy_from_slice(b"FXT1");
    hdr[4] = ftype;
    hdr[5..9].copy_from_slice(&(payload.len() as u32).to_be_bytes());
    s.write_all(&hdr).await.unwrap();
    s.write_all(payload).await.unwrap();
    s.flush().await.unwrap();
}

async fn read_wire_frame(s: &mut TcpStream) -> (u8, Vec<u8>) {
    let mut hdr = [0u8; 9];
    s.read_exact(&mut hdr).await.unwrap();
    assert_eq!(&hdr[..4], b"FXT1");
    let len = u32::from_be_bytes([hdr[5], hdr[6], hdr[7], hdr[8]]) as usize;
    let mut body = vec![0u8; len];
    s.read_exact(&mut body).await.unwrap();
    (hdr[4], body)
}

#[tokio::test]
async fn p1_2_wire_finalize_ownership_and_sync_actor_cancel_without_oracle() {
    let dir = temp_dir("p12-wire");
    let src_file = dir.join("payload.bin");
    fs::write(&src_file, vec![0x42u8; 4096]).unwrap();

    let tid = "w21-p12-owned-001";
    let (manifest, hashes) = build_manifest_from_sandbox_file(
        &dir,
        "payload.bin",
        tid,
        DEFAULT_CHUNK_SIZE_BYTES,
        TransferCarrier::LanWifi,
        QosClass::Bulk,
    )
    .unwrap();

    let recv_dir = dir.join("recv");
    fs::create_dir_all(&recv_dir).unwrap();
    let server = SovereignTransferServer::start(
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
        recv_dir,
    )
    .await
    .unwrap();

    // Conn A offers transfer as `human:alice`
    let mut conn_a = TcpStream::connect(server.listen_addr).await.unwrap();
    let offer =
        serde_json::to_vec(&json!({ "manifest": manifest, "owner_actor": "human:alice" })).unwrap();
    write_wire_frame(&mut conn_a, 0x01, &offer).await;
    write_wire_frame(&mut conn_a, 0x08, &encode_hash_batch(0, &hashes).unwrap()).await;
    let (ack_type, _) = read_wire_frame(&mut conn_a).await;
    assert_eq!(ack_type, 0x02, "Conn A should receive FRAME_RESUME_PLAN");
    assert_eq!(server.session_state(tid), Some(TransferState::InProgress));

    // 1. Foreign Conn B sends invalid slug on FRAME_FINALIZE -> INVALID_TRANSFER_ID
    let mut conn_b1 = TcpStream::connect(server.listen_addr).await.unwrap();
    write_wire_frame(&mut conn_b1, 0x05, b"../escape").await;
    let (t_bad, b_bad) = read_wire_frame(&mut conn_b1).await;
    assert_eq!(t_bad, 0x07);
    assert_eq!(b_bad, b"INVALID_TRANSFER_ID");

    // 2. Foreign Conn B sends FRAME_FINALIZE for Conn A's live tid -> NOT_FOUND (identical to nonexistent)
    let mut conn_b2 = TcpStream::connect(server.listen_addr).await.unwrap();
    write_wire_frame(&mut conn_b2, 0x05, tid.as_bytes()).await;
    let (t_hijack, b_hijack) = read_wire_frame(&mut conn_b2).await;
    assert_eq!(t_hijack, 0x07);
    assert_eq!(b_hijack, b"NOT_FOUND");

    let mut conn_b3 = TcpStream::connect(server.listen_addr).await.unwrap();
    write_wire_frame(&mut conn_b3, 0x05, b"w21-nonexistent-999").await;
    let (t_miss, b_miss) = read_wire_frame(&mut conn_b3).await;
    assert_eq!(t_miss, 0x07);
    assert_eq!(b_miss, b_hijack);
    assert_eq!(
        server.session_state(tid),
        Some(TransferState::InProgress),
        "foreign FRAME_FINALIZE must NEVER destroy Conn A's active session"
    );

    // 3. Cross-actor cancel_session returns uniform NOT_FOUND (never fail-open, zero oracle)
    assert_eq!(
        server
            .cancel_session(tid, Some("ai:attacker"))
            .unwrap_err()
            .error_code(),
        "NOT_FOUND"
    );
    assert_eq!(
        server
            .cancel_session("w21-nonexistent-999", Some("ai:attacker"))
            .unwrap_err()
            .error_code(),
        "NOT_FOUND"
    );
    assert_eq!(server.session_state(tid), Some(TransferState::InProgress));

    // 4. Conn A itself sends FRAME_CANCEL (0x09) -> passes owned_actor ("human:alice") and succeeds cleanly (FRAME_COMPLETE 0x06)!
    write_wire_frame(&mut conn_a, 0x09, tid.as_bytes()).await;
    let (t_can, b_can) = read_wire_frame(&mut conn_a).await;
    assert_eq!(t_can, 0x06, "owner connection FRAME_CANCEL must succeed");
    assert_eq!(b_can, b"CANCELLED");
    tokio::time::sleep(Duration::from_millis(15)).await;
    assert_eq!(server.session_state(tid), None);

    server.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
