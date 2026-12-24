//! Wave 85A zero-mock real async UDP E2E suite for `flx-mesh` concurrent multi-path probing
//! + bounded delay-tolerant outage queue (`DtnOutageQueue`):
//! 1. 3-path concurrent probing (`WifiDirect` / `CellularDirect` / `RelayBackup`), EWMA latency &
//!    loss scoring, automatic best-path selection, and seamless failover across real UDP sockets.
//! 2. Total 3-path blackout (elevator/tunnel outage) -> bounded DTN buffering -> any-path recovery
//!    -> 100% in-order, 0-loss, 0-reorder replay of all critical control frames.
//! 3. Strict anti-OOM bounded cap (`max_frames` & `max_bytes`), priority-aware low-priority
//!    eviction, `CriticalControl` backpressure protection, and oversized-frame rejection.

#[path = "support/wave85a_udp_path.rs"]
mod udp_path;

use std::time::Duration;

use flx_mesh::{
    CandidatePathKind, DtnEnqueueOutcome, DtnPriority, DtnQueueConfig, MultipathDtnConfig,
    MultipathDtnPeer, MultipathDtnSession,
};
use udp_path::{DelayedFaultableUdpPath, path_spec, test_circle_key, wait_for_condition};

#[tokio::test]
async fn e2e_1_three_path_concurrent_probing_ewma_selection_and_seamless_switch() {
    let key = test_circle_key(0x11);
    let sid = [0x85u8; 16];
    let peer = MultipathDtnPeer::start_loopback("personal", key.clone(), sid)
        .await
        .unwrap();

    // Real loopback UDP paths with distinct physical latencies: Wi-Fi (1ms), 5G (18ms), Relay (38ms).
    let wifi = DelayedFaultableUdpPath::start_loopback(peer.listen_addr, 1)
        .await
        .unwrap();
    let cell = DelayedFaultableUdpPath::start_loopback(peer.listen_addr, 18)
        .await
        .unwrap();
    let relay = DelayedFaultableUdpPath::start_loopback(peer.listen_addr, 38)
        .await
        .unwrap();

    let cfg = MultipathDtnConfig {
        probe_interval: Duration::from_millis(20),
        probe_timeout: Duration::from_millis(120),
        retransmit_interval: Duration::from_millis(20),
        outage_timeout_threshold: 2,
        switch_hysteresis_us: 3_000,
        dtn: DtnQueueConfig::default(),
    };
    let session = MultipathDtnSession::start_loopback(
        "personal",
        key,
        sid,
        vec![
            path_spec(1, CandidatePathKind::WifiDirect, wifi.entry_addr),
            path_spec(2, CandidatePathKind::CellularDirect, cell.entry_addr),
            path_spec(3, CandidatePathKind::RelayBackup, relay.entry_addr),
        ],
        cfg,
    )
    .await
    .unwrap();

    let ready = wait_for_condition(Duration::from_secs(2), || async {
        let t = session.telemetry().await.unwrap();
        t.paths.iter().all(|p| p.probes_acked >= 2)
            && t.active_path_kind == Some(CandidatePathKind::WifiDirect)
    })
    .await;
    assert!(
        ready,
        "all 3 paths must probe concurrently & select WifiDirect"
    );

    let t0 = session.telemetry().await.unwrap();
    assert!(t0.paths[0].ewma_rtt_us < t0.paths[1].ewma_rtt_us);
    assert!(t0.paths[1].ewma_rtt_us < t0.paths[2].ewma_rtt_us);

    for seq in 1u64..=10 {
        let out = session
            .enqueue_frame(
                DtnPriority::CriticalControl,
                format!("wifi-{seq}").into_bytes(),
            )
            .await
            .unwrap();
        assert!(matches!(out, DtnEnqueueOutcome::Enqueued { .. }));
    }
    session
        .wait_all_acked(Duration::from_secs(2))
        .await
        .unwrap();

    // Blackhole WifiDirect -> seamless automatic failover to CellularDirect.
    wifi.set_blackhole(true);
    let switched_cell = wait_for_condition(Duration::from_secs(2), || async {
        session.telemetry().await.unwrap().active_path_kind
            == Some(CandidatePathKind::CellularDirect)
    })
    .await;
    assert!(switched_cell, "must fail over seamlessly to CellularDirect");

    for seq in 11u64..=20 {
        let out = session
            .enqueue_frame(
                DtnPriority::CriticalControl,
                format!("cell-{seq}").into_bytes(),
            )
            .await
            .unwrap();
        assert!(matches!(out, DtnEnqueueOutcome::Enqueued { .. }));
    }
    session
        .wait_all_acked(Duration::from_secs(2))
        .await
        .unwrap();

    // Also blackhole CellularDirect -> seamless failover to RelayBackup.
    cell.set_blackhole(true);
    let switched_relay = wait_for_condition(Duration::from_secs(2), || async {
        session.telemetry().await.unwrap().active_path_kind == Some(CandidatePathKind::RelayBackup)
    })
    .await;
    assert!(switched_relay, "must fail over seamlessly to RelayBackup");

    for seq in 21u64..=30 {
        let out = session
            .enqueue_frame(
                DtnPriority::CriticalControl,
                format!("relay-{seq}").into_bytes(),
            )
            .await
            .unwrap();
        assert!(matches!(out, DtnEnqueueOutcome::Enqueued { .. }));
    }
    session
        .wait_all_acked(Duration::from_secs(2))
        .await
        .unwrap();

    // Recover WifiDirect at 2ms -> auto-promote back to fastest path without blackholing Relay.
    wifi.set_delay_ms(2);
    wifi.set_blackhole(false);
    let promoted_wifi = wait_for_condition(Duration::from_secs(2), || async {
        session.telemetry().await.unwrap().active_path_kind == Some(CandidatePathKind::WifiDirect)
    })
    .await;
    assert!(promoted_wifi, "must auto-promote back to fast WifiDirect");

    let delivered = peer.delivered_critical_frames().await;
    assert_eq!(delivered.len(), 30);
    for (idx, frame) in delivered.iter().enumerate() {
        assert_eq!(frame.seq, (idx + 1) as u64);
    }
}

#[tokio::test]
async fn e2e_2_total_three_path_outage_dtn_buffering_and_zero_drop_ordered_replay() {
    let key = test_circle_key(0x22);
    let sid = [0x86u8; 16];
    let peer = MultipathDtnPeer::start_loopback("personal", key.clone(), sid)
        .await
        .unwrap();

    let wifi = DelayedFaultableUdpPath::start_loopback(peer.listen_addr, 1)
        .await
        .unwrap();
    let cell = DelayedFaultableUdpPath::start_loopback(peer.listen_addr, 8)
        .await
        .unwrap();
    let relay = DelayedFaultableUdpPath::start_loopback(peer.listen_addr, 15)
        .await
        .unwrap();

    let cfg = MultipathDtnConfig {
        probe_interval: Duration::from_millis(15),
        probe_timeout: Duration::from_millis(55),
        retransmit_interval: Duration::from_millis(15),
        outage_timeout_threshold: 2,
        switch_hysteresis_us: 2_000,
        dtn: DtnQueueConfig::default(),
    };
    let session = MultipathDtnSession::start_loopback(
        "personal",
        key,
        sid,
        vec![
            path_spec(1, CandidatePathKind::WifiDirect, wifi.entry_addr),
            path_spec(2, CandidatePathKind::CellularDirect, cell.entry_addr),
            path_spec(3, CandidatePathKind::RelayBackup, relay.entry_addr),
        ],
        cfg,
    )
    .await
    .unwrap();

    assert!(
        wait_for_condition(Duration::from_secs(2), || async {
            !session.telemetry().await.unwrap().all_paths_down
        })
        .await
    );

    for i in 1u64..=5 {
        let out = session
            .enqueue_frame(
                DtnPriority::CriticalControl,
                format!("msg-{i:03}").into_bytes(),
            )
            .await
            .unwrap();
        assert!(matches!(out, DtnEnqueueOutcome::Enqueued { seq, .. } if seq == i));
    }
    session
        .wait_all_acked(Duration::from_secs(2))
        .await
        .unwrap();
    assert_eq!(peer.delivered_critical_frames().await.len(), 5);

    // Total elevator/tunnel blackout: ALL 3 paths blackholed simultaneously.
    wifi.set_blackhole(true);
    cell.set_blackhole(true);
    relay.set_blackhole(true);

    let outage_detected = wait_for_condition(Duration::from_secs(2), || async {
        let t = session.telemetry().await.unwrap();
        t.all_paths_down && t.outage_events >= 1
    })
    .await;
    assert!(outage_detected, "session must detect total 3-path blackout");

    // Buffer 40 critical control frames DURING total outage.
    for i in 6u64..=45 {
        let out = session
            .enqueue_frame(
                DtnPriority::CriticalControl,
                format!("msg-{i:03}").into_bytes(),
            )
            .await
            .unwrap();
        assert!(matches!(out, DtnEnqueueOutcome::Enqueued { seq, .. } if seq == i));
    }
    let during = session.telemetry().await.unwrap();
    assert!(during.all_paths_down);
    assert_eq!(during.dtn_buffered_during_outage, 40);
    assert_eq!(during.dtn_stats.queued_frames, 40);
    assert_eq!(peer.delivered_critical_frames().await.len(), 5);

    // Recover ONLY CellularDirect while Wi-Fi and Relay stay completely dead.
    cell.set_blackhole(false);
    session
        .wait_all_acked(Duration::from_secs(3))
        .await
        .unwrap();

    let after = session.telemetry().await.unwrap();
    assert!(!after.all_paths_down);
    assert_eq!(
        after.active_path_kind,
        Some(CandidatePathKind::CellularDirect)
    );
    assert!(after.recoveries >= 1);
    assert!(after.dtn_replayed_on_recovery >= 40);
    assert_eq!(after.dtn_stats.queued_frames, 0);

    let delivered = peer.delivered_critical_frames().await;
    assert_eq!(delivered.len(), 45, "0 loss across total blackout recovery");
    for (idx, frame) in delivered.iter().enumerate() {
        let expected_seq = (idx + 1) as u64;
        assert_eq!(frame.seq, expected_seq, "0 reorder across DTN replay");
        assert_eq!(frame.payload, format!("msg-{expected_seq:03}").into_bytes());
    }
}

#[tokio::test]
async fn e2e_3_bounded_dtn_queue_anti_oom_priority_eviction_and_backpressure() {
    let key = test_circle_key(0x33);
    let sid = [0x87u8; 16];
    let peer = MultipathDtnPeer::start_loopback("personal", key.clone(), sid)
        .await
        .unwrap();

    let wifi = DelayedFaultableUdpPath::start_loopback(peer.listen_addr, 1)
        .await
        .unwrap();
    let relay = DelayedFaultableUdpPath::start_loopback(peer.listen_addr, 5)
        .await
        .unwrap();
    wifi.set_blackhole(true);
    relay.set_blackhole(true);

    let cfg = MultipathDtnConfig {
        probe_interval: Duration::from_millis(15),
        probe_timeout: Duration::from_millis(45),
        retransmit_interval: Duration::from_millis(15),
        outage_timeout_threshold: 2,
        switch_hysteresis_us: 2_000,
        dtn: DtnQueueConfig {
            max_frames: 16,
            max_bytes: 1024,
        },
    };
    let session = MultipathDtnSession::start_loopback(
        "personal",
        key,
        sid,
        vec![
            path_spec(1, CandidatePathKind::WifiDirect, wifi.entry_addr),
            path_spec(2, CandidatePathKind::RelayBackup, relay.entry_addr),
        ],
        cfg,
    )
    .await
    .unwrap();

    // Flood 60 BulkBestEffort frames (32 B each) while all paths are down -> strictly bounded.
    for i in 0..60u32 {
        let payload = format!("bulk-{i:04}-0123456789abcdef012345").into_bytes();
        let out = session
            .enqueue_frame(DtnPriority::BulkBestEffort, payload)
            .await
            .unwrap();
        assert!(matches!(out, DtnEnqueueOutcome::Enqueued { .. }));
        let t = session.telemetry().await.unwrap();
        assert!(t.dtn_stats.queued_frames <= 16);
        assert!(t.dtn_stats.queued_bytes <= 1024);
    }

    // Oversized frame (> max_bytes) rejected immediately without mutating queue.
    let huge = session
        .enqueue_frame(DtnPriority::CriticalControl, vec![0xAA; 1025])
        .await
        .unwrap();
    assert!(matches!(
        huge,
        DtnEnqueueOutcome::FrameTooLarge {
            len: 1025,
            max_bytes: 1024
        }
    ));

    // Enqueue 16 CriticalControl frames (48 B each = 768 B <= 1024 B): evicts all bulk frames.
    for seq in 1u64..=16 {
        let payload = format!("crit-{seq:02}-payload-padded-to-48-bytes-0123456789ab").into_bytes();
        let out = session
            .enqueue_frame(DtnPriority::CriticalControl, payload)
            .await
            .unwrap();
        assert!(matches!(out, DtnEnqueueOutcome::Enqueued { seq: s, .. } if s == seq));
    }

    // 17th CriticalControl frame MUST backpressure (never drop existing CriticalControl).
    let bp = session
        .enqueue_frame(DtnPriority::CriticalControl, b"crit-17".to_vec())
        .await
        .unwrap();
    assert_eq!(
        bp,
        DtnEnqueueOutcome::Backpressure {
            cap_frames: 16,
            cap_bytes: 1024
        }
    );

    let mid = session.telemetry().await.unwrap();
    assert_eq!(mid.dtn_stats.queued_frames, 16);
    assert!(mid.dtn_stats.peak_frames <= 16);
    assert!(mid.dtn_stats.peak_bytes <= 1024);
    assert!(mid.dtn_stats.evicted_low_priority >= 60);
    assert!(mid.dtn_stats.backpressure_rejects >= 2);

    // Recover RelayBackup -> all 16 CriticalControl frames replay and arrive in strict order.
    relay.set_blackhole(false);
    session
        .wait_all_acked(Duration::from_secs(3))
        .await
        .unwrap();

    let delivered = peer.delivered_critical_frames().await;
    assert_eq!(delivered.len(), 16);
    for (idx, frame) in delivered.iter().enumerate() {
        assert_eq!(frame.seq, (idx + 1) as u64);
    }
}
