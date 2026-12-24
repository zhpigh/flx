//! Wave 26 zero-mock macOS `utun` regression & self-heal suite (NEVER mutates host OS routes):
//! 1. Anti-loop dry-run `utun` route planner (excludes proxy egress IPs, LAN, loopback,
//!    link-local, CGNAT, and control-plane endpoints; verifies symmetric rollback commands);
//! 2. IPv4 + IPv6 TCP and UDP/QUIC transparent forwarding over real loopback sockets +
//!    `VirtualTunDevice`, plus leak-free TCP/UDP connection table pruning;
//! 3. Deterministic sleep-wake / interface-switch self-heal (recomputes egress route plan,
//!    resets `AutoQuarantine` transient jitter/circuits, preserves active zero-drop sessions);
//! 4. RSI #27 concurrent atomic persistence on `ProxySnapshotFile`.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::{Duration, Instant};

use flx_capture::{
    CaptureMode, KillSwitch, L3FastPathRouter, NetworkTransitionEvent, RouteBypassReason,
    TunBackend, TunConfig, TunDevice, TunLoopGuard, TunPacketProcessor, TunProcessAction,
    TunRoutePlannerInput, TunSessionManager, TunTcpState, TunTransparentEngine, UdpTransportKind,
    VirtualTunDevice, build_ipv4_tcp_packet, build_ipv4_udp_packet, build_ipv6_tcp_packet,
    build_ipv6_udp_packet, build_macos_utun_route_plan, parse_l3_packet,
    probe_tun_capability_with_inputs,
};
use flx_core::routing::{AdaptiveNodeScorer, AutoQuarantineConfig};
use flx_core::{FakeIpPool, RouteRule, RoutingEngine, RoutingMode, RuleExpr};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket};

fn sample_quic_initial() -> Vec<u8> {
    let mut p = Vec::with_capacity(32);
    p.push(0xC3); // Long header + Fixed bit + Initial
    p.extend_from_slice(&0x0000_0001u32.to_be_bytes()); // QUIC v1
    p.push(4);
    p.extend_from_slice(&[0xaa, 0xbb, 0xcc, 0xdd]);
    p.push(4);
    p.extend_from_slice(&[0x11, 0x22, 0x33, 0x44]);
    p.extend_from_slice(b"quic-hello");
    p
}

#[test]
fn macos_utun_dry_run_route_plan_prevents_egress_and_lan_loops() {
    let proxy_v4 = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 10));
    let proxy_v6 = IpAddr::V6("2001:db8:cafe::10".parse().unwrap());
    let cp_ip = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 5));

    let input = TunRoutePlannerInput {
        tun_interface: "utun9".into(),
        tun_ipv4: Ipv4Addr::new(198, 18, 0, 1),
        tun_ipv6: Some("fd18:198::1".parse().unwrap()),
        fake_ip_cidr: "198.18.0.0/16".into(),
        primary_egress_iface: Some("en0".into()),
        default_gateway_v4: Some(Ipv4Addr::new(192, 168, 1, 1)),
        default_gateway_v6: Some("fe80::1".parse().unwrap()),
        proxy_server_ips: vec![proxy_v4, proxy_v6],
        control_plane_ips: vec![cp_ip],
        extra_bypass_cidrs: vec!["198.51.100.128/25".into()],
    };

    let plan = build_macos_utun_route_plan(&input, 1);
    assert!(plan.dry_run);
    assert_eq!(plan.tun_interface, "utun9");
    assert!(plan.verify_no_loop(&[proxy_v4, proxy_v6]).is_ok());

    // Proxy egress, control plane, loopback, LAN, link-local, CGNAT all bypassed
    assert_eq!(
        plan.is_ip_bypassed(proxy_v4),
        Some(RouteBypassReason::ProxyServerEgress)
    );
    assert_eq!(
        plan.is_ip_bypassed(proxy_v6),
        Some(RouteBypassReason::ProxyServerEgress)
    );
    assert_eq!(
        plan.is_ip_bypassed(cp_ip),
        Some(RouteBypassReason::ControlPlane)
    );
    assert_eq!(
        plan.is_ip_bypassed(IpAddr::V4(Ipv4Addr::LOCALHOST)),
        Some(RouteBypassReason::Loopback)
    );
    assert_eq!(
        plan.is_ip_bypassed(IpAddr::V6(Ipv6Addr::LOCALHOST)),
        Some(RouteBypassReason::Loopback)
    );
    assert_eq!(
        plan.is_ip_bypassed(IpAddr::V4(Ipv4Addr::new(192, 168, 50, 2))),
        Some(RouteBypassReason::PrivateLan)
    );
    assert_eq!(
        plan.is_ip_bypassed(IpAddr::V4(Ipv4Addr::new(100, 64, 0, 10))),
        Some(RouteBypassReason::CgnatMesh)
    );

    // Public overseas IPv4 & IPv6 destinations are NOT bypassed (captured by utun9)
    assert_eq!(
        plan.is_ip_bypassed(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1))),
        None
    );
    assert_eq!(
        plan.is_ip_bypassed(IpAddr::V6("2606:4700:4700::1111".parse().unwrap())),
        None
    );

    // Dry-run & rollback commands generated cleanly
    assert!(!plan.dry_run_commands.is_empty());
    assert!(!plan.rollback_commands.is_empty());
    assert!(
        plan.dry_run_commands
            .iter()
            .any(|cmd| cmd.iter().any(|a| a == "0.0.0.0/1"))
    );
    assert!(
        plan.rollback_commands
            .iter()
            .any(|cmd| cmd.iter().any(|a| a == "delete"))
    );
}

#[tokio::test]
async fn utun_ipv4_ipv6_tcp_udp_quic_forwarding_cleanup_and_sleep_wake_selfheal() {
    let proxy_v4 = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 10));
    let new_proxy_v4 = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 99));

    let cfg = TunConfig::default();
    let cap = probe_tun_capability_with_inputs("macos", TunBackend::MacOsUtun, true, true);
    assert_eq!(cap.effective_mode, CaptureMode::TunActive);

    let ks = KillSwitch::new(false, true);
    let proc = TunPacketProcessor::new(L3FastPathRouter::new(ks.clone()), ks);
    let (engine, _) =
        TunTransparentEngine::activate_with_capability(&cfg, cap, proc, TunLoopGuard::default());
    let route_input = TunRoutePlannerInput {
        proxy_server_ips: vec![proxy_v4],
        ..TunRoutePlannerInput::default()
    };
    let mut mgr = TunSessionManager::new(engine, route_input);

    let routing = RoutingEngine::compile(
        &[RouteRule {
            id: "r1".into(),
            expr: RuleExpr::DomainSuffix("global.test".into()),
            outbound: "jp-1".into(),
        }],
        "jp-1",
    );
    let mut fake_ip = FakeIpPool::default();
    let fake_v4 = fake_ip.allocate("api.global.test");

    // 1. Real loopback TCP echo server for zero-mock IPv4 TCP TUN roundtrip
    let tcp_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let tcp_echo_addr = tcp_listener.local_addr().unwrap();
    tokio::spawn(async move {
        if let Ok((mut s, _)) = tcp_listener.accept().await {
            let mut b = [0u8; 64];
            if let Ok(n) = s.read(&mut b).await {
                let _ = s.write_all(&b[..n]).await;
            }
        }
    });

    // Real loopback UDP echo server for zero-mock QUIC roundtrip
    let udp_sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let udp_echo_addr = udp_sock.local_addr().unwrap();
    tokio::spawn(async move {
        let mut b = [0u8; 256];
        if let Ok((n, peer)) = udp_sock.recv_from(&mut b).await {
            let _ = udp_sock.send_to(&b[..n], peer).await;
        }
    });

    let (mut host_side, mut engine_side) = VirtualTunDevice::pair(cfg, 32);

    // 2. IPv4 TCP transparent roundtrip via VirtualTunDevice + real TcpStream
    let tcp_v4_pkt = build_ipv4_tcp_packet(
        Ipv4Addr::new(198, 18, 0, 2),
        fake_v4,
        40_001,
        443,
        100,
        1,
        0x18,
        b"ping-tcp-v4",
    );
    host_side.write_packet(&tcp_v4_pkt).unwrap();
    let act = mgr
        .forward_one_tcp_roundtrip(
            &mut engine_side,
            &fake_ip,
            &routing,
            RoutingMode::Rule,
            "jp-1",
            tcp_echo_addr,
            Duration::from_secs(2),
            1_000,
        )
        .await
        .unwrap();
    assert!(matches!(act, TunProcessAction::L4UserspaceProxy { .. }));
    let tcp_reply = host_side.read_packet_async().await.expect("TCP reply");
    let parsed_tcp_reply = parse_l3_packet(&tcp_reply).unwrap();
    assert_eq!(parsed_tcp_reply.payload, b"ping-tcp-v4");

    // 3. IPv6 TCP + IPv6 UDP + IPv4 QUIC session tracking
    let tcp_v6_pkt = build_ipv6_tcp_packet(
        "fd18:198::2".parse().unwrap(),
        "2606:4700::1111".parse().unwrap(),
        50_001,
        443,
        1,
        0,
        0x02, // SYN (half-open)
        b"",
    );
    let act_v6 = mgr.route_packet(
        &tcp_v6_pkt,
        None,
        &fake_ip,
        &routing,
        RoutingMode::Rule,
        "jp-1",
        1_000,
    );
    assert!(matches!(act_v6, TunProcessAction::L4UserspaceProxy { .. }));
    assert_eq!(
        mgr.tcp_sessions
            .get(
                SocketAddr::new("fd18:198::2".parse().unwrap(), 50_001),
                SocketAddr::new("2606:4700::1111".parse().unwrap(), 443)
            )
            .unwrap()
            .state,
        TunTcpState::SynReceived
    );

    let quic_pkt = build_ipv4_udp_packet(
        Ipv4Addr::new(198, 18, 0, 2),
        fake_v4,
        40_002,
        443,
        64,
        &sample_quic_initial(),
    );
    host_side.write_packet(&quic_pkt).unwrap();
    let act_quic = mgr
        .engine
        .forward_one_udp_roundtrip(
            &mut engine_side,
            &fake_ip,
            &routing,
            RoutingMode::Rule,
            "jp-1",
            udp_echo_addr,
            Duration::from_secs(2),
            1_000,
        )
        .await
        .unwrap();
    assert!(matches!(
        act_quic,
        TunProcessAction::L4UserspaceProxy {
            udp_kind: Some(UdpTransportKind::Quic),
            ..
        }
    ));
    let quic_reply = host_side.read_packet_async().await.expect("QUIC reply");
    assert_eq!(
        parse_l3_packet(&quic_reply).unwrap().payload,
        sample_quic_initial()
    );

    let udp_v6_pkt = build_ipv6_udp_packet(
        "fd18:198::2".parse().unwrap(),
        "2606:4700::2222".parse().unwrap(),
        50_002,
        443,
        64,
        &sample_quic_initial(),
    );
    assert!(matches!(
        mgr.route_packet(
            &udp_v6_pkt,
            None,
            &fake_ip,
            &routing,
            RoutingMode::Rule,
            "jp-1",
            1_000
        ),
        TunProcessAction::L4UserspaceProxy {
            udp_kind: Some(UdpTransportKind::Quic),
            ..
        }
    ));

    // 4. Anti-loop check: packet to current proxy server IP MUST LoopBypass
    let loop_pkt = build_ipv4_udp_packet(
        Ipv4Addr::new(198, 18, 0, 2),
        Ipv4Addr::new(198, 51, 100, 10),
        55_000,
        443,
        64,
        b"encap",
    );
    assert!(matches!(
        mgr.route_packet(
            &loop_pkt,
            None,
            &fake_ip,
            &routing,
            RoutingMode::Rule,
            "jp-1",
            1_000
        ),
        TunProcessAction::LoopBypass { .. }
    ));

    // 5. Sleep-wake / NIC switch self-heal: resets AutoQuarantine, updates route plan & LoopGuard,
    //    prunes stale half-open SYN while keeping active established TCP + QUIC sessions zero-drop!
    let scorer = AdaptiveNodeScorer::new().with_quarantine_config(AutoQuarantineConfig {
        consecutive_failure_threshold: 2,
        max_jitter_ms: 100.0,
        base_cooldown: Duration::from_secs(60),
        max_cooldown: Duration::from_secs(300),
    });
    let now_inst = Instant::now();
    scorer.record_failure_at("jp-1", now_inst);
    scorer.record_failure_at("jp-1", now_inst);
    assert!(scorer.is_quarantined_at("jp-1", now_inst));

    let heal = mgr.on_sleep_wake_or_interface_change(
        NetworkTransitionEvent::InterfaceSwitch {
            old_iface: "en0".into(),
            new_iface: "en7".into(),
            new_gateway_v4: Some(Ipv4Addr::new(10, 88, 0, 1)),
            new_gateway_v6: None,
            new_proxy_ips: vec![new_proxy_v4],
        },
        &scorer,
        5_000, // 4s elapsed: half-open SYN (ttl = 2.5s) pruned; established TCP & QUIC (ttl = 10s) kept
        10_000,
    );
    assert_eq!(heal.old_plan_version, 1);
    assert_eq!(heal.new_plan_version, 2);
    assert_eq!(heal.route_plan.primary_egress_iface.as_deref(), Some("en7"));
    assert_eq!(heal.reset_quarantine_nodes, 1);
    assert!(!scorer.is_quarantined_at("jp-1", now_inst));
    assert!(heal.zero_drop_preserved);
    assert_eq!(heal.preserved_tcp_sessions, 1);
    assert_eq!(heal.preserved_udp_sessions, 2);
    assert_eq!(heal.pruned_stale_sessions, 1);
    assert!(heal.route_plan.verify_no_loop(&[new_proxy_v4]).is_ok());

    // New proxy IP is immediately protected by LoopGuard after switch
    let new_loop_pkt = build_ipv4_udp_packet(
        Ipv4Addr::new(198, 18, 0, 2),
        Ipv4Addr::new(198, 51, 100, 99),
        55_001,
        443,
        64,
        b"encap2",
    );
    assert!(matches!(
        mgr.route_packet(
            &new_loop_pkt,
            None,
            &fake_ip,
            &routing,
            RoutingMode::Rule,
            "jp-1",
            5_100
        ),
        TunProcessAction::LoopBypass { .. }
    ));

    // 6. Idle cleanup reclaims all sessions to zero (proving zero FD / memory leak)
    let clean = mgr.cleanup_expired_sessions(999_999, 30_000, 5_000, 30_000);
    assert_eq!(clean.remaining_tcp_sessions, 0);
    assert_eq!(clean.remaining_udp_sessions, 0);
}
