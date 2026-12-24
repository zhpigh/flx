//! Shared scenario builders and assertion helpers for Wave 88B real-UDP E2E tests.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use flx_core::Actor;
use flx_mesh::{
    CircleExitFailover, CircleManager, CircleRootKey, ConcurrentStunReport, DetailedNatType,
    DoubleSymmetricConfig, DoubleSymmetricPeer, DoubleSymmetricSession, DoubleSymmetricTelemetry,
    NatMappingBehavior, NatStridePattern, NatTraversalFrame, NatTraversalFrameKind,
    PERSONAL_CIRCLE_ID, PeerPunchTarget, PortPredictionBudget, TraversalSocket,
    TraversalTransportPath, VpnSharePolicy, probe_stun_ordered_socket,
};
use tokio::net::UdpSocket;

pub fn build_two_isolated_circles(owner: &Actor) -> (CircleManager, CircleExitFailover) {
    let mut circles = CircleManager::with_seed([0x88u8; 32]);
    let personal_policy = VpnSharePolicy::ExitOnly {
        target_group_id: "personal-egress".to_string(),
    };
    let work_policy = VpnSharePolicy::ExitOnly {
        target_group_id: "work-egress".to_string(),
    };
    for (peer, dev) in [
        ("peer-a", "mac"),
        ("peer-b", "iphone"),
        ("exit-personal", "home-gw"),
    ] {
        circles
            .add_peer(PERSONAL_CIRCLE_ID, peer, dev, owner)
            .unwrap();
    }
    circles
        .set_vpn_share_policy(PERSONAL_CIRCLE_ID, personal_policy.clone(), owner)
        .unwrap();
    circles.create_circle("work", "Work", owner).unwrap();
    circles
        .add_peer("work", "exit-work", "corp-gw", owner)
        .unwrap();
    circles
        .set_vpn_share_policy("work", work_policy.clone(), owner)
        .unwrap();

    let mut failover = CircleExitFailover::new();
    failover
        .register_exit_node(
            &circles,
            PERSONAL_CIRCLE_ID,
            "exit-personal",
            personal_policy,
            1,
            owner,
        )
        .unwrap();
    failover
        .register_exit_node(&circles, "work", "exit-work", work_policy, 1, owner)
        .unwrap();
    (circles, failover)
}

pub fn build_paired_configs(
    session_id: [u8; 16],
    tags: ([u8; 8], [u8; 8]),
    relay_addr: SocketAddr,
    reports: (&ConcurrentStunReport, &ConcurrentStunReport),
    budget: PortPredictionBudget,
    punch_delay: Duration,
) -> (DoubleSymmetricConfig, DoubleSymmetricConfig) {
    let (tag_a, tag_b) = tags;
    let (report_a, report_b) = reports;
    let mut cfg_a =
        DoubleSymmetricConfig::new(PERSONAL_CIRCLE_ID, session_id, tag_a, tag_b, relay_addr);
    cfg_a.punch_budget = budget;
    cfg_a.punch_start_delay = punch_delay;
    cfg_a.remote_punch_target = Some(PeerPunchTarget {
        peer_ip: report_b.latest_mapped_addr().unwrap().ip(),
        observed_base_port: report_b.latest_mapped_addr().unwrap().port(),
        stride: report_b.stride,
    });

    let mut cfg_b =
        DoubleSymmetricConfig::new(PERSONAL_CIRCLE_ID, session_id, tag_b, tag_a, relay_addr);
    cfg_b.punch_budget = budget;
    cfg_b.punch_start_delay = punch_delay;
    cfg_b.remote_punch_target = Some(PeerPunchTarget {
        peer_ip: report_a.latest_mapped_addr().unwrap().ip(),
        observed_base_port: report_a.latest_mapped_addr().unwrap().port(),
        stride: report_a.stride,
    });
    (cfg_a, cfg_b)
}

pub async fn wait_for_direct_and_samples(
    session: &DoubleSymmetricSession,
    min_samples: usize,
    max_wait: Duration,
) -> DoubleSymmetricTelemetry {
    let deadline = Instant::now() + max_wait;
    loop {
        let tel = session.telemetry().await.expect("session telemetry");
        if tel.active_path == TraversalTransportPath::DirectP2p && tel.direct_samples >= min_samples
        {
            return tel;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for DirectP2p & {min_samples} samples: {tel:?}"
        );
        tokio::time::sleep(Duration::from_millis(8)).await;
    }
}

pub async fn wait_for_punch_exhausted(
    session: &DoubleSymmetricSession,
    max_wait: Duration,
) -> DoubleSymmetricTelemetry {
    let deadline = Instant::now() + max_wait;
    loop {
        let tel = session.telemetry().await.expect("session telemetry");
        if tel.punch_exhausted {
            return tel;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for bounded punch budget exhaustion: {tel:?}"
        );
        tokio::time::sleep(Duration::from_millis(8)).await;
    }
}

pub async fn send_control_range(
    session: &DoubleSymmetricSession,
    range: std::ops::RangeInclusive<u64>,
    prefix: &str,
    expected_path: Option<TraversalTransportPath>,
    expected: &mut Vec<Vec<u8>>,
) {
    for seq in range {
        let payload = format!("{prefix}-{seq:02}").into_bytes();
        let rcpt = session.send_control(payload.clone()).await.unwrap();
        assert_eq!(rcpt.seq, seq);
        if let Some(ref want) = expected_path {
            assert_eq!(&rcpt.path, want);
        }
        expected.push(payload);
    }
}

pub async fn assert_exact_delivery(peer: &DoubleSymmetricPeer, expected: &[Vec<u8>]) {
    let delivered = peer.delivered_frames().await;
    assert_eq!(delivered.len(), expected.len());
    for (idx, frame) in delivered.iter().enumerate() {
        assert_eq!(frame.seq, (idx + 1) as u64);
        assert_eq!(frame.payload, expected[idx]);
    }
}

pub async fn probe_and_assert_symmetric(
    lan_addr: SocketAddr,
    stuns: &[SocketAddr],
    expected_stride: i32,
) -> (TraversalSocket, ConcurrentStunReport) {
    let sock = TraversalSocket::bind_via_gateway(lan_addr).await.unwrap();
    let report = probe_stun_ordered_socket(&sock, stuns, Duration::from_millis(400)).await;
    assert_eq!(report.probes_succeeded, stuns.len());
    assert_eq!(report.nat_type, DetailedNatType::Symmetric);
    assert_eq!(
        report.mapping_behavior(),
        NatMappingBehavior::AddressPortDependent
    );
    assert_eq!(
        report.stride,
        NatStridePattern::Sequential {
            delta: expected_stride
        }
    );
    (sock, report)
}

pub async fn pre_register_peer_on_relay(
    sock: &flx_mesh::TraversalSocket,
    relay_addr: SocketAddr,
    circle_key: &CircleRootKey,
    session_id: [u8; 16],
    sender_tag: [u8; 8],
    target_tag: [u8; 8],
) {
    let reg = NatTraversalFrame {
        kind: NatTraversalFrameKind::RelayRegister,
        circle_tag: [0u8; 8],
        session_id,
        sender_tag,
        target_tag,
        seq: 0,
        nonce: [0x55u8; 12],
        payload: Vec::new(),
    }
    .seal(circle_key, PERSONAL_CIRCLE_ID)
    .unwrap();
    sock.send_to(&reg, relay_addr).await.unwrap();
}

pub async fn inject_cross_circle_and_forged_udp(
    relay_addr: SocketAddr,
    session_id: [u8; 16],
    tag_a: [u8; 8],
    tag_b: [u8; 8],
    key_personal: &CircleRootKey,
    key_work: &CircleRootKey,
) {
    let attacker = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    for kind in [
        NatTraversalFrameKind::PunchSyn,
        NatTraversalFrameKind::PunchSynAck,
        NatTraversalFrameKind::ControlData,
    ] {
        let cross_wire = NatTraversalFrame {
            kind,
            circle_tag: [0u8; 8],
            session_id,
            sender_tag: *b"WORK_999",
            target_tag: tag_b,
            seq: 999,
            nonce: [0x77u8; 12],
            payload: b"CROSS-CIRCLE-LEAK".to_vec(),
        }
        .seal(key_work, "work")
        .unwrap();
        attacker.send_to(&cross_wire, relay_addr).await.unwrap();
    }
    let mut forged = NatTraversalFrame {
        kind: NatTraversalFrameKind::PunchSyn,
        circle_tag: [0u8; 8],
        session_id,
        sender_tag: tag_a,
        target_tag: tag_b,
        seq: 0,
        nonce: [0x66u8; 12],
        payload: Vec::new(),
    }
    .seal(key_personal, PERSONAL_CIRCLE_ID)
    .unwrap();
    let last = forged.len() - 1;
    forged[last] ^= 0xAA;
    attacker.send_to(&forged, relay_addr).await.unwrap();
}
