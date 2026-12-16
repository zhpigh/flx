//! Wave 28 security audit zero-mock negative regression suite (`flx-mesh`):
//! - P0-5 & P2-4: Multipath MAC auth, forged ACK source guard, OOM/32-bit overflow, bounded failovers
//! - P1-4: `ori_crdt_sync` human preemption immunity, atomic HLC, seq=0 epoch guard, vault AAD
//! - P2-3: 4-lane & legacy QoS bounded control/db queues and BulkTransfer anti-starvation fairness

use std::time::{Duration, Instant};

use flx_core::QosClass;
use flx_mesh::{
    DEFAULT_CONTROL_LANE_CAP, DEFAULT_CONTROL_QUEUE_CAP, FailoverReason, FourLanePolicy,
    FourLaneQosScheduler, HlcTimestamp, MAX_FAILOVER_HISTORY, MAX_MULTIPATH_PAYLOAD_BYTES,
    MAX_ORI_SYNC_FRAME_BYTES, MAX_REORDER_WINDOW, MultipathConfig, MultipathError, MultipathFrame,
    MultipathFrameKind, MultipathReceiver, MultipathSession, MultipathUdpPeer, OriCrdtDelta,
    OriCrdtEntry, OriCrdtStore, OriEntryPayload, OriNamespace, OriSyncChannel, OriSyncError,
    OriSyncFrame, OriSyncKey, PathKind, QosLane, QosPacket, QosPacketScheduler, SyncActorRole,
    VaultCiphertext, VaultSecretBytes, send_with_zero_drop_failover,
};
use tokio::net::UdpSocket;
use tokio::time::sleep;

#[tokio::test]
async fn p0_5_and_p2_4_multipath_auth_oom_overflow_epoch_forged_ack_and_ring_cap() {
    let sid = [0xAA; 16];
    let key = [0x55; 32];
    let bad_key = [0x99; 32];

    // 1. 32-bit length wrap & oversized payload rejected cleanly without OOM
    let mut wrapped = vec![0u8; MultipathFrame::HEADER_LEN];
    wrapped[0..4].copy_from_slice(b"FLXM");
    wrapped[4] = 1;
    wrapped[35..39].copy_from_slice(&(u32::MAX - 10).to_be_bytes());
    assert!(matches!(
        MultipathFrame::decode(&wrapped),
        Err(MultipathError::MalformedFrame(_))
    ));
    let mut huge_len = wrapped.clone();
    huge_len[35..39].copy_from_slice(&((MAX_MULTIPATH_PAYLOAD_BYTES as u32) + 1).to_be_bytes());
    assert!(matches!(
        MultipathFrame::decode(&huge_len),
        Err(MultipathError::MalformedFrame(_))
    ));

    // 2. MAC authentication blocks tampered/forged frames
    let f = MultipathFrame {
        kind: MultipathFrameKind::Data,
        session_id: sid,
        path_epoch: 2,
        path_id: 1,
        seq: 0,
        payload: b"hello".to_vec(),
    };
    let wire = f.encode_authenticated(&key).unwrap();
    assert!(matches!(
        MultipathFrame::decode_authenticated(&wire, &bad_key),
        Err(MultipathError::AuthenticationFailed)
    ));
    let mut tampered = wire.clone();
    tampered[25] ^= 0x01;
    assert!(matches!(
        MultipathFrame::decode_authenticated(&tampered, &key),
        Err(MultipathError::AuthenticationFailed)
    ));

    // 3. Receiver rejects non-Data, stale path_epoch, and out-of-window OOM flooding
    let mut rx = MultipathReceiver::new(sid);
    let ack_frame = MultipathFrame {
        kind: MultipathFrameKind::Ack,
        ..f.clone()
    };
    assert!(matches!(
        rx.ingest(ack_frame),
        Err(MultipathError::MalformedFrame(_))
    ));
    rx.ingest(f.clone()).unwrap();
    let stale_ep = MultipathFrame {
        path_epoch: 1,
        seq: 1,
        ..f.clone()
    };
    assert_eq!(
        rx.ingest(stale_ep).unwrap_err(),
        MultipathError::StalePathEpoch
    );
    let far_future = MultipathFrame {
        seq: 1 + MAX_REORDER_WINDOW as u64,
        ..f.clone()
    };
    assert_eq!(
        rx.ingest(far_future).unwrap_err(),
        MultipathError::WindowExceeded
    );

    // 4. Live MultipathUdpPeer drops forged unauthenticated UDP packets
    let peer = MultipathUdpPeer::start_loopback(sid, key).await.unwrap();
    let evil = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    evil.send_to(&f.encode(), peer.listen_addr).await.unwrap();
    evil.send_to(&f.encode_authenticated(&bad_key).unwrap(), peer.listen_addr)
        .await
        .unwrap();
    sleep(Duration::from_millis(30)).await;
    assert!(peer.delivered_snapshot().await.is_empty());

    // 5. Forged ACK from wrong UDP source IP/port MUST NOT cancel inflight retransmission
    let sender = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let sender_addr = sender.local_addr().unwrap();
    let dead_sink = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let mut sess_ack = MultipathSession::new(
        sid,
        MultipathConfig::default(),
        vec![(
            1,
            "dead".into(),
            PathKind::Wifi,
            dead_sink.local_addr().unwrap(),
        )],
        Instant::now(),
    )
    .unwrap();
    let forged_ack = MultipathFrame {
        kind: MultipathFrameKind::Ack,
        session_id: sid,
        path_epoch: 1,
        path_id: 1,
        seq: 0,
        payload: Vec::new(),
    }
    .encode_authenticated(&key)
    .unwrap();
    // Send authentic-key ACK from evil socket (NOT dead_sink's remote_addr!)
    evil.send_to(&forged_ack, sender_addr).await.unwrap();
    assert!(
        send_with_zero_drop_failover(
            &sender,
            &mut sess_ack,
            &key,
            b"x".to_vec(),
            Duration::from_millis(60)
        )
        .await
        .is_err(),
        "ACK from mismatched UDP source MUST be rejected"
    );

    // 6. P2-4: bounded failovers ring
    let t0 = Instant::now();
    let mut sess = MultipathSession::new(
        sid,
        MultipathConfig::default(),
        vec![
            (
                1,
                "p1".into(),
                PathKind::Wifi,
                "127.0.0.1:10001".parse().unwrap(),
            ),
            (
                2,
                "p2".into(),
                PathKind::Cellular5g,
                "127.0.0.1:10002".parse().unwrap(),
            ),
        ],
        t0,
    )
    .unwrap();
    for i in 0..(MAX_FAILOVER_HISTORY + 10) {
        let prev = sess.active_path_id();
        let _ = sess
            .trigger_failover(FailoverReason::ExplicitFault, t0)
            .unwrap();
        sess.on_standby_pong(prev, 10, t0 + Duration::from_millis(i as u64));
    }
    assert_eq!(sess.failover_events().len(), MAX_FAILOVER_HISTORY);
}

#[test]
fn p1_4_ori_crdt_human_preemption_atomic_clock_seq0_and_vault_aad() {
    let owner = "did:flx:owner:alice";
    let mut store = OriCrdtStore::new(owner, "mac-a", 1_700_000_000_000).unwrap();

    // 1. Human revokes at t=1000; AI at t=1001 MUST NOT overwrite human-preempted entry!
    let revoked = store
        .revoke_entry(
            OriNamespace::PersonalLexicon,
            "k1",
            SyncActorRole::Human,
            "human:alice",
            1_700_000_001_000,
        )
        .unwrap();
    let ai_higher = OriCrdtEntry {
        namespace: OriNamespace::PersonalLexicon,
        key: "k1".into(),
        payload: OriEntryPayload::Utf8Text {
            value: "ai-hijack".into(),
        },
        hlc: HlcTimestamp::new(1_700_000_002_000, 0, "node-ai"),
        actor_role: SyncActorRole::Ai,
        actor_id: "ai:agent".into(),
        deleted: false,
        human_preempted: false,
    };
    store
        .merge_delta(
            &OriCrdtDelta {
                owner_actor: owner.into(),
                entries: vec![ai_higher.clone()],
            },
            1_700_000_002_000,
        )
        .unwrap();
    assert!(
        store
            .get_live(OriNamespace::PersonalLexicon, "k1")
            .is_none()
    );

    // Commutativity: reverse merge order converges to the same human-preempted tombstone
    let mut store_b = OriCrdtStore::new(owner, "phone-b", 1_700_000_000_000).unwrap();
    store_b
        .merge_delta(
            &OriCrdtDelta {
                owner_actor: owner.into(),
                entries: vec![ai_higher, revoked],
            },
            1_700_000_002_000,
        )
        .unwrap();
    assert!(
        store_b
            .get_live(OriNamespace::PersonalLexicon, "k1")
            .is_none()
    );

    // AI cannot spoof human_preempted = true
    let spoofed_preempt = OriCrdtEntry {
        namespace: OriNamespace::PersonalLexicon,
        key: "k2".into(),
        payload: OriEntryPayload::Tombstone,
        hlc: HlcTimestamp::new(1_700_000_003_000, 0, "node-ai"),
        actor_role: SyncActorRole::Ai,
        actor_id: "ai:agent".into(),
        deleted: true,
        human_preempted: true,
    };
    assert_eq!(
        store
            .merge_delta(
                &OriCrdtDelta {
                    owner_actor: owner.into(),
                    entries: vec![spoofed_preempt],
                },
                1_700_000_003_000,
            )
            .unwrap_err(),
        OriSyncError::HumanPreemptionRequired
    );

    // 2. OriSyncFrame oversized ciphertext + seq=0 epoch rollback protection
    let key = OriSyncKey::from_master_secret(&[0x33; 32]);
    let delta = OriCrdtDelta {
        owner_actor: owner.into(),
        entries: vec![],
    };
    let mut chan = OriSyncChannel::new(owner, key.clone(), 1).unwrap();
    let mut bad_big = OriSyncFrame::seal_with_nonce(&key, owner, 1, 1, [1; 12], &delta).unwrap();
    bad_big.ciphertext = vec![0u8; MAX_ORI_SYNC_FRAME_BYTES + 17];
    assert_eq!(
        bad_big.open(&key, owner).unwrap_err(),
        OriSyncError::PayloadTooLarge
    );

    let seq0_ep2 = OriSyncFrame::seal_with_nonce(&key, owner, 2, 0, [2; 12], &delta).unwrap();
    assert_eq!(
        chan.open_frame(&seq0_ep2).unwrap_err(),
        OriSyncError::ReplayDetected
    );
    let ep1_seq1 = OriSyncFrame::seal_with_nonce(&key, owner, 1, 1, [3; 12], &delta).unwrap();
    assert!(chan.open_frame(&ep1_seq1).is_ok());

    // 3. Vault AAD collision defense: ("a", "b|c") != ("a|b", "c")
    let vkey = [0x88; 32];
    let mut secret = VaultSecretBytes::new(b"vault-secret".to_vec());
    let env = VaultCiphertext::seal(&vkey, "a", "b|c", 1, [7; 12], &mut secret).unwrap();
    assert!(env.open(&vkey, "a|b", "c").is_err());
    assert_eq!(
        env.open(&vkey, "a", "b|c").unwrap().as_bytes(),
        b"vault-secret"
    );
}

#[test]
fn p2_3_qos_bounded_control_queues_and_bulk_not_starved_by_spatial() {
    let mut q4 = FourLaneQosScheduler::new(FourLanePolicy {
        max_high_priority_burst: 2,
        starvation_max_wait_ms: 5,
        ..FourLanePolicy::default()
    });
    let t0 = Instant::now();
    for i in 0..DEFAULT_CONTROL_QUEUE_CAP {
        assert!(q4.enqueue_at(i as u64, QosClass::Signaling, vec![1], t0));
    }
    assert!(!q4.enqueue_at(9999, QosClass::Signaling, vec![1], t0));

    let mut fair = FourLaneQosScheduler::new(FourLanePolicy {
        max_high_priority_burst: 2,
        starvation_max_wait_ms: 5,
        ..FourLanePolicy::default()
    });
    fair.enqueue_at(1, QosClass::Bulk, vec![0], t0);
    let t_later = t0 + Duration::from_millis(20);
    for i in 0..6u64 {
        fair.enqueue_at(i, QosClass::ControlTunnel, vec![1], t_later);
        fair.enqueue_at(i, QosClass::SpatialSensor, vec![2], t_later);
    }
    let mut saw_bulk = false;
    for _ in 0..6 {
        if let Some(p) = fair.dequeue_at(t_later)
            && p.lane == QosLane::BulkTransfer
        {
            saw_bulk = true;
        }
    }
    assert!(
        saw_bulk,
        "BulkTransfer MUST NOT be starved by SpatialSensor past starvation_max_wait_ms"
    );

    let mut q_old = QosPacketScheduler::new(4, 16);
    for i in 0..DEFAULT_CONTROL_LANE_CAP {
        assert!(q_old.enqueue(QosPacket {
            seq: i as u64,
            class: QosClass::Signaling,
            payload: vec![],
        }));
    }
    assert!(!q_old.enqueue(QosPacket {
        seq: 9999,
        class: QosClass::Signaling,
        payload: vec![],
    }));
    for i in 0..16 {
        assert!(q_old.enqueue(QosPacket {
            seq: i,
            class: QosClass::DatabaseLongLived,
            payload: vec![],
        }));
    }
    assert!(!q_old.enqueue(QosPacket {
        seq: 99,
        class: QosClass::DatabaseLongLived,
        payload: vec![],
    }));
}
