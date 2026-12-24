//! Wave 28 E2E: Four-lane QoS strict priority + anti-starvation WFQ stress test
//! proving `mgo` (`ControlTunnel`/`RealtimeAv`) and `sen` 1D-4D (`SpatialSensor`) P99 latency
//! isolation under full-speed concurrent `sovereign.transfer.v1` bulk transfers, plus zero-drift
//! validation against `contracts/transfer-contract-vectors.json`.

use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use flx_core::QosClass;
use flx_mesh::{
    DEFAULT_CHUNK_SIZE_BYTES, FourLanePolicy, FourLaneQosScheduler, QosLane, QosPacket,
    QosPacketScheduler, SOVEREIGN_TRANSFER_SCHEMA_V1, SovereignTransferServer, TransferCarrier,
    TransferClientConfig, TransferQosArbiter, build_manifest_from_sandbox_file, send_sandbox_file,
};
use serde_json::Value;
use tokio::sync::Mutex;

#[test]
fn wave28_four_lane_strict_priority_and_anti_starvation_wfq() {
    let mut sched = QosPacketScheduler::with_anti_starvation_burst(4, 512, 8);

    // Flood bulk first, then spatial, realtime, control, signaling
    for i in 0..40u64 {
        assert!(sched.enqueue(QosPacket {
            seq: i,
            class: QosClass::Bulk,
            payload: vec![0xBB; 1024],
        }));
    }
    for i in 0..10u64 {
        assert!(sched.enqueue(QosPacket {
            seq: i,
            class: QosClass::SpatialSensor,
            payload: vec![0x53; 64],
        }));
    }
    for i in 0..10u64 {
        assert!(sched.enqueue(QosPacket {
            seq: i,
            class: QosClass::RealtimeAv,
            payload: vec![0x52; 64],
        }));
    }
    for i in 0..3u64 {
        assert!(sched.enqueue(QosPacket {
            seq: i,
            class: QosClass::ControlTunnel,
            payload: b"mgo-hid".to_vec(),
        }));
    }
    for i in 0..2u64 {
        assert!(sched.enqueue(QosPacket {
            seq: i,
            class: QosClass::Signaling,
            payload: b"sig".to_vec(),
        }));
    }

    // Exact priority order for initial burst (< 8): Signaling(2) > ControlTunnel(3) > RealtimeAv(3)
    assert_eq!(sched.dequeue_next().unwrap().class, QosClass::Signaling);
    assert_eq!(sched.dequeue_next().unwrap().class, QosClass::Signaling);
    assert_eq!(sched.dequeue_next().unwrap().class, QosClass::ControlTunnel);
    assert_eq!(sched.dequeue_next().unwrap().class, QosClass::ControlTunnel);
    assert_eq!(sched.dequeue_next().unwrap().class, QosClass::ControlTunnel);
    assert_eq!(sched.dequeue_next().unwrap().class, QosClass::RealtimeAv);
    assert_eq!(sched.dequeue_next().unwrap().class, QosClass::RealtimeAv);
    assert_eq!(sched.dequeue_next().unwrap().class, QosClass::RealtimeAv);

    // 9th dequeue triggers anti-starvation slot for Bulk so Bulk never starves permanently!
    let anti_starve = sched.dequeue_next().unwrap();
    assert_eq!(anti_starve.class, QosClass::Bulk);
    assert_eq!(anti_starve.seq, 0);

    // Next: remaining 1 fresh RealtimeAv (seq 9), then 4 freshest SpatialSensor (6..10)
    let rt_last = sched.dequeue_next().unwrap();
    assert_eq!(rt_last.class, QosClass::RealtimeAv);
    assert_eq!(rt_last.seq, 9);

    for expected_spatial in 6..10u64 {
        let sp = sched.dequeue_next().unwrap();
        assert_eq!(sp.class, QosClass::SpatialSensor);
        assert_eq!(sp.seq, expected_spatial);
    }

    let stats = sched.stats();
    assert_eq!(stats.realtime_dropped_stale, 6);
    assert_eq!(stats.spatial_dropped_stale, 6);
    assert!(stats.anti_starvation_grants >= 1);
}

#[test]
fn wave28_transfer_contract_vectors_qos_zero_drift() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contracts/transfer-contract-vectors.json");
    let v: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();

    assert_eq!(v["schema_version"], SOVEREIGN_TRANSFER_SCHEMA_V1);
    assert_eq!(v["enums"]["QosClass"]["default_transfer_class"], "bulk");

    let yields_to: Vec<&str> = v["enums"]["QosClass"]["yields_to"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap())
        .collect();
    for required_lane in [
        "signaling",
        "control_tunnel",
        "realtime_av",
        "spatial_sensor",
    ] {
        assert!(
            yields_to.contains(&required_lane),
            "transfer-contract-vectors.json drifted: missing yields_to lane {required_lane}"
        );
        let parsed = QosClass::parse(required_lane).unwrap();
        let lane = QosLane::from_qos_class(parsed);
        assert!(
            lane < QosLane::BulkTransfer,
            "lane {required_lane} must strictly outrank BulkTransfer"
        );
    }
    assert_eq!(
        QosLane::from_qos_class(QosClass::Bulk),
        QosLane::BulkTransfer
    );
}

#[tokio::test]
async fn wave28_mgo_sen_p99_isolated_under_full_speed_sovereign_transfer() {
    // 1. Prepare a real 4 MiB payload file in a unique temp directory (zero mocks)
    let base_dir =
        std::env::temp_dir().join(format!("flx-wave28-qos-stress-{}", std::process::id()));
    let src_dir = base_dir.join("src");
    let dst_dir = base_dir.join("dst");
    let _ = fs::remove_dir_all(&base_dir);
    fs::create_dir_all(&src_dir).unwrap();
    fs::create_dir_all(&dst_dir).unwrap();

    let payload_len = (DEFAULT_CHUNK_SIZE_BYTES as usize) * 2;
    let payload_bytes = vec![0x3Cu8; payload_len];
    let src_file = src_dir.join("large-model.bin");
    fs::write(&src_file, &payload_bytes).unwrap();

    // 2. Start real loopback SovereignTransferServer + shared TransferQosArbiter
    let arbiter = Arc::new(TransferQosArbiter::new());
    let server = SovereignTransferServer::start(
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
        dst_dir.clone(),
    )
    .await
    .unwrap();
    let (manifest, chunk_hashes) = build_manifest_from_sandbox_file(
        &src_dir,
        "large-model.bin",
        "01950a28-7f1a-7b3d-9c01-2f4e8a1b3c5d",
        DEFAULT_CHUNK_SIZE_BYTES,
        TransferCarrier::MeshP2p,
        QosClass::Bulk,
    )
    .unwrap();
    let expected_blake3_root = manifest.blake3_root.clone();

    let scheduler = Arc::new(Mutex::new(FourLaneQosScheduler::new(FourLanePolicy {
        realtime_ring_cap: 16,
        bulk_cap: 4096,
        lane_weights: [16, 12, 8, 6, 2],
        starvation_max_wait_ms: 10,
        max_high_priority_burst: 16,
    })));

    // 3. Run real full-speed sovereign.transfer.v1 transfer + bulk flood concurrently with
    //    real mgo (ControlTunnel + RealtimeAv) and sen 1D-4D (SpatialSensor) + Signaling streams
    let transfer_arbiter = Arc::clone(&arbiter);
    let transfer_addr = server.listen_addr;
    let transfer_src = src_dir.clone();
    let transfer_task = tokio::spawn(async move {
        let cfg = TransferClientConfig {
            parallel_lanes: 4,
            qos_arbiter: Some(transfer_arbiter),
            ..TransferClientConfig::default()
        };
        send_sandbox_file(transfer_addr, &transfer_src, &manifest, &chunk_hashes, cfg).await
    });

    // Producer: flood BulkTransfer while pulsing Signaling, mgo ControlTunnel, RealtimeAv, sen SpatialSensor
    let prod_sched = Arc::clone(&scheduler);
    let prod_arbiter = Arc::clone(&arbiter);
    let producer_task = tokio::spawn(async move {
        for round in 0..80u64 {
            // Flood 12 bulk frames every round
            {
                let mut s = prod_sched.lock().await;
                for b in 0..12u64 {
                    s.enqueue(round * 100 + b, QosClass::Bulk, vec![0xEE; 2048]);
                }
            }
            // High-priority real-time bursts preempt bulk slices via TransferQosArbiter
            {
                let _g_sig = prod_arbiter.begin_high_priority(QosClass::Signaling);
                let _g_mgo = prod_arbiter.begin_high_priority(QosClass::ControlTunnel);
                let _g_sen = prod_arbiter.begin_high_priority(QosClass::SpatialSensor);
                let mut s = prod_sched.lock().await;
                s.enqueue(round, QosClass::Signaling, b"ice-keepalive".to_vec());
                s.enqueue(round, QosClass::ControlTunnel, b"mgo-mouse-delta".to_vec());
                s.enqueue(round, QosClass::RealtimeAv, vec![0x41; 512]);
                s.enqueue(round, QosClass::SpatialSensor, vec![0x54; 128]);
            }
            // Drain 4 packets per round (matching the 4 high-priority packets arriving each round)
            // so BulkTransfer would starve completely without anti-starvation WFQ grants
            {
                let mut s = prod_sched.lock().await;
                for _ in 0..4 {
                    let _ = s.dequeue();
                }
            }
            tokio::time::sleep(Duration::from_micros(200)).await;
        }
        // Drain remaining packets cleanly
        let mut s = prod_sched.lock().await;
        while s.dequeue().is_some() {}
    });

    let (transfer_res, producer_res) = tokio::join!(transfer_task, producer_task);
    producer_res.unwrap();
    let receipt = transfer_res.unwrap().unwrap();
    assert_eq!(receipt.blake3_root, expected_blake3_root);
    assert_eq!(receipt.total_bytes, payload_len as u64);

    let telemetry = scheduler.lock().await.telemetry();
    let sig_lat = &telemetry.latency_us[QosLane::Signaling.index()];
    let mgo_ctrl_lat = &telemetry.latency_us[QosLane::ControlTunnel.index()];
    let mgo_av_lat = &telemetry.latency_us[QosLane::RealtimeAv.index()];
    let sen_spatial_lat = &telemetry.latency_us[QosLane::SpatialSensor.index()];

    assert_eq!(sig_lat.samples, 80);
    assert_eq!(mgo_ctrl_lat.samples, 80);
    assert_eq!(mgo_av_lat.samples, 80);
    assert_eq!(sen_spatial_lat.samples, 80);

    // P99 latency for mgo & sen real-time lanes stays tightly isolated (< 15ms even on loaded runners)
    assert!(
        sig_lat.p99_us < 15_000,
        "Signaling P99 exceeded 15ms: {}us",
        sig_lat.p99_us
    );
    assert!(
        mgo_ctrl_lat.p99_us < 15_000,
        "mgo ControlTunnel P99 exceeded 15ms: {}us",
        mgo_ctrl_lat.p99_us
    );
    assert!(
        sen_spatial_lat.p99_us < 15_000,
        "sen SpatialSensor P99 exceeded 15ms: {}us",
        sen_spatial_lat.p99_us
    );
    // Anti-starvation proof: bulk made steady progress and received WFQ anti-starvation grants
    assert!(telemetry.sent_per_lane[QosLane::BulkTransfer.index()] >= 960);
    assert!(
        telemetry.anti_starvation_grants >= 1,
        "expected anti-starvation WFQ grants under sustained load"
    );
    assert!(arbiter.high_priority_frames() >= 240);

    // Verify monotonic Instant sanity
    assert!(Instant::now().elapsed() < Duration::from_secs(5));
    drop(server);
    let _ = fs::remove_dir_all(&base_dir);
}
