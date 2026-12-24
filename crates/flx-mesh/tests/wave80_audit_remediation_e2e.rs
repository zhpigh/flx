//! Wave 80 P2-1 & P2-2 zero-mock regression tests in `flx-mesh`:
//! - P2-1: `OrderedControlState::ingest` never deadlocks when `reorder_buf` holds `MAX_REORDER_BUFFER`
//!   (256) future out-of-order frames and the delayed head-of-line frame `next_expected_seq` arrives.
//! - P2-2: `CircleExitFailover::resolve_or_failover` preserves `active_by_circle` and emits zero bogus
//!   failover events when the active exit peer itself (or a healthy exit candidate) requests an exit.

use std::time::Duration;

use flx_core::Actor;
use flx_mesh::{
    CircleExitFailover, CircleExitVerdict, CircleManager, ControlWireFrame, ControlWireKind,
    ExitDenyReason, PERSONAL_CIRCLE_ID, UdpControlPeer, VpnSharePolicy,
};
use tokio::net::UdpSocket;
use tokio::time::timeout;

#[tokio::test]
async fn wave80_p2_1_reorder_buffer_full_does_not_deadlock_head_of_line() {
    const WINDOW: u64 = 256;
    let session_id = [0x80u8; 16];
    let peer = UdpControlPeer::start_loopback(session_id).await.unwrap();
    let client = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let mut ack_buf = [0u8; 256];

    // 1. Fill `reorder_buf` completely with out-of-order future frames 2..=257 (holding back seq=1).
    for seq in 2..=(WINDOW + 1) {
        let payload = format!("ooo-{seq}").into_bytes();
        let wire = ControlWireFrame::data(session_id, seq, 1, payload)
            .encode()
            .unwrap();
        client.send_to(&wire, peer.listen_addr).await.unwrap();
        let (n, _) = timeout(Duration::from_secs(1), client.recv_from(&mut ack_buf))
            .await
            .expect("future frame within reorder window must be ACKed")
            .unwrap();
        let ack = ControlWireFrame::decode(&ack_buf[..n]).unwrap();
        assert_eq!(ack.kind, ControlWireKind::Ack);
        assert_eq!(ack.seq, seq);
    }
    assert!(
        peer.delivered_frames().await.is_empty(),
        "no frames may be delivered before missing seq=1 arrives"
    );

    // 2. A far-future frame beyond the reorder window must be rejected (no ACK).
    let far_wire = ControlWireFrame::data(session_id, WINDOW + 500, 1, b"far".to_vec())
        .encode()
        .unwrap();
    client.send_to(&far_wire, peer.listen_addr).await.unwrap();
    assert!(
        timeout(Duration::from_millis(40), client.recv_from(&mut ack_buf))
            .await
            .is_err(),
        "out-of-window future frame must not be ACKed"
    );

    // 3. Delayed head-of-line frame seq=1 arrives while reorder_buf.len() == 256:
    //    MUST NOT deadlock — must ACK seq=1 and drain all 257 ordered frames 1..=257!
    let hol_wire = ControlWireFrame::data(session_id, 1, 1, b"hol-1".to_vec())
        .encode()
        .unwrap();
    client.send_to(&hol_wire, peer.listen_addr).await.unwrap();
    let (n, _) = timeout(Duration::from_secs(1), client.recv_from(&mut ack_buf))
        .await
        .expect("head-of-line seq=1 must be ACKed even when reorder_buf is full")
        .unwrap();
    let ack = ControlWireFrame::decode(&ack_buf[..n]).unwrap();
    assert_eq!(ack.kind, ControlWireKind::Ack);
    assert_eq!(ack.seq, 1);

    let delivered = peer.delivered_frames().await;
    assert_eq!(delivered.len(), (WINDOW + 1) as usize);
    for (idx, frame) in delivered.iter().enumerate() {
        assert_eq!(frame.seq, (idx + 1) as u64);
    }
    assert_eq!(delivered[0].payload, b"hol-1");
    assert_eq!(
        delivered[WINDOW as usize].payload,
        format!("ooo-{}", WINDOW + 1).as_bytes()
    );

    // 4. Subsequent frame seq=258 delivers immediately after the drain.
    let next_seq = WINDOW + 2;
    let next_wire = ControlWireFrame::data(session_id, next_seq, 1, b"post-drain".to_vec())
        .encode()
        .unwrap();
    client.send_to(&next_wire, peer.listen_addr).await.unwrap();
    let (n, _) = timeout(Duration::from_secs(1), client.recv_from(&mut ack_buf))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        ControlWireFrame::decode(&ack_buf[..n]).unwrap().seq,
        next_seq
    );
    assert_eq!(peer.delivered_frames().await.len(), (WINDOW + 2) as usize);
}

#[test]
fn wave80_p2_2_self_request_exit_preserves_active_circle_state_and_audit() {
    let owner = Actor::Human("owner".to_string());
    let mut circles = CircleManager::with_seed([0x80u8; 32]);
    let pol = VpnSharePolicy::ExitOnly {
        target_group_id: "ai-line".to_string(),
    };
    circles
        .set_vpn_share_policy(PERSONAL_CIRCLE_ID, pol.clone(), &owner)
        .unwrap();
    for (pid, name) in [
        ("p-client", "phone"),
        ("p-exit-1", "mac-primary"),
        ("p-exit-2", "mac-standby"),
    ] {
        circles
            .add_peer(PERSONAL_CIRCLE_ID, pid, name, &owner)
            .unwrap();
    }

    let mut fo = CircleExitFailover::new();
    fo.register_exit_node(
        &circles,
        PERSONAL_CIRCLE_ID,
        "p-exit-1",
        pol.clone(),
        1,
        &owner,
    )
    .unwrap();
    fo.register_exit_node(&circles, PERSONAL_CIRCLE_ID, "p-exit-2", pol, 2, &owner)
        .unwrap();

    // 1. Cold-start self-request by prio-1 exit returns standby without poisoning active_by_circle.
    let cold_self = fo.resolve_or_failover(&circles, PERSONAL_CIRCLE_ID, "p-exit-1");
    assert_eq!(cold_self.exit_peer_id(), Some("p-exit-2"));
    assert_eq!(fo.active_exit_for(PERSONAL_CIRCLE_ID), None);
    assert!(fo.failover_events().is_empty());

    // 2. Normal client selects prio-1 `p-exit-1` as circle-wide active exit.
    let client_sel = fo.resolve_or_failover(&circles, PERSONAL_CIRCLE_ID, "p-client");
    assert_eq!(client_sel.exit_peer_id(), Some("p-exit-1"));
    assert_eq!(fo.active_exit_for(PERSONAL_CIRCLE_ID), Some("p-exit-1"));

    // 3. Active exit `p-exit-1` requesting an exit gets `p-exit-2` (`peer_id != requester_peer_id`)
    //    WITHOUT overwriting `active_by_circle` or emitting a bogus `PeerOfflineOrRemoved` event.
    let active_self = fo.resolve_or_failover(&circles, PERSONAL_CIRCLE_ID, "p-exit-1");
    match active_self {
        CircleExitVerdict::Selected {
            exit_peer_id,
            failover_occurred,
            previous_exit_peer_id,
            ..
        } => {
            assert_eq!(exit_peer_id, "p-exit-2");
            assert!(!failover_occurred);
            assert_eq!(previous_exit_peer_id, None);
        }
        other => panic!("expected Selected(p-exit-2), got {other:?}"),
    }
    assert_eq!(fo.active_exit_for(PERSONAL_CIRCLE_ID), Some("p-exit-1"));
    assert!(fo.failover_events().is_empty());

    // 4. Subsequent `p-client` lookup stays pinned to prio-1 `p-exit-1`!
    assert_eq!(
        fo.resolve_or_failover(&circles, PERSONAL_CIRCLE_ID, "p-client")
            .exit_peer_id(),
        Some("p-exit-1")
    );

    // 5. Even when standby `p-exit-2` is offline, `p-exit-1` self-requesting returns NoAvailableExit
    //    WITHOUT clearing `active_by_circle["personal"]` (which remains healthy for `p-client`).
    circles
        .disconnect_peer(PERSONAL_CIRCLE_ID, "p-exit-2", &owner)
        .unwrap();
    assert_eq!(
        fo.resolve_or_failover(&circles, PERSONAL_CIRCLE_ID, "p-exit-1"),
        CircleExitVerdict::NoAvailableExit {
            circle_id: PERSONAL_CIRCLE_ID.to_string(),
            reason: ExitDenyReason::NoHealthyExitInCircle,
            cleared_previous_exit: None,
        }
    );
    assert_eq!(fo.active_exit_for(PERSONAL_CIRCLE_ID), Some("p-exit-1"));
    assert_eq!(
        fo.resolve_or_failover(&circles, PERSONAL_CIRCLE_ID, "p-client")
            .exit_peer_id(),
        Some("p-exit-1")
    );
    assert!(fo.failover_events().is_empty());
}
