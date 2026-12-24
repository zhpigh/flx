//! Wave 84B zero-mock real-UDP E2E verification suite (`tokio::net::UdpSocket`):
//! 1. Wi-Fi <-> 5G local UDP socket close + port rebind under continuous ordered control stream
//!    with `< 300ms` handoff, automatic direct upgrade, 0 control loss, and 0 reordering.
//! 2. Direct path blackhole -> millisecond relay keepalive fallback -> new NAT mapping endpoint
//!    authenticated migration + UDP hole-punch direct self-healing, with 0 loss.
//! 3. Security redline: off-path spoofed migration, stale `migration_epoch` replay, unauthorized
//!    source injection, and cross-circle packet isolation (100% fail-closed, 0 wire leakage).

use std::sync::Arc;
use std::time::{Duration, Instant};

use flx_mesh::{
    CircleRootKey, FaultableDirectUdpProxy, FaultableUdpPath, PERSONAL_CIRCLE_ID, PathTier,
    ROAM_WIRE_HEADER_LEN, RoamFrameKind, RoamKeepaliveConfig, RoamKeepaliveSession,
    RoamKeepaliveTelemetry, RoamPathSlot, RoamUdpPeer, RoamWireFrame, bind_ephemeral_loopback_udp,
};

async fn wait_for_path(
    session: &RoamKeepaliveSession,
    want: PathTier,
    max_wait: Duration,
) -> RoamKeepaliveTelemetry {
    let deadline = Instant::now() + max_wait;
    loop {
        let tel = session.telemetry().await.unwrap();
        if tel.active_path == want {
            return tel;
        }
        assert!(
            Instant::now() < deadline,
            "timeout waiting for {want:?}: {tel:?}"
        );
        tokio::time::sleep(Duration::from_millis(6)).await;
    }
}

async fn send_range(
    session: &RoamKeepaliveSession,
    range: std::ops::RangeInclusive<u64>,
    tag: &str,
    pace_ms: u64,
    expected: &mut Vec<Vec<u8>>,
) {
    for seq in range {
        let payload = format!("w84b-ctrl-{seq:03}-{tag}").into_bytes();
        let rcpt = session.send_control(payload.clone()).await.unwrap();
        assert_eq!(rcpt.seq, seq);
        expected.push(payload);
        if pace_ms > 0 {
            tokio::time::sleep(Duration::from_millis(pace_ms)).await;
        }
    }
}

async fn assert_exact_delivery(peer: &RoamUdpPeer, expected: &[Vec<u8>]) {
    let delivered = peer.delivered_frames().await;
    assert_eq!(delivered.len(), expected.len());
    for (idx, frame) in delivered.iter().enumerate() {
        assert_eq!(frame.seq, (idx + 1) as u64);
        assert_eq!(frame.payload, expected[idx]);
    }
}

fn signed_wire(
    key: &CircleRootKey,
    circle_id: &str,
    sid: [u8; 16],
    slot_kind: (RoamPathSlot, RoamFrameKind),
    epoch_seq: (u64, u64),
    nonce_byte: u8,
    payload: &[u8],
) -> Vec<u8> {
    RoamWireFrame {
        kind: slot_kind.1,
        path_slot: slot_kind.0,
        circle_tag: [0u8; 8],
        session_id: sid,
        migration_epoch: epoch_seq.0,
        seq: epoch_seq.1,
        nonce: [nonce_byte; 16],
        payload: payload.to_vec(),
    }
    .encode_signed(key, circle_id)
    .unwrap()
}

#[tokio::test]
async fn wave84b_wifi_5g_udp_rebind_under_300ms_zero_drop() {
    let key = CircleRootKey::derive(&[0x84u8; 32], PERSONAL_CIRCLE_ID, &[0xB1u8; 32]);
    let sid = [0x84u8; 16];
    let peer = RoamUdpPeer::start_loopback(PERSONAL_CIRCLE_ID, key.clone(), sid)
        .await
        .unwrap();
    let relay = FaultableUdpPath::start_loopback(peer.listen_addr)
        .await
        .unwrap();
    let direct = FaultableDirectUdpProxy::start_loopback(peer.listen_addr, false)
        .await
        .unwrap();
    let session = Arc::new(
        RoamKeepaliveSession::start_loopback(
            PERSONAL_CIRCLE_ID,
            key,
            sid,
            relay.entry_addr,
            direct.entry_addr,
            RoamKeepaliveConfig::default(),
        )
        .await
        .unwrap(),
    );

    let wait = Duration::from_secs(2);
    let initial_addr = wait_for_path(&session, PathTier::LanDirect, wait)
        .await
        .local_addr;
    let mut expected = Vec::with_capacity(60);
    send_range(&session, 1..=20, "wifi-init", 2, &mut expected).await;

    // Stream frames 21..=60 concurrently while abruptly closing and rebinding the local UDP port
    // twice (Wi-Fi -> 5G -> Wi-Fi handoffs with brand-new ephemeral OS UDP sockets).
    let s_bg = Arc::clone(&session);
    let streamer = tokio::spawn(async move {
        let mut streamed = Vec::with_capacity(40);
        send_range(&s_bg, 21..=60, "roam-stream", 4, &mut streamed).await;
        streamed
    });

    tokio::time::sleep(Duration::from_millis(20)).await;
    let handoff_1 = session.rebind_local_socket(None).await.unwrap();
    assert!(handoff_1 < 300, "roam #1 handoff >= 300ms: {handoff_1}ms");
    let t1 = wait_for_path(&session, PathTier::LanDirect, wait).await;
    assert_ne!(t1.local_addr, initial_addr);
    assert!(t1.last_direct_upgrade_ms.is_some_and(|ms| ms < 300));

    tokio::time::sleep(Duration::from_millis(25)).await;
    let handoff_2 = session.rebind_local_socket(None).await.unwrap();
    assert!(handoff_2 < 300, "roam #2 handoff >= 300ms: {handoff_2}ms");
    let t2 = wait_for_path(&session, PathTier::LanDirect, wait).await;
    assert_ne!(t2.local_addr, t1.local_addr);
    assert!(t2.last_direct_upgrade_ms.is_some_and(|ms| ms < 300));

    expected.extend(streamer.await.unwrap());
    let tf = session.telemetry().await.unwrap();
    assert_eq!((tf.active_path, tf.roam_count), (PathTier::LanDirect, 2));
    assert!(tf.migration_epoch >= 3 && tf.direct_upgrades >= 3);
    assert!(tf.last_handoff_ms.is_some_and(|ms| ms < 300) && tf.max_handoff_ms < 300);
    assert_eq!(
        (
            tf.control_frames_sent,
            tf.control_frames_acked,
            tf.control_frames_lost,
            tf.pending_control_frames
        ),
        (60, 60, 0, 0)
    );
    assert_exact_delivery(&peer, &expected).await;
    println!(
        "[Wave84B-S1-Rebind] roam_count={} handoff_1={}ms handoff_2={}ms last_handoff={}ms max_handoff={}ms direct_upgrade={}ms direct_upgrades={} sent=60 acked=60 lost=0 reordered=0",
        tf.roam_count,
        handoff_1,
        handoff_2,
        tf.last_handoff_ms.unwrap_or(0),
        tf.max_handoff_ms,
        tf.last_direct_upgrade_ms.unwrap_or(0),
        tf.direct_upgrades
    );
}

#[tokio::test]
async fn wave84b_direct_blackhole_relay_keepalive_and_nat_punch_recovery() {
    let key = CircleRootKey::derive(&[0x85u8; 32], PERSONAL_CIRCLE_ID, &[0xB2u8; 32]);
    let sid = [0x85u8; 16];
    let peer = RoamUdpPeer::start_loopback(PERSONAL_CIRCLE_ID, key.clone(), sid)
        .await
        .unwrap();
    let relay = FaultableUdpPath::start_loopback(peer.listen_addr)
        .await
        .unwrap();
    let direct_old = FaultableDirectUdpProxy::start_loopback(peer.listen_addr, false)
        .await
        .unwrap();
    let direct_new_nat = FaultableDirectUdpProxy::start_loopback(peer.listen_addr, false)
        .await
        .unwrap();
    let session = RoamKeepaliveSession::start_loopback(
        PERSONAL_CIRCLE_ID,
        key,
        sid,
        relay.entry_addr,
        direct_old.entry_addr,
        RoamKeepaliveConfig::default(),
    )
    .await
    .unwrap();

    let wait = Duration::from_secs(2);
    wait_for_path(&session, PathTier::LanDirect, wait).await;
    let old_peer_direct = peer.telemetry().await.authorized_direct_addr;
    assert!(old_peer_direct.is_some());

    let mut expected = Vec::with_capacity(55);
    send_range(&session, 1..=15, "direct-initial", 2, &mut expected).await;

    // Hard direct blackhole -> millisecond fallback to Relay with 0 loss.
    direct_old.set_blackhole(true);
    send_range(&session, 16..=35, "relay-keepalive", 4, &mut expected).await;
    let t_fb = wait_for_path(&session, PathTier::RelayFallback, wait).await;
    assert!(t_fb.relay_fallbacks >= 1 && t_fb.relay_frames_sent >= 10);
    assert!(t_fb.last_handoff_ms.is_some_and(|ms| ms < 300));

    // Switch to new NAT mapping endpoint -> authenticated migration + NAT punch direct self-heal.
    let new_epoch = session
        .update_direct_endpoint(direct_new_nat.entry_addr)
        .await
        .unwrap();
    assert!(new_epoch >= 2);
    send_range(&session, 36..=55, "nat-punch-recover", 4, &mut expected).await;
    let t_rec = wait_for_path(&session, PathTier::LanDirect, wait).await;
    assert!(t_rec.direct_upgrades >= 2 && t_rec.last_direct_upgrade_ms.is_some_and(|ms| ms < 300));
    assert_eq!(
        (
            t_rec.control_frames_sent,
            t_rec.control_frames_acked,
            t_rec.control_frames_lost,
            t_rec.pending_control_frames
        ),
        (55, 55, 0, 0)
    );
    let pt = peer.telemetry().await;
    assert_ne!(pt.authorized_direct_addr, old_peer_direct);
    assert_eq!(pt.direct_epoch, new_epoch);
    assert_exact_delivery(&peer, &expected).await;
    println!(
        "[Wave84B-S2-BlackholeNAT] fallback_ms={} nat_recover_ms={} relay_fallbacks={} direct_upgrades={} sent=55 acked=55 lost=0",
        t_fb.last_handoff_ms.unwrap_or(0),
        t_rec.last_direct_upgrade_ms.unwrap_or(0),
        t_rec.relay_fallbacks,
        t_rec.direct_upgrades
    );
}

#[tokio::test]
async fn wave84b_spoofed_migration_replay_and_cross_circle_isolation() {
    let key_p = CircleRootKey::derive(&[0x91u8; 32], PERSONAL_CIRCLE_ID, &[0xA1u8; 32]);
    let key_w = CircleRootKey::derive(&[0x91u8; 32], "work", &[0xA2u8; 32]);
    let sid = [0x86u8; 16];
    let peer_p = RoamUdpPeer::start_loopback(PERSONAL_CIRCLE_ID, key_p.clone(), sid)
        .await
        .unwrap();
    let peer_w = RoamUdpPeer::start_loopback("work", key_w.clone(), sid)
        .await
        .unwrap();
    let relay = FaultableUdpPath::start_loopback(peer_p.listen_addr)
        .await
        .unwrap();
    let direct = FaultableDirectUdpProxy::start_loopback(peer_p.listen_addr, false)
        .await
        .unwrap();
    let session = RoamKeepaliveSession::start_loopback(
        PERSONAL_CIRCLE_ID,
        key_p.clone(),
        sid,
        relay.entry_addr,
        direct.entry_addr,
        RoamKeepaliveConfig::default(),
    )
    .await
    .unwrap();

    let wait = Duration::from_secs(2);
    wait_for_path(&session, PathTier::LanDirect, wait).await;
    let mut expected = Vec::with_capacity(20);
    send_range(&session, 1..=10, "pre-attack", 1, &mut expected).await;

    // Advance session to migration_epoch = 2 via legitimate roam so epoch 1 is stale.
    assert!(session.rebind_local_socket(None).await.unwrap() < 300);
    let tel_before = wait_for_path(&session, PathTier::LanDirect, wait).await;
    let peer_before = peer_p.telemetry().await;
    assert_eq!(peer_before.migration_epoch, 2);

    let attacker = bind_ephemeral_loopback_udp().await.unwrap();
    let mut forged = signed_wire(
        &key_p,
        PERSONAL_CIRCLE_ID,
        sid,
        (RoamPathSlot::Direct, RoamFrameKind::MigrateInit),
        (99, 0),
        0xEE,
        &[],
    );
    forged[ROAM_WIRE_HEADER_LEN] ^= 0xFF;
    attacker.send_to(&forged, peer_p.listen_addr).await.unwrap();
    attacker
        .send_to(&forged, tel_before.local_addr)
        .await
        .unwrap();

    // Stale epoch=1 replay, unsolicited MigrateConfirm, and spoofed-source ControlData.
    for (kind, es, nb, pl) in [
        (RoamFrameKind::MigrateInit, (1, 0), 0x11, &[][..]),
        (RoamFrameKind::MigrateConfirm, (50, 0), 0x22, &[0x33u8; 16]),
        (RoamFrameKind::ControlData, (2, 11), 0x44, b"HIJACKED_DATA"),
    ] {
        let pkt = signed_wire(
            &key_p,
            PERSONAL_CIRCLE_ID,
            sid,
            (RoamPathSlot::Direct, kind),
            es,
            nb,
            pl,
        );
        attacker.send_to(&pkt, peer_p.listen_addr).await.unwrap();
    }

    // Cross-circle traffic (`work` -> `personal` and `personal` -> `work`).
    for (kind, seq) in [
        (RoamFrameKind::MigrateInit, 0),
        (RoamFrameKind::ProbePing, 1),
        (RoamFrameKind::ControlData, 11),
    ] {
        let wpkt = signed_wire(
            &key_w,
            "work",
            sid,
            (RoamPathSlot::Direct, kind),
            (5, seq),
            0x55,
            b"work-cross-leak",
        );
        attacker.send_to(&wpkt, peer_p.listen_addr).await.unwrap();
        attacker
            .send_to(&wpkt, tel_before.local_addr)
            .await
            .unwrap();
    }
    let p_to_w = signed_wire(
        &key_p,
        PERSONAL_CIRCLE_ID,
        sid,
        (RoamPathSlot::Relay, RoamFrameKind::MigrateInit),
        (5, 0),
        0x66,
        &[],
    );
    attacker.send_to(&p_to_w, peer_w.listen_addr).await.unwrap();

    // Fail-closed 0-leakage check: attacker receives 0 bytes back on the wire.
    let mut leak_buf = [0u8; 512];
    assert!(
        tokio::time::timeout(Duration::from_millis(60), attacker.recv_from(&mut leak_buf))
            .await
            .is_err()
    );

    let pa = peer_p.telemetry().await;
    assert_eq!(
        (
            pa.migration_epoch,
            pa.authorized_relay_addr,
            pa.authorized_direct_addr
        ),
        (
            peer_before.migration_epoch,
            peer_before.authorized_relay_addr,
            peer_before.authorized_direct_addr
        )
    );
    assert!(pa.rejected_spoofed_migrations >= 5 && pa.rejected_cross_circle >= 3);

    let wt = peer_w.telemetry().await;
    assert_eq!(
        (wt.migrations_accepted, wt.control_frames_delivered),
        (0, 0)
    );
    assert!(wt.rejected_cross_circle >= 1);

    // Legitimate personal session continues unaffected with 0 loss & 0 hijacked payloads.
    send_range(&session, 11..=20, "post-attack", 1, &mut expected).await;
    let ta = session.telemetry().await.unwrap();
    assert!(ta.rejected_spoofed_migrations >= 2 && ta.rejected_cross_circle >= 3);
    assert_eq!(
        (
            ta.control_frames_sent,
            ta.control_frames_acked,
            ta.control_frames_lost
        ),
        (20, 20, 0)
    );
    assert_exact_delivery(&peer_p, &expected).await;
    println!(
        "[Wave84B-S3-Security] peer_rejected_spoof={} peer_rejected_cross_circle={} client_rejected_spoof={} client_rejected_cross_circle={} work_isolated_rejects={} wire_leak_bytes=0",
        pa.rejected_spoofed_migrations,
        pa.rejected_cross_circle,
        ta.rejected_spoofed_migrations,
        ta.rejected_cross_circle,
        wt.rejected_cross_circle
    );
}
