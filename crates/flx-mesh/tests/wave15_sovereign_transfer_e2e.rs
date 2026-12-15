//! Wave 15A Zero-Mock E2E Verification Suite for `sovereign.transfer.v1` (`flx-mesh`):
//! 1. Real 6 MiB multi-chunk transfer with 50% disconnect -> `chunk_bitmap` resume (cross-carrier
//!    `usb_mgo` -> `lan_wifi`) + RSI #09 `.bak` recovery + SHA-256/BLAKE3 byte parity + 0-byte skip.
//! 2. Lock-free 4-lane QoS arbiter proving `Bulk` yields to `ControlTunnel`/`RealtimeAv`.
//! 3. Dynamic port `0` LAN discovery over real UDP sockets + per-IP cap & RSI #06 guard.
//! 4. Negative controls: path traversal, drive letters, Unicode BiDi `\u{202E}`, dangling/live symlinks.

use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use flx_core::QosClass;
use flx_mesh::{
    LanAnnounceFrame, LanDiscoveryService, LanPeerRegistry, MAX_PEERS_PER_IP, MIN_CHUNK_SIZE_BYTES,
    SOVEREIGN_TRANSFER_SCHEMA_V1, SovereignTransferServer, TransferCarrier, TransferClientConfig,
    TransferQosArbiter, bind_dynamic_transfer_port, build_manifest_from_sandbox_file,
    encode_announce_datagram, encode_hex, open_regular_file_nofollow, resolve_confined_path,
    send_sandbox_file, validate_safe_rel_path,
};
use sha2::{Digest, Sha256};

fn make_temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("flx-w15a-mesh-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn sha256_file_hex(path: &std::path::Path) -> String {
    let data = fs::read(path).unwrap();
    encode_hex(&Sha256::digest(&data))
}

#[tokio::test]
async fn wave15_6mib_chunked_resume_cross_carrier_and_zero_byte_skip_e2e() {
    let dir = make_temp_dir("resume6m");
    let src_root = dir.join("src");
    let dst_root = dir.join("dst");
    fs::create_dir_all(src_root.join("media")).unwrap();
    fs::create_dir_all(&dst_root).unwrap();

    // Real 6 MiB file (6 x 1 MiB distinct chunks so 50% drop = exact 3 MiB).
    let total_len = 6 * 1024 * 1024usize;
    let mut payload = vec![0u8; total_len];
    for (i, b) in payload.iter_mut().enumerate() {
        *b = ((i / 4096).wrapping_mul(31).wrapping_add(i % 251)) as u8;
    }
    let src_file = src_root.join("media/demo_6mib.bin");
    fs::write(&src_file, &payload).unwrap();
    let expected_sha256 = sha256_file_hex(&src_file);

    // Phase 1: Start over `usb_mgo` carrier, drop forcibly at 50% (3 of 6 chunks).
    let tid = "w15a-resume-6mib-0001";
    let (manifest_usb, chunk_hashes) = build_manifest_from_sandbox_file(
        &src_root,
        "media/demo_6mib.bin",
        tid,
        MIN_CHUNK_SIZE_BYTES,
        TransferCarrier::UsbMgo,
        QosClass::Bulk,
    )
    .unwrap();
    assert_eq!(manifest_usb.total_bytes, total_len as u64);
    assert_eq!(manifest_usb.chunk_count, 6);

    let server = SovereignTransferServer::start(
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
        dst_root.clone(),
    )
    .await
    .unwrap();
    assert_ne!(server.listen_addr.port(), 0);
    assert_ne!(server.listen_addr.port(), 53317);

    let drop_res = send_sandbox_file(
        server.listen_addr,
        &src_root,
        &manifest_usb,
        &chunk_hashes,
        TransferClientConfig {
            parallel_lanes: 3,
            max_chunks_before_drop: Some(3),
            qos_arbiter: None,
            owner_actor: None,
        },
    )
    .await;
    assert!(drop_res.is_err(), "Phase 1 must stop at 50%");

    let final_dst = dst_root.join("media/demo_6mib.bin");
    let part_path = dst_root.join(format!("media/.mgo_flx_{tid}.flxpart"));
    let meta_path = dst_root.join(format!("media/.mgo_flx_{tid}.meta.json"));
    assert!(
        !final_dst.exists(),
        "final file must not exist mid-transfer"
    );
    assert!(part_path.exists(), ".flxpart must exist for resume");
    assert_eq!(
        fs::metadata(&part_path).unwrap().permissions().mode() & 0o777,
        0o600
    );

    // Corrupt primary `.meta.json` to prove RSI #09 `.bak` recovery preserves resume progress.
    fs::write(&meta_path, b"{corrupted-meta").unwrap();

    // Phase 2: Cross-carrier handoff (`usb_mgo` -> `lan_wifi`) with same `transfer_id` + `blake3_root`.
    let (manifest_wifi, _) = build_manifest_from_sandbox_file(
        &src_root,
        "media/demo_6mib.bin",
        tid,
        MIN_CHUNK_SIZE_BYTES,
        TransferCarrier::LanWifi,
        QosClass::Bulk,
    )
    .unwrap();
    assert_eq!(manifest_wifi.blake3_root, manifest_usb.blake3_root);

    let arbiter = Arc::new(TransferQosArbiter::new());
    let arb_bg = Arc::clone(&arbiter);
    let qos_task = tokio::spawn(async move {
        for _ in 0..4 {
            let _guard = arb_bg.begin_high_priority(QosClass::ControlTunnel);
            tokio::time::sleep(Duration::from_millis(3)).await;
        }
    });

    let receipt = send_sandbox_file(
        server.listen_addr,
        &src_root,
        &manifest_wifi,
        &chunk_hashes,
        TransferClientConfig {
            parallel_lanes: 4,
            max_chunks_before_drop: None,
            qos_arbiter: Some(Arc::clone(&arbiter)),
            owner_actor: None,
        },
    )
    .await
    .unwrap();
    let _ = qos_task.await;

    assert!(!receipt.skipped_zero_bytes);
    assert!(
        receipt.bytes_transferred <= 4 * 1024 * 1024
            && receipt.bytes_transferred >= 3 * 1024 * 1024,
        "expected resume of only missing chunks (3-4 MiB), got {}",
        receipt.bytes_transferred
    );
    assert!(final_dst.exists(), "final file must be atomically renamed");
    assert!(
        !part_path.exists(),
        ".flxpart must be cleaned up after finalize"
    );
    assert!(
        !meta_path.exists(),
        ".meta.json must be cleaned up after finalize"
    );
    assert_eq!(sha256_file_hex(&final_dst), expected_sha256);
    assert_eq!(
        encode_hex(blake3::hash(&fs::read(&final_dst).unwrap()).as_bytes()),
        manifest_wifi.files[0].blake3
    );

    // Phase 3: Re-send identical file -> 0-byte instant skip!
    let skip_receipt = send_sandbox_file(
        server.listen_addr,
        &src_root,
        &manifest_wifi,
        &chunk_hashes,
        TransferClientConfig::default(),
    )
    .await
    .unwrap();
    assert!(skip_receipt.skipped_zero_bytes);
    assert_eq!(skip_receipt.bytes_transferred, 0);
    assert_eq!(skip_receipt.chunks_transferred, 0);

    server.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave15_qos_bulk_yields_immediately_to_control_and_realtime_av() {
    let arbiter = Arc::new(TransferQosArbiter::new());
    let guard = arbiter.begin_high_priority(QosClass::RealtimeAv);
    let arb_bulk = Arc::clone(&arbiter);
    let bulk_task = tokio::spawn(async move {
        arb_bulk.yield_if_preempted(QosClass::Bulk).await;
    });
    tokio::time::sleep(Duration::from_millis(8)).await;
    assert!(arbiter.bulk_yields() >= 1);
    assert_eq!(arbiter.bulk_slices_sent(), 0);
    drop(guard);
    bulk_task.await.unwrap();
    assert_eq!(arbiter.bulk_slices_sent(), 1);
    assert_eq!(arbiter.high_priority_frames(), 1);
}

#[tokio::test]
async fn wave15_dynamic_port_zero_lan_discovery_and_per_ip_caps() {
    let (listener, dyn_port) = bind_dynamic_transfer_port(IpAddr::V4(Ipv4Addr::LOCALHOST))
        .await
        .unwrap();
    assert_ne!(dyn_port, 0);
    assert_ne!(dyn_port, 53317);
    drop(listener);

    let svc_a = LanDiscoveryService::start(
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
        None,
        dyn_port,
    )
    .await
    .unwrap();
    let svc_b = LanDiscoveryService::start(
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
        None,
        dyn_port + 1,
    )
    .await
    .unwrap();

    svc_a
        .announce_to(
            svc_b.local_udp_addr,
            "node-alpha",
            "MacBook-Pro",
            "fp-alpha-001",
        )
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(40)).await;
    let peers = svc_b.discovered_peers();
    assert_eq!(peers.len(), 1);
    assert_eq!(peers[0].node_id, "node-alpha");
    assert_eq!(peers[0].transfer_port, dyn_port);
    assert!(!peers[0].pubkey_verified, "RSI #06: never self-verified");

    let mut reg = LanPeerRegistry::new(30_000);
    let ip = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50));
    for i in 0..MAX_PEERS_PER_IP {
        let frame = LanAnnounceFrame {
            schema_version: SOVEREIGN_TRANSFER_SCHEMA_V1.to_string(),
            node_id: format!("peer-{i}"),
            device_name: format!("dev-{i}"),
            pubkey_fingerprint: format!("fp-{i}"),
            transfer_port: 41000 + i as u16,
            carriers: vec![TransferCarrier::LanWifi],
            announced_at_unix_ms: 1000,
        };
        let raw = encode_announce_datagram(&frame).unwrap();
        assert!(reg.ingest_datagram(&raw, ip, 1000).is_ok());
    }
    let overflow = encode_announce_datagram(&LanAnnounceFrame {
        schema_version: SOVEREIGN_TRANSFER_SCHEMA_V1.to_string(),
        node_id: "peer-overflow".to_string(),
        device_name: "dev-overflow".to_string(),
        pubkey_fingerprint: "fp-overflow".to_string(),
        transfer_port: 41999,
        carriers: vec![TransferCarrier::LanWifi],
        announced_at_unix_ms: 1000,
    })
    .unwrap();
    assert_eq!(
        reg.ingest_datagram(&overflow, ip, 1000)
            .unwrap_err()
            .error_code(),
        "BUDGET_EXCEEDED"
    );

    let forged = b"FLXD1\n{\"schema_version\":\"sovereign.transfer.v1\",\"node_id\":\"evil\",\"device_name\":\"x\",\"pubkey_fingerprint\":\"fp\",\"transfer_port\":42000,\"pubkey_verified\":true}";
    assert_eq!(
        reg.ingest_datagram(forged, ip, 1000)
            .unwrap_err()
            .error_code(),
        "UNTRUSTED_CALLER"
    );

    svc_a.shutdown().await;
    svc_b.shutdown().await;
}

#[test]
fn wave15_dangling_and_live_symlink_and_path_guards() {
    let dir = make_temp_dir("symlinks");
    let real_file = dir.join("real.txt");
    fs::write(&real_file, b"secret").unwrap();
    let live_link = dir.join("live_link.txt");
    symlink(&real_file, &live_link).unwrap();
    let dangling_link = dir.join("dangling_link.txt");
    symlink(dir.join("nonexistent_target.txt"), &dangling_link).unwrap();

    assert_eq!(
        resolve_confined_path(&dir, "live_link.txt")
            .unwrap_err()
            .error_code(),
        "SYMLINK_REFUSED"
    );
    assert_eq!(
        resolve_confined_path(&dir, "dangling_link.txt")
            .unwrap_err()
            .error_code(),
        "SYMLINK_REFUSED"
    );
    assert_eq!(
        open_regular_file_nofollow(&dangling_link)
            .unwrap_err()
            .error_code(),
        "SYMLINK_REFUSED"
    );
    for bad in [
        "../etc/passwd",
        "videos/../../secret",
        "/etc/passwd",
        "C:/Windows/System32/cmd.exe",
        "dir\\sub\\file.bin",
        "invoice_\u{202E}gpj.exe",
        "bad\0name.txt",
    ] {
        assert_eq!(
            validate_safe_rel_path(bad).unwrap_err().error_code(),
            "UNSAFE_PATH",
            "expected UNSAFE_PATH for {bad:?}"
        );
    }
    let _ = fs::remove_dir_all(&dir);
}
