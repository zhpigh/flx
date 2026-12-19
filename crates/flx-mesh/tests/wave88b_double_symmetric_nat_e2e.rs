//! Wave 88B Zero-Mock Real-UDP Double Symmetric NAT Traversal E2E Suite:
//! - Scenario 1: Multi-STUN Cone vs Double Symmetric NAT classification (exact stride) +
//!   0s encrypted relay first-connect + bounded predicted-port UDP punching -> seamless
//!   `< 15ms` direct P2P promotion with 0 drop / 0 reorder control stream.
//! - Scenario 2: Real UDP RFC 6887 PCP & RFC 6886 NAT-PMP mapping response codec,
//!   lease acquisition, explicit router error-code rejection, and bounded fail-closed timeout.
//! - Scenario 3: Carrier-grade fully blocked Double Symmetric NAT -> stable fallback to
//!   same-circle Exit Node borrow / encrypted relay + 100% fail-closed rejection of
//!   cross-circle probes and forged punch packets (0 cross-circle leakage).

#[path = "support/wave88b_helpers.rs"]
mod helpers;
#[path = "support/wave88b_infra_sim.rs"]
mod infra_sim;
#[path = "support/wave88b_nat_sim.rs"]
mod nat_sim;

use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use flx_core::Actor;
use flx_mesh::{
    CircleBorrowFallback, CircleRootKey, DoubleSymmetricPeer, DoubleSymmetricSession,
    ExitDenyReason, NatMappingBehavior, NatPmpResultCode, NatPortMappingProto, NatStridePattern,
    PERSONAL_CIRCLE_ID, PcpMapResponse, PcpResultCode, PortMappingLeaseManager,
    PortMappingProbeOutcome, PortPredictionBudget, TraversalSocket, TraversalTransportPath,
    decode_pcp_map_response_detailed, encode_pcp_map_response, probe_stun_ordered_socket,
};
use helpers::{
    assert_exact_delivery, build_paired_configs, build_two_isolated_circles,
    inject_cross_circle_and_forged_udp, pre_register_peer_on_relay, probe_and_assert_symmetric,
    send_control_range, wait_for_direct_and_samples, wait_for_punch_exhausted,
};
use infra_sim::{
    PortMapGatewayBehavior, UdpPortMappingGateway, UdpRelayForwarder, UdpStunResponder,
};
use nat_sim::{NatBoxMode, SymmetricNatBox};

#[tokio::test]
async fn wave88b_scenario1_double_symmetric_nat_0s_relay_to_direct_p2p_under_15ms() {
    let (stun1, stun2, relay) = (
        UdpStunResponder::start().await,
        UdpStunResponder::start().await,
        UdpRelayForwarder::start().await,
    );
    let stuns = [stun1.addr, stun2.addr];
    let probe_to = Duration::from_millis(400);

    // 1) Cone => EndpointIndependent; two Symmetric NAT boxes => AddressPortDependent + exact stride.
    let nat_cone = SymmetricNatBox::start(NatBoxMode::EndpointIndependentCone, None).await;
    let cone_sock = TraversalSocket::bind_via_gateway(nat_cone.lan_addr())
        .await
        .unwrap();
    let cone = probe_stun_ordered_socket(&cone_sock, &stuns, probe_to).await;
    assert!(cone.probes_succeeded == 2 && cone.nat_type.is_cone());
    assert_eq!(
        cone.mapping_behavior(),
        NatMappingBehavior::EndpointIndependent
    );
    assert_eq!(cone.stride, NatStridePattern::Fixed);

    let nat_a = SymmetricNatBox::start(
        NatBoxMode::Symmetric {
            stride: 2,
            pool_size: 28,
        },
        None,
    )
    .await;
    let nat_b = SymmetricNatBox::start(
        NatBoxMode::Symmetric {
            stride: 3,
            pool_size: 28,
        },
        None,
    )
    .await;
    let (sock_a, report_a) = probe_and_assert_symmetric(nat_a.lan_addr(), &stuns, 2).await;
    let (sock_b, report_b) = probe_and_assert_symmetric(nat_b.lan_addr(), &stuns, 3).await;

    // Unsolicited off-path UDP to Symmetric NAT external port is dropped by RFC 4787 filter.
    let rogue = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    rogue
        .send_to(b"unsolicited", report_a.latest_mapped_addr().unwrap())
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert!(nat_a.dropped_by_filter() >= 1);

    // 2) Start Peer B & Session A: 0s encrypted relay first-connect + bounded predicted punching.
    let circle_key = CircleRootKey::derive(&[0x88u8; 32], PERSONAL_CIRCLE_ID, &[0xA1u8; 32]);
    let (session_id, tag_a, tag_b) = ([0x88u8; 16], *b"NODE_A01", *b"NODE_B02");
    let budget = PortPredictionBudget {
        window_ports: 9,
        max_rounds: 4,
        max_total_probes: 48,
        round_interval_ms: 25,
        port_range: (1024, 65535),
    };
    let (cfg_a, cfg_b) = build_paired_configs(
        session_id,
        (tag_a, tag_b),
        relay.addr,
        (&report_a, &report_b),
        budget,
        Duration::from_millis(40),
    );
    let peer_b = DoubleSymmetricPeer::start(sock_b, circle_key.clone(), cfg_b)
        .await
        .unwrap();
    let session_a = DoubleSymmetricSession::start(sock_a, circle_key, cfg_a)
        .await
        .unwrap();

    // 3) 0s immediate encrypted relay control stream (0 drop, zero plaintext on relay wire).
    let mut expected = Vec::with_capacity(40);
    send_control_range(
        &session_a,
        1..=10,
        "W88B-SECRET-RELAY-CTRL",
        Some(TraversalTransportPath::EncryptedRelay),
        &mut expected,
    )
    .await;
    let captured = relay.captured_wire_frames();
    assert!(
        !captured.is_empty()
            && captured
                .iter()
                .all(|w| !w.windows(16).any(|s| s == b"W88B-SECRET-RELA")),
        "relay MUST only see AEAD ciphertext"
    );

    // 4) Background predicted-port punch seamlessly promotes to DirectP2p (< 15ms p99), 0 loss.
    let promoted = wait_for_direct_and_samples(&session_a, 10, Duration::from_secs(3)).await;
    assert_eq!(promoted.active_path, TraversalTransportPath::DirectP2p);
    assert!(promoted.promotions >= 1 && promoted.punch_probes_sent <= budget.max_total_probes);
    assert!(promoted.direct_p99_rtt_us < 15_000);

    send_control_range(
        &session_a,
        11..=40,
        "W88B-SECRET-DIRECT-CTRL",
        Some(TraversalTransportPath::DirectP2p),
        &mut expected,
    )
    .await;

    let final_tel = session_a.telemetry().await.unwrap();
    assert_eq!(final_tel.acked_control_frames, 40);
    assert_eq!(final_tel.pending_control_frames, 0);
    assert!(final_tel.relay_frames_sent >= 10 && final_tel.direct_frames_sent >= 30);
    assert!(final_tel.direct_p99_rtt_us < 15_000);
    assert_exact_delivery(&peer_b, &expected).await;
    let peer_tel = peer_b.telemetry().await.unwrap();
    assert!(peer_tel.direct_control_received >= 30 && peer_tel.relay_control_received >= 10);
    assert!(nat_a.mappings_created() >= 3 && nat_b.mappings_created() >= 3);

    eprintln!(
        "[WAVE88B-SCENARIO1] nat_a={:?}(stride={:?}) nat_b={:?}(stride={:?}) probes={} direct_p50_us={} direct_p99_us={} samples={} delivered=40/40",
        report_a.nat_type,
        report_a.stride,
        report_b.nat_type,
        report_b.stride,
        final_tel.punch_probes_sent,
        final_tel.direct_p50_rtt_us,
        final_tel.direct_p99_rtt_us,
        final_tel.direct_samples
    );
}

#[tokio::test]
async fn wave88b_scenario2_pcp_nat_pmp_mapping_codec_lease_and_rejection() {
    let client_ip = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 88));
    let mut mgr = PortMappingLeaseManager::new();

    let ext_ip = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 88));
    let gw_ok = UdpPortMappingGateway::start(PortMapGatewayBehavior::PcpSuccess {
        external_port: 54_321,
        external_ip: ext_ip,
        lease_secs: 3600,
    })
    .await;
    let out_ok = mgr
        .probe_and_acquire(
            gw_ok.addr,
            client_ip,
            51_820,
            3600,
            Duration::from_millis(300),
        )
        .await;
    let PortMappingProbeOutcome::Mapped(lease) = out_ok else {
        panic!("expected PCP Mapped outcome, got {out_ok:?}");
    };
    assert_eq!(lease.mapping.protocol, NatPortMappingProto::Pcp);
    assert_eq!(lease.mapping.external_port, 54_321);
    assert_eq!(lease.external_ip, Some(ext_ip));
    assert!(mgr.active_lease(Instant::now()).is_some() && !mgr.needs_renewal(Instant::now()));

    let gw_rej = UdpPortMappingGateway::start(PortMapGatewayBehavior::RejectBoth {
        pcp_code: PcpResultCode::NotAuthorized,
        pmp_code: NatPmpResultCode::NotAuthorizedRefused,
    })
    .await;
    let out_rej = mgr
        .probe_and_acquire(
            gw_rej.addr,
            client_ip,
            51_820,
            3600,
            Duration::from_millis(200),
        )
        .await;
    assert!(matches!(
        out_rej,
        PortMappingProbeOutcome::Rejected {
            protocol: NatPortMappingProto::NatPmp,
            result_code: 2,
            ..
        }
    ));
    assert!(mgr.active_lease(Instant::now()).is_none());

    let nonce = [0x42u8; 12];
    let raw_err = encode_pcp_map_response(&PcpMapResponse {
        result_code: PcpResultCode::NoResources,
        lifetime_secs: 0,
        epoch_secs: 7,
        nonce,
        protocol: 17,
        internal_port: 51_820,
        assigned_external_port: 0,
        assigned_external_ip: IpAddr::V4(Ipv4Addr::UNSPECIFIED),
    });
    assert_eq!(
        decode_pcp_map_response_detailed(&raw_err, &nonce)
            .unwrap()
            .result_code,
        PcpResultCode::NoResources
    );

    let gw_silent = UdpPortMappingGateway::start(PortMapGatewayBehavior::Silent).await;
    let started = Instant::now();
    let out_to = mgr
        .probe_and_acquire(
            gw_silent.addr,
            client_ip,
            51_820,
            3600,
            Duration::from_millis(50),
        )
        .await;
    assert!(matches!(
        out_to,
        PortMappingProbeOutcome::DegradedTimeout { attempts: 2 }
    ));
    assert!(started.elapsed() < Duration::from_millis(400));
    assert!(mgr.active_lease(Instant::now()).is_none());
}

#[tokio::test]
async fn wave88b_scenario3_blocked_double_symmetric_fallback_and_cross_circle_isolation() {
    let (stun1, stun2) = (
        UdpStunResponder::start().await,
        UdpStunResponder::start().await,
    );
    let (relay, exit_relay) = (
        UdpRelayForwarder::start().await,
        UdpRelayForwarder::start().await,
    );
    let infra = vec![stun1.addr, stun2.addr, relay.addr, exit_relay.addr];
    let sym = NatBoxMode::Symmetric {
        stride: 2,
        pool_size: 20,
    };
    let nat_a = SymmetricNatBox::start(sym, Some(infra.clone())).await;
    let nat_b = SymmetricNatBox::start(sym, Some(infra)).await;
    let stuns = [stun1.addr, stun2.addr];
    let (sock_a, report_a) = probe_and_assert_symmetric(nat_a.lan_addr(), &stuns, 2).await;
    let (sock_b, report_b) = probe_and_assert_symmetric(nat_b.lan_addr(), &stuns, 2).await;

    let owner = Actor::Human("owner".to_string());
    let (circles, mut failover) = build_two_isolated_circles(&owner);
    let key_personal = CircleRootKey::derive(&[0x88u8; 32], PERSONAL_CIRCLE_ID, &[0xC1u8; 32]);
    let key_work = CircleRootKey::derive(&[0x88u8; 32], "work", &[0xD2u8; 32]);
    let (session_id, tag_a, tag_b) = ([0x99u8; 16], *b"BLKA_001", *b"BLKB_002");
    let budget = PortPredictionBudget {
        window_ports: 6,
        max_rounds: 2,
        max_total_probes: 12,
        round_interval_ms: 15,
        ..PortPredictionBudget::default()
    };
    let (mut cfg_a, cfg_b) = build_paired_configs(
        session_id,
        (tag_a, tag_b),
        relay.addr,
        (&report_a, &report_b),
        budget,
        Duration::from_millis(5),
    );
    cfg_a.circle_borrow = Some(
        CircleBorrowFallback::new(circles.clone(), failover.clone(), "peer-a")
            .with_exit_endpoint("exit-personal", exit_relay.addr),
    );

    pre_register_peer_on_relay(
        &sock_b,
        exit_relay.addr,
        &key_personal,
        session_id,
        tag_b,
        tag_a,
    )
    .await;

    let peer_b = DoubleSymmetricPeer::start(sock_b, key_personal.clone(), cfg_b)
        .await
        .unwrap();
    let session_a = DoubleSymmetricSession::start(sock_a, key_personal.clone(), cfg_a)
        .await
        .unwrap();

    let mut expected = Vec::with_capacity(20);
    send_control_range(&session_a, 1..=10, "W88B-BLOCKED-PRE", None, &mut expected).await;
    let exhausted = wait_for_punch_exhausted(&session_a, Duration::from_secs(2)).await;
    assert!(exhausted.punch_exhausted && exhausted.punch_probes_sent == budget.max_total_probes);
    assert!(nat_a.dropped_by_block() >= budget.max_total_probes as u64);
    assert!(matches!(
        exhausted.active_path,
        TraversalTransportPath::CircleExitBorrow {
            ref circle_id,
            ref exit_peer_id,
            ..
        } if circle_id == PERSONAL_CIRCLE_ID && exit_peer_id == "exit-personal"
    ));

    send_control_range(&session_a, 11..=20, "W88B-BORROW-POST", None, &mut expected).await;
    assert!(exit_relay.forwarded_count() >= 10);

    inject_cross_circle_and_forged_udp(
        relay.addr,
        session_id,
        tag_a,
        tag_b,
        &key_personal,
        &key_work,
    )
    .await;
    tokio::time::sleep(Duration::from_millis(40)).await;

    let peer_tel = peer_b.telemetry().await.unwrap();
    assert!(peer_tel.cross_circle_rejected >= 3 && peer_tel.forged_packets_rejected >= 1);
    assert!(peer_tel.direct_peer_addr.is_none());
    assert_exact_delivery(&peer_b, &expected).await;

    failover
        .revoke_exit_node(PERSONAL_CIRCLE_ID, "exit-personal", &owner)
        .unwrap();
    let mut denied_borrow = CircleBorrowFallback::new(circles, failover, "peer-a");
    assert_eq!(
        denied_borrow.resolve_same_circle_exit(PERSONAL_CIRCLE_ID),
        Err(ExitDenyReason::NoHealthyExitInCircle)
    );
}
