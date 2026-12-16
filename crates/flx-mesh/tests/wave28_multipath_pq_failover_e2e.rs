//! Wave 28 E2E: Zero-mock HybridPqHandshake + MultipathSession zero-drop failover over
//! real loopback UDP paths (Wi-Fi/Direct primary + 5G/Relay hot-standby).

use std::time::{Duration, Instant};

use flx_mesh::{
    DEFAULT_FAILOVER_TIMEOUT_MS, FailoverReason, FaultableUdpPath, HybridPqHandshake,
    HybridStaticIdentity, MultipathConfig, MultipathFrame, MultipathFrameKind, MultipathReceiver,
    MultipathSession, MultipathUdpPeer, PathKind, send_with_zero_drop_failover,
};
use tokio::net::UdpSocket;

#[tokio::test]
async fn wave28_multipath_zero_drop_failover_over_real_udp_with_pq_session_id() {
    // 1. Run real authenticated X25519 + ML-KEM-768 hybrid PQ handshake to establish session_id + auth key
    let pq = HybridPqHandshake::default();
    let c_id = HybridStaticIdentity::generate().unwrap();
    let s_id = HybridStaticIdentity::generate().unwrap();
    let (c_state, c_hello) = pq.client_init(&c_id, s_id.public_key()).unwrap();
    let (s_pending, s_hello) = pq
        .server_respond(&s_id, c_id.public_key(), &c_hello)
        .unwrap();
    let (c_keys, c_finish) = pq.client_finish(&c_id, c_state, &s_hello).unwrap();
    let s_keys = pq.server_finish(s_pending, &c_finish).unwrap();
    assert_eq!(c_keys.session_id, s_keys.session_id);
    let session_id = c_keys.session_id;
    let auth_key = c_keys.client_to_server_key;

    // 2. Start real loopback receiver peer + two real fault-injectable UDP paths (Wi-Fi + 5G)
    let peer = MultipathUdpPeer::start_loopback(session_id, auth_key)
        .await
        .unwrap();
    let path_wifi = FaultableUdpPath::start_loopback(peer.listen_addr)
        .await
        .unwrap();
    let path_5g = FaultableUdpPath::start_loopback(peer.listen_addr)
        .await
        .unwrap();

    let sender_sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let mut session = MultipathSession::new(
        session_id,
        MultipathConfig::default(),
        vec![
            (
                1,
                "wifi-direct".into(),
                PathKind::Wifi,
                path_wifi.entry_addr,
            ),
            (
                2,
                "cellular-5g".into(),
                PathKind::Cellular5g,
                path_5g.entry_addr,
            ),
        ],
        Instant::now(),
    )
    .unwrap();
    assert_eq!(session.active_path_id(), 1);
    assert_eq!(DEFAULT_FAILOVER_TIMEOUT_MS, 150);

    // 3. Stream frames 0..10 smoothly on primary Wi-Fi path
    for i in 0..10u64 {
        let payload = format!("frame-{i}").into_bytes();
        let (seq, failover) = send_with_zero_drop_failover(
            &sender_sock,
            &mut session,
            &auth_key,
            payload,
            Duration::from_secs(2),
        )
        .await
        .unwrap();
        assert_eq!(seq, i);
        assert!(failover.is_none());
    }
    assert_eq!(session.active_path_id(), 1);
    assert_eq!(session.path_epoch(), 1);

    // 4. Fault injection: completely blackhole primary Wi-Fi path!
    path_wifi.set_blackhole(true);

    // Frame 10 hits primary blackhole, waits >150ms, then fails over to 5G hot-standby in < 5ms
    // and immediately retransmits frame 10 with zero loss and exact same session_id + seq=10.
    let (seq10, ev10) = send_with_zero_drop_failover(
        &sender_sock,
        &mut session,
        &auth_key,
        b"frame-10".to_vec(),
        Duration::from_secs(2),
    )
    .await
    .unwrap();
    assert_eq!(seq10, 10);
    let ev = ev10.expect("blackholed primary (>150ms) must trigger seamless failover");
    assert_eq!(ev.from_path_id, 1);
    assert_eq!(ev.to_path_id, 2);
    assert_eq!(ev.reason, FailoverReason::TimeoutExceeded);
    assert_eq!(ev.path_epoch, 2);
    assert_eq!(ev.retransmitted_frames, 1);
    assert!(
        ev.switch_latency_us < 5_000,
        "failover switch decision took {}us (must be < 5ms)",
        ev.switch_latency_us
    );
    assert_eq!(session.active_path_id(), 2);
    assert_eq!(session.session_id(), session_id);

    // 5. Continue streaming frames 11..25 seamlessly on promoted 5G path with zero reconnect
    for i in 11..25u64 {
        let payload = format!("frame-{i}").into_bytes();
        let (seq, failover) = send_with_zero_drop_failover(
            &sender_sock,
            &mut session,
            &auth_key,
            payload,
            Duration::from_secs(2),
        )
        .await
        .unwrap();
        assert_eq!(seq, i);
        assert!(failover.is_none());
    }

    // 6. Verify receiver got ALL 25 frames in strict contiguous sequence 0..25 (0 drops, 0 gaps)
    let delivered = peer.delivered_snapshot().await;
    assert_eq!(delivered.len(), 25);
    for (idx, (seq, body)) in delivered.iter().enumerate() {
        assert_eq!(*seq, idx as u64);
        assert_eq!(body, format!("frame-{idx}").as_bytes());
    }
    assert_eq!(session.next_seq(), 25);
    assert_eq!(session.failover_events().len(), 1);
}

#[test]
fn wave28_multipath_loss_trigger_recovery_and_duplicate_suppression() {
    let t0 = Instant::now();
    let sid = [0x28u8; 16];
    let a1 = "127.0.0.1:41001".parse().unwrap();
    let a2 = "127.0.0.1:41002".parse().unwrap();

    let mut session = MultipathSession::new(
        sid,
        MultipathConfig::default(),
        vec![
            (10, "direct-udp".into(), PathKind::DirectUdp, a1),
            (20, "relay-tcp".into(), PathKind::RelayTcp, a2),
        ],
        t0,
    )
    .unwrap();

    let (_, f0) = session.prepare_send(b"p0".to_vec(), t0).unwrap();
    let (_, f1) = session.prepare_send(b"p1".to_vec(), t0).unwrap();
    assert_eq!(f0.seq, 0);
    assert_eq!(f1.seq, 1);

    // 3 consecutive losses trigger immediate failover even before 150ms timeout
    session.record_loss(10);
    session.record_loss(10);
    assert!(
        session
            .evaluate_failover(t0 + Duration::from_millis(20))
            .unwrap()
            .is_none()
    );
    session.record_loss(10);

    let (ev, new_addr, retransmits) = session
        .evaluate_failover(t0 + Duration::from_millis(25))
        .unwrap()
        .expect("3 consecutive losses must trigger immediate failover");
    assert_eq!(ev.from_path_id, 10);
    assert_eq!(ev.to_path_id, 20);
    assert_eq!(ev.reason, FailoverReason::ConsecutivePacketLoss);
    assert_eq!(new_addr, a2);
    assert_eq!(retransmits.len(), 2);
    assert_eq!(retransmits[0].seq, 0);
    assert_eq!(retransmits[1].seq, 1);

    // Receiver deduplicates out-of-order + duplicate retransmissions cleanly
    let mut rx = MultipathReceiver::new(sid);
    let (_, out1) = rx.ingest(retransmits[1].clone()).unwrap();
    assert!(out1.is_empty()); // waiting for seq 0
    let (_, out0) = rx.ingest(retransmits[0].clone()).unwrap();
    assert_eq!(out0.len(), 2);
    assert_eq!(out0[0].0, 0);
    assert_eq!(out0[1].0, 1);

    // Late duplicate from old path is ignored with 0 errors
    let (_, dup) = rx.ingest(f0).unwrap();
    assert!(dup.is_empty());
    assert_eq!(rx.duplicates_ignored(), 1);

    // Wire encode/decode round-trip and mismatched session rejection
    let encoded = retransmits[0].encode();
    let decoded = MultipathFrame::decode(&encoded).unwrap();
    assert_eq!(decoded, retransmits[0]);

    let wrong_sid = MultipathFrame {
        kind: MultipathFrameKind::Data,
        session_id: [0x99u8; 16],
        path_epoch: 1,
        path_id: 20,
        seq: 2,
        payload: b"bad".to_vec(),
    };
    assert!(rx.ingest(wrong_sid).is_err());

    // Old path recovers via standby probe pong and becomes eligible again
    session.on_standby_pong(10, 8, t0 + Duration::from_millis(500));
    let (ev2, back_addr, _) = session
        .trigger_failover(
            FailoverReason::ExplicitFault,
            t0 + Duration::from_millis(600),
        )
        .unwrap();
    assert_eq!(ev2.to_path_id, 10);
    assert_eq!(back_addr, a1);
}
