//! Wave 90B B2 zero-mock real async UDP stress suite (`flx-mesh`):
//! 1. Concurrent `mgo` low-latency control (`RoamKeepaliveSession` with mid-stream Wi-Fi <-> 5G
//!    UDP socket port rebinds under 10% packet loss) + `RealtimeAv` mirroring stream (GF(256)
//!    Cauchy `RealtimeFecCodec` + `FecBlockDecoder` under exact 10% mixed random+burst loss).
//! 2. Wearable short-outage 3-path blackout + bounded `DtnOutageQueue` delay-tolerant ordered
//!    replay on `MultipathDtnSession` recovery.
//!
//! Asserts: handoff `< 300ms`, FEC recovery `100.0%`, control `0` loss / `0` reorder, direct
//! path `p99 < 15ms`, and strict anti-OOM DTN caps.

#[path = "support/wave85a_udp_path.rs"]
mod udp_path;
#[path = "support/wave90b_helpers.rs"]
mod w90;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use flx_mesh::{
    CandidatePathKind, CircleRootKey, DtnEnqueueOutcome, DtnPriority, DtnQueueConfig,
    MultipathDtnConfig, MultipathDtnPeer, MultipathDtnSession, PERSONAL_CIRCLE_ID, PathTier,
    RoamKeepaliveConfig, RoamKeepaliveSession, RoamUdpPeer,
};
use udp_path::{DelayedFaultableUdpPath, path_spec, test_circle_key, wait_for_condition};
use w90::{LossyUdpForwarder, run_realtime_av_fec_udp_stress, wait_for_tier};

#[tokio::test]
async fn wave90b_mgo_realtime_av_fec_10pct_loss_and_wifi_5g_roam_under_300ms() {
    let key = CircleRootKey::derive(&[0x90u8; 32], PERSONAL_CIRCLE_ID, &[0xB9u8; 32]);
    let sid = [0x90u8; 16];
    let peer = RoamUdpPeer::start_loopback(PERSONAL_CIRCLE_ID, key.clone(), sid)
        .await
        .unwrap();
    let relay = LossyUdpForwarder::start(peer.listen_addr, 10).await;
    let direct = LossyUdpForwarder::start(peer.listen_addr, 10).await;

    let cfg = RoamKeepaliveConfig {
        probe_interval: Duration::from_millis(5),
        ..RoamKeepaliveConfig::default()
    };
    let session = Arc::new(
        RoamKeepaliveSession::start_loopback(
            PERSONAL_CIRCLE_ID,
            key,
            sid,
            relay.entry_addr,
            direct.entry_addr,
            cfg,
        )
        .await
        .unwrap(),
    );

    let wait = Duration::from_secs(2);
    let addr0 = wait_for_tier(&session, PathTier::LanDirect, wait)
        .await
        .local_addr;
    // Enable 10% real UDP loss on both paths BEFORE streaming & Wi-Fi <-> 5G port rebinds!
    relay.set_loss(true);
    direct.set_loss(true);

    let s_ctrl = Arc::clone(&session);
    let ctrl_task = async move {
        let mut expected = Vec::with_capacity(80);
        for seq in 1u64..=80 {
            let payload = format!("mgo-w90b-ctrl-{seq:03}").into_bytes();
            let rcpt = s_ctrl.send_control(payload.clone()).await.unwrap();
            assert_eq!(rcpt.seq, seq);
            expected.push(payload);
            tokio::time::sleep(Duration::from_millis(3)).await;
        }
        expected
    };

    let s_roam = Arc::clone(&session);
    let roam_task = async move {
        tokio::time::sleep(Duration::from_millis(30)).await;
        let h1 = s_roam.rebind_local_socket(None).await.unwrap();
        let t1 = wait_for_tier(&s_roam, PathTier::LanDirect, wait).await;
        assert_ne!(t1.local_addr, addr0);

        tokio::time::sleep(Duration::from_millis(45)).await;
        let h2 = s_roam.rebind_local_socket(None).await.unwrap();
        let t2 = wait_for_tier(&s_roam, PathTier::LanDirect, wait).await;
        assert_ne!(t2.local_addr, t1.local_addr);
        (
            h1,
            h2,
            t1.last_direct_upgrade_ms.unwrap_or(0),
            t2.last_direct_upgrade_ms.unwrap_or(0),
        )
    };

    let fec_handle = tokio::task::spawn_blocking(|| {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(run_realtime_av_fec_udp_stress())
    });
    let (expected, (h1, h2, up1, up2), fec_res) = tokio::join!(ctrl_task, roam_task, fec_handle);
    let (rt_ok, blk_ok, fec_drop, fec_tot, rt_p50, blk_p50) = fec_res.unwrap();

    assert!(h1 < 300 && h2 < 300, "roam >= 300ms: h1={h1}ms h2={h2}ms");
    assert!(
        up1 < 300 && up2 < 300,
        "direct upgrade >= 300ms: up1={up1}ms up2={up2}ms"
    );

    let tf = session.telemetry().await.unwrap();
    assert_eq!((tf.active_path, tf.roam_count), (PathTier::LanDirect, 2));
    assert!(
        tf.max_handoff_ms < 300,
        "max_handoff_ms={}",
        tf.max_handoff_ms
    );
    assert!(
        tf.direct_p99_rtt_us > 0 && tf.direct_p99_rtt_us < 15_000,
        "direct p99 >= 15ms: {}us",
        tf.direct_p99_rtt_us
    );
    assert_eq!(
        (
            tf.control_frames_sent,
            tf.control_frames_acked,
            tf.control_frames_lost,
            tf.pending_control_frames
        ),
        (80, 80, 0, 0)
    );

    let delivered = peer.delivered_frames().await;
    assert_eq!(delivered.len(), expected.len());
    for (idx, frame) in delivered.iter().enumerate() {
        assert_eq!(frame.seq, (idx + 1) as u64, "control reorder at idx={idx}");
        assert_eq!(frame.payload, expected[idx]);
    }
    let r_drop = relay.dropped.load(Ordering::Relaxed);
    let d_drop = direct.dropped.load(Ordering::Relaxed);
    assert!(
        r_drop + d_drop >= 10,
        "expected genuine 10% UDP drops on roam paths"
    );

    eprintln!(
        "[Wave90B-Mesh-Mgo] roam_h1={h1}ms roam_h2={h2}ms direct_up={up1}/{up2}ms (<300ms) | \
         direct_p50={}us direct_p99={}us (<15ms) | ctrl=80/80 (lost=0 reorder=0 retransmits={} udp_drops={}) | \
         FEC realtime={rt_ok}/40(p50={rt_p50}us) block={blk_ok}/32(p50={blk_p50}us) loss={fec_drop}/{fec_tot}(10.00%) recovery=100.0%",
        tf.direct_p50_rtt_us,
        tf.direct_p99_rtt_us,
        tf.control_retransmits,
        r_drop + d_drop
    );
}

#[tokio::test]
async fn wave90b_wearable_short_outage_dtn_zero_drop_replay_and_antoom() {
    let key = test_circle_key(0x90);
    let sid = [0x9Bu8; 16];
    let peer = MultipathDtnPeer::start_loopback("personal", key.clone(), sid)
        .await
        .unwrap();

    let wifi = DelayedFaultableUdpPath::start_loopback(peer.listen_addr, 1)
        .await
        .unwrap();
    let cell = DelayedFaultableUdpPath::start_loopback(peer.listen_addr, 8)
        .await
        .unwrap();
    let relay = DelayedFaultableUdpPath::start_loopback(peer.listen_addr, 16)
        .await
        .unwrap();

    let cfg = MultipathDtnConfig {
        probe_interval: Duration::from_millis(15),
        probe_timeout: Duration::from_millis(50),
        retransmit_interval: Duration::from_millis(15),
        outage_timeout_threshold: 2,
        switch_hysteresis_us: 2_000,
        dtn: DtnQueueConfig {
            max_frames: 64,
            max_bytes: 16_384,
        },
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
            session.telemetry().await.unwrap().active_path_kind
                == Some(CandidatePathKind::WifiDirect)
        })
        .await
    );

    for i in 1u64..=10 {
        let out = session
            .enqueue_frame(
                DtnPriority::CriticalControl,
                format!("wear-pre-{i:02}").into_bytes(),
            )
            .await
            .unwrap();
        assert!(matches!(out, DtnEnqueueOutcome::Enqueued { seq, .. } if seq == i));
    }
    session
        .wait_all_acked(Duration::from_secs(2))
        .await
        .unwrap();

    // Total short wearable blackout (all 3 paths down) -> bounded DTN queue buffering.
    wifi.set_blackhole(true);
    cell.set_blackhole(true);
    relay.set_blackhole(true);
    assert!(
        wait_for_condition(Duration::from_secs(2), || async {
            let t = session.telemetry().await.unwrap();
            t.all_paths_down && t.outage_events >= 1
        })
        .await
    );

    for b in 0..40u32 {
        let out = session
            .enqueue_frame(
                DtnPriority::BulkBestEffort,
                vec![0xB0u8.wrapping_add(b as u8); 128],
            )
            .await
            .unwrap();
        assert!(matches!(out, DtnEnqueueOutcome::Enqueued { .. }));
    }
    for i in 11u64..=50 {
        let out = session
            .enqueue_frame(
                DtnPriority::CriticalControl,
                format!("wear-dtn-{i:02}").into_bytes(),
            )
            .await
            .unwrap();
        assert!(matches!(out, DtnEnqueueOutcome::Enqueued { seq, .. } if seq == i));
    }
    let mid = session.telemetry().await.unwrap();
    assert!(mid.all_paths_down);
    assert!(mid.dtn_stats.queued_frames <= 64 && mid.dtn_stats.peak_frames <= 64);
    assert!(mid.dtn_stats.queued_bytes <= 16_384 && mid.dtn_stats.peak_bytes <= 16_384);
    assert!(mid.dtn_stats.evicted_low_priority >= 16);

    let t_rec = Instant::now();
    cell.set_blackhole(false);
    session
        .wait_all_acked(Duration::from_secs(3))
        .await
        .unwrap();
    let replay_ms = t_rec.elapsed().as_millis() as u64;

    let after = session.telemetry().await.unwrap();
    assert!(!after.all_paths_down && after.recoveries >= 1);
    assert!(after.dtn_replayed_on_recovery >= 40);
    assert_eq!(after.dtn_stats.queued_frames, 0);

    wifi.set_delay_ms(2);
    wifi.set_blackhole(false);
    assert!(
        wait_for_condition(Duration::from_secs(2), || async {
            session.telemetry().await.unwrap().active_path_kind
                == Some(CandidatePathKind::WifiDirect)
        })
        .await
    );

    let delivered = peer.delivered_critical_frames().await;
    assert_eq!(delivered.len(), 50);
    for (idx, frame) in delivered.iter().enumerate() {
        let expected_seq = (idx + 1) as u64;
        assert_eq!(frame.seq, expected_seq);
        let want = if expected_seq <= 10 {
            format!("wear-pre-{expected_seq:02}")
        } else {
            format!("wear-dtn-{expected_seq:02}")
        };
        assert_eq!(frame.payload, want.into_bytes());
    }
    eprintln!(
        "[Wave90B-Mesh-DTN] outage_buffered={} replayed={} replay_ms={replay_ms}ms \
         critical=50/50 (lost=0 reorder=0) peak_frames={}/64 evicted_bulk={}",
        after.dtn_buffered_during_outage,
        after.dtn_replayed_on_recovery,
        after.dtn_stats.peak_frames,
        after.dtn_stats.evicted_low_priority
    );
}
