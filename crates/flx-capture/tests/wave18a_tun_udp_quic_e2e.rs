//! Wave 18A-Core zero-mock E2E tests for transparent TUN IPv4/IPv6 UDP/QUIC forwarding,
//! non-HTTP/Java/CLI TCP routing through `RoutingEngine`, anti-loop guard, and `MixedFallback`.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use flx_capture::{
    CaptureMode, DEFAULT_TUN_BYPASS_FWMARK, IpProtocol, KillSwitch, L3FastPathRouter, TunBackend,
    TunConfig, TunDevice, TunLoopGuard, TunOpenOutcome, TunPacketProcessor, TunProcessAction,
    TunTransparentEngine, UdpTransportKind, VirtualTunDevice, build_ipv4_udp_packet,
    build_ipv6_udp_packet, inspect_quic_long_header, parse_l3_packet,
    probe_tun_capability_with_inputs, rfc1071_checksum, transport_checksum,
    verify_ipv4_header_checksum,
};
use flx_core::{FakeIpPool, RouteRule, RoutingEngine, RoutingMode, RuleExpr};
use tokio::net::UdpSocket;

fn build_quic_initial_payload(version: u32, first_byte: u8, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(32 + body.len());
    out.push(first_byte);
    out.extend_from_slice(&version.to_be_bytes());
    out.push(8); // DCID len
    out.extend_from_slice(&[0x11; 8]);
    out.push(4); // SCID len
    out.extend_from_slice(&[0x22; 4]);
    out.extend_from_slice(body);
    out
}

fn build_ipv4_tcp_raw(
    src: Ipv4Addr,
    dst: Ipv4Addr,
    src_port: u16,
    dst_port: u16,
    ttl: u8,
    payload: &[u8],
) -> Vec<u8> {
    let total_len = (20 + 20 + payload.len()) as u16;
    let mut pkt = vec![0u8; 20];
    pkt[0] = 0x45;
    pkt[2..4].copy_from_slice(&total_len.to_be_bytes());
    pkt[8] = ttl;
    pkt[9] = 6;
    pkt[12..16].copy_from_slice(&src.octets());
    pkt[16..20].copy_from_slice(&dst.octets());
    let ip_ck = rfc1071_checksum(&pkt);
    pkt[10..12].copy_from_slice(&ip_ck.to_be_bytes());

    let mut tcp = vec![0u8; 20];
    tcp[0..2].copy_from_slice(&src_port.to_be_bytes());
    tcp[2..4].copy_from_slice(&dst_port.to_be_bytes());
    tcp[12] = 0x50;
    tcp[13] = 0x02;
    tcp.extend_from_slice(payload);
    let tck = transport_checksum(IpAddr::V4(src), IpAddr::V4(dst), 6, &tcp);
    tcp[16..18].copy_from_slice(&tck.to_be_bytes());
    pkt.extend_from_slice(&tcp);
    pkt
}

#[tokio::test]
async fn tun_transparent_ipv4_ipv6_udp_quic_and_non_http_tcp_zero_mock_e2e() {
    // 1. Privileged capability activates `TunActive`; unprivileged degrades gracefully to `MixedFallback`
    let cfg = TunConfig::default();
    let ks = KillSwitch::new(true, true);
    let proc = TunPacketProcessor::new(L3FastPathRouter::new(ks.clone()), ks.clone());

    let unpriv_cap = probe_tun_capability_with_inputs("macos", TunBackend::MacOsUtun, false, true);
    let (unpriv_engine, unpriv_outcome) = TunTransparentEngine::activate_with_capability(
        &cfg,
        unpriv_cap,
        proc.clone(),
        TunLoopGuard::default(),
    );
    assert_eq!(unpriv_engine.effective_mode, CaptureMode::MixedFallback);
    assert!(matches!(
        unpriv_outcome,
        TunOpenOutcome::Fallback {
            fallback_mode: CaptureMode::MixedFallback,
            ..
        }
    ));

    let priv_cap = probe_tun_capability_with_inputs("linux", TunBackend::LinuxTun, true, true);
    let mut loop_guard = TunLoopGuard::default();
    let protected_proxy_ip: IpAddr = "203.0.113.99".parse().unwrap();
    loop_guard.protect_ip(protected_proxy_ip);
    loop_guard.protect_endpoint("198.51.100.77:8443".parse().unwrap());

    let (mut engine, priv_outcome) =
        TunTransparentEngine::activate_with_capability(&cfg, priv_cap, proc, loop_guard);
    assert_eq!(engine.effective_mode, CaptureMode::TunActive);
    assert!(matches!(
        priv_outcome,
        TunOpenOutcome::ReadyForNativeTun { .. }
    ));

    // 2. RoutingEngine rules covering Fake-IP QUIC, IPv6 QUIC, and non-HTTP/Java/CLI raw TCP (PostgreSQL :5432)
    let mut fake_pool = FakeIpPool::default();
    let fake_quic_ip = fake_pool.allocate("quic.global.example");
    let fake_pg_ip = fake_pool.allocate("db.internal.example");
    let routing = RoutingEngine::compile(
        &[
            RouteRule {
                id: "quic-proxy".into(),
                expr: RuleExpr::DomainSuffix("global.example".into()),
                outbound: "proxy-us".into(),
            },
            RouteRule {
                id: "pg-java-cli".into(),
                expr: RuleExpr::ApiEndpoint {
                    host: "db.internal.example".into(),
                    port: Some(5432),
                    path_prefix: None,
                },
                outbound: "proxy-jp".into(),
            },
            RouteRule {
                id: "v6-quic-rule".into(),
                expr: RuleExpr::IpCidr("2606:4700::/32".into()),
                outbound: "proxy-sg".into(),
            },
        ],
        "direct",
    );

    // 3. Real IPv4 UDP echo server + VirtualTunDevice zero-mock QUIC v1 roundtrip!
    let udp_v4 = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let udp_v4_addr = udp_v4.local_addr().unwrap();
    let echo_v4 = tokio::spawn(async move {
        let mut buf = [0u8; 2048];
        if let Ok((n, peer)) = udp_v4.recv_from(&mut buf).await {
            let mut reply = b"ECHO4:".to_vec();
            reply.extend_from_slice(&buf[..n]);
            let _ = udp_v4.send_to(&reply, peer).await;
        }
    });

    let (mut tun_client, mut tun_core) = VirtualTunDevice::pair(cfg.clone(), 16);
    let quic_v1 = build_quic_initial_payload(0x0000_0001, 0xC0, b"hello-quic-v1");
    let quic_info = inspect_quic_long_header(&quic_v1).unwrap();
    assert_eq!(quic_info.version, 0x0000_0001);
    assert!(quic_info.is_initial);

    let req_v4_pkt = build_ipv4_udp_packet(
        Ipv4Addr::new(198, 18, 0, 1),
        fake_quic_ip,
        51234,
        443,
        64,
        &quic_v1,
    );
    assert!(verify_ipv4_header_checksum(&req_v4_pkt[..20]));
    tun_client.write_packet(&req_v4_pkt).unwrap();

    let act_v4 = engine
        .forward_one_udp_roundtrip(
            &mut tun_core,
            &fake_pool,
            &routing,
            RoutingMode::Rule,
            "proxy-us",
            udp_v4_addr,
            Duration::from_secs(2),
            1_000,
        )
        .await
        .unwrap();
    match act_v4 {
        TunProcessAction::L4UserspaceProxy {
            outbound,
            resolved_domain,
            proto,
            udp_kind,
            ..
        } => {
            assert_eq!(outbound, "proxy-us");
            assert_eq!(resolved_domain.as_deref(), Some("quic.global.example"));
            assert_eq!(proto, IpProtocol::Udp);
            assert_eq!(udp_kind, Some(UdpTransportKind::Quic));
        }
        other => panic!("expected L4UserspaceProxy for IPv4 QUIC, got {other:?}"),
    }
    let reply_v4_raw = tun_client.read_packet_async().await.unwrap();
    assert!(verify_ipv4_header_checksum(&reply_v4_raw[..20]));
    let reply_v4 = parse_l3_packet(&reply_v4_raw).unwrap();
    assert_eq!(reply_v4.src_ip, IpAddr::V4(fake_quic_ip));
    assert_eq!(reply_v4.dst_port, Some(51234));
    assert!(reply_v4.payload.starts_with(b"ECHO4:"));
    assert_eq!(engine.udp_sessions.len(), 1);
    echo_v4.await.unwrap();

    // 4. Real IPv6 UDP echo server + QUIC v2 (`0x6b3343cf`) transparent routing!
    if let Ok(udp_v6) = UdpSocket::bind("[::1]:0").await {
        let udp_v6_addr = udp_v6.local_addr().unwrap();
        let echo_v6 = tokio::spawn(async move {
            let mut buf = [0u8; 2048];
            if let Ok((n, peer)) = udp_v6.recv_from(&mut buf).await {
                let mut reply = b"ECHO6:".to_vec();
                reply.extend_from_slice(&buf[..n]);
                let _ = udp_v6.send_to(&reply, peer).await;
            }
        });
        let quic_v2 = build_quic_initial_payload(0x6b33_43cf, 0xD0, b"hello-quic-v2");
        let v2_info = inspect_quic_long_header(&quic_v2).unwrap();
        assert_eq!(v2_info.version, 0x6b33_43cf);
        assert!(v2_info.is_initial);

        let v6_src = Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 10);
        let v6_dst = Ipv6Addr::new(0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1111);
        let req_v6 = build_ipv6_udp_packet(v6_src, v6_dst, 54321, 443, 64, &quic_v2);
        tun_client.write_packet(&req_v6).unwrap();

        let act_v6 = engine
            .forward_one_udp_roundtrip(
                &mut tun_core,
                &fake_pool,
                &routing,
                RoutingMode::Rule,
                "proxy-us",
                udp_v6_addr,
                Duration::from_secs(2),
                2_000,
            )
            .await
            .unwrap();
        assert!(matches!(
            act_v6,
            TunProcessAction::L4UserspaceProxy {
                ref outbound,
                proto: IpProtocol::Udp,
                udp_kind: Some(UdpTransportKind::Quic),
                ..
            } if outbound == "proxy-sg"
        ));
        let reply_v6_raw = tun_client.read_packet_async().await.unwrap();
        let reply_v6 = parse_l3_packet(&reply_v6_raw).unwrap();
        assert_eq!(reply_v6.version, 6);
        assert!(reply_v6.payload.starts_with(b"ECHO6:"));
        echo_v6.await.unwrap();
    }

    // 5. Non-HTTP/Java/CLI raw TCP traffic (PostgreSQL :5432) routes through RoutingEngine
    let pg_pkt = build_ipv4_tcp_raw(
        Ipv4Addr::new(198, 18, 0, 1),
        fake_pg_ip,
        49000,
        5432,
        64,
        b"\x00\x00\x00\x08\x04\xd2\x16\x2f",
    );
    let pg_act = engine.route_packet(
        &pg_pkt,
        None,
        &fake_pool,
        &routing,
        RoutingMode::Rule,
        "proxy-us",
        3_000,
    );
    assert!(matches!(
        pg_act,
        TunProcessAction::L4UserspaceProxy {
            ref outbound,
            dst_port: 5432,
            proto: IpProtocol::Tcp,
            ..
        } if outbound == "proxy-jp"
    ));

    // 6. Anti-loop guards: protected IP, protected endpoint, fwmark, TTL<=1, loopback MUST LoopBypass!
    let protected_pkt = build_ipv4_udp_packet(
        Ipv4Addr::new(198, 18, 0, 1),
        Ipv4Addr::new(203, 0, 113, 99),
        50000,
        443,
        64,
        b"proxy-egress",
    );
    assert!(matches!(
        engine.route_packet(
            &protected_pkt,
            None,
            &fake_pool,
            &routing,
            RoutingMode::Global,
            "proxy-us",
            4_000
        ),
        TunProcessAction::LoopBypass { ref reason, .. } if reason == "protected_outbound_ip"
    ));
    let ep_pkt = build_ipv4_tcp_raw(
        Ipv4Addr::new(198, 18, 0, 1),
        Ipv4Addr::new(198, 51, 100, 77),
        50001,
        8443,
        64,
        b"ep",
    );
    assert!(matches!(
        engine.route_packet(
            &ep_pkt,
            None,
            &fake_pool,
            &routing,
            RoutingMode::Global,
            "proxy-us",
            4_100
        ),
        TunProcessAction::LoopBypass { ref reason, .. } if reason == "protected_outbound_endpoint"
    ));
    assert!(matches!(
        engine.route_packet(
            &pg_pkt,
            Some(DEFAULT_TUN_BYPASS_FWMARK),
            &fake_pool,
            &routing,
            RoutingMode::Global,
            "proxy-us",
            4_200
        ),
        TunProcessAction::LoopBypass { ref reason, .. } if reason == "fwmark_bypass"
    ));
    let low_ttl = build_ipv4_udp_packet(
        Ipv4Addr::new(198, 18, 0, 1),
        fake_quic_ip,
        50002,
        443,
        1,
        b"loop",
    );
    assert!(matches!(
        engine.route_packet(
            &low_ttl,
            None,
            &fake_pool,
            &routing,
            RoutingMode::Global,
            "proxy-us",
            4_300
        ),
        TunProcessAction::LoopBypass { ref reason, .. } if reason == "ttl_loop_guard"
    ));
    let loop_pkt = build_ipv4_udp_packet(
        Ipv4Addr::new(198, 18, 0, 1),
        Ipv4Addr::LOCALHOST,
        50003,
        7890,
        64,
        b"local",
    );
    assert!(matches!(
        engine.route_packet(
            &loop_pkt,
            None,
            &fake_pool,
            &routing,
            RoutingMode::Global,
            "proxy-us",
            4_400
        ),
        TunProcessAction::LoopBypass { ref reason, .. } if reason == "loopback_anti_loop"
    ));

    // 7. Negative controls: truncated QUIC headers never panic (L-007)
    assert!(inspect_quic_long_header(&[]).is_none());
    assert!(inspect_quic_long_header(&[0xC0, 0x00, 0x00, 0x00, 0x01, 0xFF]).is_none());
    assert!(
        engine
            .udp_sessions
            .get(
                SocketAddr::new(IpAddr::V4(Ipv4Addr::new(198, 18, 0, 1)), 51234),
                SocketAddr::new(IpAddr::V4(fake_quic_ip), 443),
            )
            .is_some()
    );
}
