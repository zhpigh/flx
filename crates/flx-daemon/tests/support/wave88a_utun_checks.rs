//! Wave 88A `utun` full-protocol anti-loop matrix & `VirtualTunDevice` dataplane verification.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::time::Duration;

use flx_capture::{
    CaptureMode, KillSwitch, L3FastPathRouter, NetworkTransitionEvent, TunBackend,
    TunCapabilityReport, TunConfig, TunDevice, TunLoopGuard, TunPacketProcessor, TunProcessAction,
    TunRoutePlannerInput, TunSelfHealReport, TunSessionManager, TunTransparentEngine,
    UdpTransportKind, VirtualTunDevice, build_ipv4_tcp_packet, build_ipv4_udp_packet,
};
use flx_core::{
    FakeIpPool, RoutingEngine, RoutingMode, UtunFlowMeta, UtunLoopBypassReason, UtunLoopDecision,
    UtunProtocol,
};
use flx_daemon::DaemonHandle;
use tokio::net::UdpSocket;

use crate::support::spawn_real_echo_server;

pub fn assert_full_protocol_anti_loop_matrix(
    h: &DaemonHandle,
    sock_path: &Path,
    mixed_addr: SocketAddr,
) {
    let src: SocketAddr = "198.18.0.10:51234".parse().unwrap();
    let pub_dst: SocketAddr = "93.184.216.34:443".parse().unwrap();
    let uds_flow = UtunFlowMeta::uds(sock_path.to_str().unwrap());
    assert_eq!(
        h.runtime.utun.classify_flow(&uds_flow).bypass_reason(),
        Some(UtunLoopBypassReason::UdsControlPlane)
    );
    let cases = [
        ("127.0.0.1:443", UtunLoopBypassReason::Loopback),
        ("[::1]:443", UtunLoopBypassReason::Loopback),
        ("[::ffff:127.0.0.1]:443", UtunLoopBypassReason::Loopback),
        ("10.0.0.5:443", UtunLoopBypassReason::PrivateLan),
        ("172.16.0.9:443", UtunLoopBypassReason::PrivateLan),
        ("192.168.1.1:443", UtunLoopBypassReason::PrivateLan),
        ("[fd00::1]:443", UtunLoopBypassReason::PrivateLan),
        ("169.254.1.2:443", UtunLoopBypassReason::LinkLocal),
        ("[fe80::1]:443", UtunLoopBypassReason::LinkLocal),
        ("100.64.0.2:443", UtunLoopBypassReason::CgnatMesh),
        ("198.51.100.88:443", UtunLoopBypassReason::UpstreamNodeIp),
        ("1.1.1.1:443", UtunLoopBypassReason::DohDotResolver),
        ("1.1.1.1:853", UtunLoopBypassReason::DohDotResolver),
        ("8.8.8.8:443", UtunLoopBypassReason::DohDotResolver),
        ("9.9.9.9:443", UtunLoopBypassReason::DohDotResolver),
        ("223.5.5.5:53", UtunLoopBypassReason::DohDotResolver),
    ];
    for proto in [UtunProtocol::Tcp, UtunProtocol::Udp, UtunProtocol::Quic] {
        let base = UtunFlowMeta::ip_flow(proto, src, pub_dst);
        assert_eq!(
            h.runtime.utun.classify_flow(&base),
            UtunLoopDecision::Capture { protocol: proto }
        );
        assert_eq!(
            h.runtime
                .utun
                .classify_flow(&base.with_fwmark(1))
                .bypass_reason(),
            Some(UtunLoopBypassReason::FwmarkBypass)
        );
        assert_eq!(
            h.runtime
                .utun
                .classify_flow(&base.with_ttl(1))
                .bypass_reason(),
            Some(UtunLoopBypassReason::TtlLoopGuard)
        );
        let local_flow = UtunFlowMeta::ip_flow(proto, src, mixed_addr);
        assert_eq!(
            h.runtime.utun.classify_flow(&local_flow).bypass_reason(),
            Some(UtunLoopBypassReason::LocalOutboundProxy)
        );
        for (dst, want) in cases {
            let flow = UtunFlowMeta::ip_flow(proto, src, dst.parse().unwrap());
            assert_eq!(
                h.runtime.utun.classify_flow(&flow).bypass_reason(),
                Some(want),
                "{proto:?} {dst}"
            );
        }
    }
}

pub async fn run_virtual_utun_dataplane_and_switch(
    h: &DaemonHandle,
    proxy_ip: Ipv4Addr,
) -> TunSelfHealReport {
    let (mut app_tun, mut kernel_tun) = VirtualTunDevice::pair(TunConfig::default(), 64);
    let cap = TunCapabilityReport {
        platform: "macos".into(),
        backend: TunBackend::MacOsUtun,
        effective_mode: CaptureMode::TunActive,
        privileged: true,
        device_available: true,
        reason: "isolated virtual utun".into(),
    };
    let ks = KillSwitch::new(false, true);
    let (engine, _) = TunTransparentEngine::activate_with_capability(
        &TunConfig::default(),
        cap,
        TunPacketProcessor::new(L3FastPathRouter::new(ks.clone()), ks),
        TunLoopGuard::default(),
    );
    let mut sess = TunSessionManager::new(
        engine,
        TunRoutePlannerInput {
            proxy_server_ips: vec![IpAddr::V4(proxy_ip)],
            control_plane_ips: h.runtime.utun.policy_snapshot().doh_dot_resolver_ips,
            ..TunRoutePlannerInput::default()
        },
    );
    let fake_pool = FakeIpPool::default();
    let routing = RoutingEngine::compile(&[], "jp-utun-exit");
    let (echo_tcp_addr, _, echo_task) = spawn_real_echo_server().await;
    let udp_echo = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let udp_echo_addr = udp_echo.local_addr().unwrap();
    let udp_task = tokio::spawn(async move {
        let mut buf = [0u8; 2048];
        if let Ok((n, peer)) = udp_echo.recv_from(&mut buf).await {
            let _ = udp_echo.send_to(&buf[..n], peer).await;
        }
    });

    let quic_payload = sample_quic_v1_initial_payload();
    let src_ip = Ipv4Addr::new(198, 18, 0, 2);
    for bypass_ip in [proxy_ip, Ipv4Addr::new(1, 1, 1, 1)] {
        let pkt = build_ipv4_udp_packet(src_ip, bypass_ip, 50001, 443, 64, &quic_payload);
        let act = sess.route_packet(
            &pkt,
            None,
            &fake_pool,
            &routing,
            RoutingMode::Global,
            "jp-utun-exit",
            1000,
        );
        assert!(matches!(act, TunProcessAction::LoopBypass { .. }));
    }

    let pub_ip = Ipv4Addr::new(93, 184, 216, 34);
    let tcp_pkt = build_ipv4_tcp_packet(src_ip, pub_ip, 50010, 443, 10, 1, 0x18, b"utun-tcp");
    app_tun.write_packet(&tcp_pkt).unwrap();
    let tcp_act = sess
        .forward_one_tcp_roundtrip(
            &mut kernel_tun,
            &fake_pool,
            &routing,
            RoutingMode::Global,
            "jp-utun-exit",
            echo_tcp_addr,
            Duration::from_secs(2),
            1000,
        )
        .await
        .unwrap();
    assert!(matches!(tcp_act, TunProcessAction::L4UserspaceProxy { .. }));
    assert!(app_tun.try_read_packet().unwrap().is_some());

    let quic_pkt = build_ipv4_udp_packet(src_ip, pub_ip, 50011, 443, 64, &quic_payload);
    app_tun.write_packet(&quic_pkt).unwrap();
    let quic_act = sess
        .engine
        .forward_one_udp_roundtrip(
            &mut kernel_tun,
            &fake_pool,
            &routing,
            RoutingMode::Global,
            "jp-utun-exit",
            udp_echo_addr,
            Duration::from_secs(2),
            1000,
        )
        .await
        .unwrap();
    assert!(matches!(
        quic_act,
        TunProcessAction::L4UserspaceProxy { .. }
    ));
    let quic_sess = sess
        .engine
        .udp_sessions
        .get(
            "198.18.0.2:50011".parse().unwrap(),
            "93.184.216.34:443".parse().unwrap(),
        )
        .unwrap();
    assert_eq!(quic_sess.transport_kind, UdpTransportKind::Quic);
    assert_eq!(quic_sess.quic_version, Some(0x0000_0001));
    assert!(app_tun.try_read_packet().unwrap().is_some());

    let report = h.runtime.utun.sync_session_manager(
        &mut sess,
        NetworkTransitionEvent::InterfaceSwitch {
            old_iface: "en0".into(),
            new_iface: "pdp_ip0".into(),
            new_gateway_v4: Some(Ipv4Addr::new(10, 88, 0, 1)),
            new_gateway_v6: None,
            new_proxy_ips: vec![IpAddr::V4(proxy_ip)],
        },
        &h.runtime.adaptive_scorer,
        1500,
        30_000,
    );
    echo_task.abort();
    udp_task.abort();
    report
}

fn sample_quic_v1_initial_payload() -> Vec<u8> {
    let mut p = vec![0xC0, 0x00, 0x00, 0x00, 0x01, 0x08];
    p.extend_from_slice(&[0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88]);
    p.push(0x04);
    p.extend_from_slice(&[0xAA, 0xBB, 0xCC, 0xDD]);
    p.extend_from_slice(b"quic-w88a-payload");
    p
}
