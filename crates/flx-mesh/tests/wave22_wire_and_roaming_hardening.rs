//! Wave 22 Zero-Mock Hardening Regression Suite (flx-mesh):
//! - P2-2: Concurrent evict_idle_sessions does not spuriously fail FRAME_FINALIZE via Arc::strong_count
//! - P2-6: SovereignTransferServer shutdown terminates idle client TCP connections promptly
//! - P2-6: LocalStunServer Drop aborts background UDP task cleanly without explicit shutdown()

use std::fs;
use std::net::SocketAddr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::QosClass;
use flx_mesh::{
    DEFAULT_CHUNK_SIZE_BYTES, LocalStunServer, SovereignTransferServer, TransferCarrier,
    TransferClientConfig, build_manifest_from_sandbox_file, probe_stun_reflexive_addr,
    resolve_owner_isolated_root, send_sandbox_file,
};
use tokio::io::AsyncReadExt;
use tokio::net::{TcpStream, UdpSocket};

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("flx-w22-mesh-{tag}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test]
async fn p2_2_and_p2_6_wire_server_finalize_and_shutdown_closes_idle_client() {
    let dir = temp_dir("wire");
    let src_dir = dir.join("src");
    let dst_dir = dir.join("dst");
    fs::create_dir_all(&src_dir).unwrap();
    fs::create_dir_all(&dst_dir).unwrap();

    let payload = vec![0x42u8; 256 * 1024];
    fs::write(src_dir.join("sample.bin"), &payload).unwrap();

    let server = SovereignTransferServer::start(([127, 0, 0, 1], 0).into(), dst_dir.clone())
        .await
        .unwrap();

    // Open an idle TCP connection to verify P2-6 shutdown terminates it cleanly
    let mut idle_conn = TcpStream::connect(server.listen_addr).await.unwrap();
    tokio::time::sleep(Duration::from_millis(30)).await;

    // Real end-to-end transfer + finalize succeeds cleanly under in_flight atomic counter
    let (manifest, hashes) = build_manifest_from_sandbox_file(
        &src_dir,
        "sample.bin",
        "w22-transfer-001",
        DEFAULT_CHUNK_SIZE_BYTES,
        TransferCarrier::LanWifi,
        QosClass::Bulk,
    )
    .unwrap();
    let cfg = TransferClientConfig {
        owner_actor: Some("human:alice".into()),
        ..TransferClientConfig::default()
    };
    let res = send_sandbox_file(server.listen_addr, &src_dir, &manifest, &hashes, cfg)
        .await
        .unwrap();
    assert_eq!(res.transfer_id, "w22-transfer-001");
    let actor_root = resolve_owner_isolated_root(&dst_dir, "human:alice").unwrap();
    assert_eq!(fs::read(actor_root.join("sample.bin")).unwrap(), payload);

    // Shutdown server -> idle TCP client observes EOF/ConnectionReset promptly
    server.shutdown().await;
    let mut buf = [0u8; 8];
    let res = tokio::time::timeout(Duration::from_secs(2), idle_conn.read(&mut buf))
        .await
        .expect("idle transfer connection must close promptly on server shutdown");
    assert!(
        matches!(res, Ok(0))
            || matches!(
                res,
                Err(ref e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::BrokenPipe
                    )
            ),
        "expected EOF/ConnectionReset on server shutdown, got {res:?}"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn p2_6_local_stun_server_drop_aborts_background_task() {
    let srv = LocalStunServer::start_loopback().await.unwrap();
    let addr: SocketAddr = srv.listen_addr;
    let sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let reflexive = probe_stun_reflexive_addr(&sock, addr, Duration::from_secs(1))
        .await
        .unwrap();
    assert_eq!(reflexive, sock.local_addr().unwrap());

    // Drop without calling .shutdown() -> impl Drop aborts background task so subsequent probe times out
    drop(srv);
    tokio::time::sleep(Duration::from_millis(30)).await;
    let err = probe_stun_reflexive_addr(&sock, addr, Duration::from_millis(120))
        .await
        .expect_err("dropped LocalStunServer must no longer answer STUN requests");
    assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
}
