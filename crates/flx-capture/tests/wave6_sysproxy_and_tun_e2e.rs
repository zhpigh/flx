use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;

use flx_capture::{
    CaptureMode, InMemorySysProxyDriver, IpProtocol, KillSwitch, L3FastPathRouter, L3TunnelKind,
    OsPlatform, ProxyEndpoint, ProxySnapshot, ProxySnapshotFile, SysProxyManager, TunBackend,
    TunConfig, TunOpenOutcome, TunPacketError, TunPacketProcessor, TunProcessAction,
    enable_commands_for_platform, open_tun_or_fallback, parse_l3_packet,
    parse_linux_gsettings_proxy, parse_linux_proc_status_net_admin, parse_macos_bypass_output,
    parse_macos_network_services, parse_macos_proxy_output, parse_windows_reg_proxy,
    probe_tun_capability, probe_tun_capability_with_inputs, restore_commands_for_platform,
    rfc1071_checksum, transport_checksum, verify_ipv4_header_checksum,
};
#[cfg(target_os = "macos")]
use flx_capture::{OsSysProxyDriver, SysProxyDriver};
use flx_core::{FakeIpPool, RouteRule, RoutingEngine, RoutingMode, RuleExpr};

fn build_ipv4_tcp_packet(
    src: [u8; 4],
    dst: [u8; 4],
    src_port: u16,
    dst_port: u16,
    ihl_words: u8,
    seq: u32,
    payload: &[u8],
) -> Vec<u8> {
    let ihl_bytes = (ihl_words as usize) * 4;
    let total_len = (ihl_bytes + 20 + payload.len()) as u16;
    let mut pkt = vec![0u8; ihl_bytes];
    pkt[0] = (4 << 4) | (ihl_words & 0x0f);
    pkt[2..4].copy_from_slice(&total_len.to_be_bytes());
    pkt[8] = 64;
    pkt[9] = 6; // TCP
    pkt[12..16].copy_from_slice(&src);
    pkt[16..20].copy_from_slice(&dst);
    let cksum = rfc1071_checksum(&pkt[..ihl_bytes]);
    pkt[10..12].copy_from_slice(&cksum.to_be_bytes());

    let mut tcp = Vec::with_capacity(20 + payload.len());
    tcp.extend_from_slice(&src_port.to_be_bytes());
    tcp.extend_from_slice(&dst_port.to_be_bytes());
    tcp.extend_from_slice(&seq.to_be_bytes());
    tcp.extend_from_slice(&0u32.to_be_bytes());
    tcp.push(0x50); // data offset 20B
    tcp.push(0x02); // SYN
    tcp.extend_from_slice(&65535u16.to_be_bytes());
    tcp.extend_from_slice(&[0x00, 0x00, 0x00, 0x00]);
    tcp.extend_from_slice(payload);
    let tck = transport_checksum(
        IpAddr::V4(Ipv4Addr::from(src)),
        IpAddr::V4(Ipv4Addr::from(dst)),
        6,
        &tcp,
    );
    tcp[16..18].copy_from_slice(&tck.to_be_bytes());
    pkt.extend_from_slice(&tcp);
    pkt
}

fn build_ipv6_udp_packet(
    src: Ipv6Addr,
    dst: Ipv6Addr,
    src_port: u16,
    dst_port: u16,
    payload: &[u8],
) -> Vec<u8> {
    let udp_len = (8 + payload.len()) as u16;
    let mut pkt = Vec::with_capacity(40 + udp_len as usize);
    pkt.extend_from_slice(&[0x60, 0x00, 0x00, 0x00]);
    pkt.extend_from_slice(&udp_len.to_be_bytes());
    pkt.push(17); // UDP
    pkt.push(64);
    pkt.extend_from_slice(&src.octets());
    pkt.extend_from_slice(&dst.octets());
    pkt.extend_from_slice(&src_port.to_be_bytes());
    pkt.extend_from_slice(&dst_port.to_be_bytes());
    pkt.extend_from_slice(&udp_len.to_be_bytes());
    pkt.extend_from_slice(&[0x00, 0x00]);
    pkt.extend_from_slice(payload);
    pkt
}

#[cfg(target_os = "macos")]
#[test]
fn macos_real_readonly_sysproxy_probe_never_mutates_host() {
    let drv = OsSysProxyDriver::default();
    assert!(!drv.is_live());
    let probe = drv
        .probe_live()
        .expect("macOS networksetup read-only probe should succeed");
    assert_eq!(probe.platform, "macos_networksetup");
    assert!(!probe.detected_services.is_empty());
    assert!(!probe.service_name.is_empty());
    assert!(probe.snapshot.captured_at_ms > 0);
    // Calling read_current() through SysProxyDriver trait also succeeds read-only
    let snap = drv.read_current().unwrap();
    assert!(snap.captured_at_ms > 0);
}

#[test]
fn sysproxy_crash_safe_snapshot_file_and_cross_platform_cmd_parsers() {
    // 1. Crash-safe atomic 0600 snapshot persistence + post-crash recovery
    let tmp = std::env::temp_dir().join(format!("flx-wave6-sysproxy-{}.json", std::process::id()));
    let snap_file = ProxySnapshotFile::new(&tmp);
    let original = ProxySnapshot {
        http: Some(ProxyEndpoint {
            host: "10.0.0.5".into(),
            port: 8080,
            bypass: vec!["localhost".into(), "*.corp.internal".into()],
        }),
        https: None,
        socks: None,
        captured_at_ms: 1234,
    };
    let drv = Arc::new(InMemorySysProxyDriver::new(original.clone()));
    {
        let mut mgr = SysProxyManager::with_snapshot_file(
            drv.clone(),
            true,
            snap_file.clone(),
            Some("Wi-Fi".into()),
        );
        let desired = ProxyEndpoint {
            host: "127.0.0.1".into(),
            port: 7890,
            bypass: vec!["127.0.0.1".into(), "localhost".into()],
        };
        assert!(mgr.enable_and_snapshot(desired.clone()).unwrap());
        let persisted = snap_file.load().unwrap().expect("snapshot file written");
        assert!(persisted.active);
        assert_eq!(persisted.original_snapshot, original);
        assert_eq!(persisted.applied_endpoint, Some(desired));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&tmp).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        // Simulate hard crash (forget mgr without running Drop)
        std::mem::forget(mgr);
    }
    assert!(snap_file.load().unwrap().is_some());
    assert!(SysProxyManager::restore_from_snapshot_file(drv.as_ref(), &snap_file).unwrap());
    assert_eq!(drv.current_snapshot(), original);
    assert!(snap_file.load().unwrap().is_none());

    // 2. macOS / Linux / Windows command generators & output parsers
    let ep = ProxyEndpoint {
        host: "127.0.0.1".into(),
        port: 7890,
        bypass: vec!["localhost".into(), "127.0.0.1".into()],
    };
    for plat in [OsPlatform::MacOs, OsPlatform::Linux, OsPlatform::Windows] {
        assert!(!enable_commands_for_platform(plat, "Wi-Fi", &ep).is_empty());
        assert!(!restore_commands_for_platform(plat, "Wi-Fi", &original).is_empty());
        assert!(
            !restore_commands_for_platform(plat, "Wi-Fi", &ProxySnapshot::default()).is_empty()
        );
    }

    let svcs = parse_macos_network_services(
        "An asterisk (*) denotes that a network service is disabled.\n*Bluetooth PAN\nWi-Fi\nThunderbolt Bridge\n",
    );
    assert_eq!(svcs, vec!["Wi-Fi", "Thunderbolt Bridge"]);
    let bypass = parse_macos_bypass_output("*.local\n169.254/16\n");
    assert_eq!(bypass, vec!["*.local", "169.254/16"]);
    assert!(parse_macos_bypass_output("There aren't any bypass domains set on Wi-Fi.").is_empty());
    let mac_ep = parse_macos_proxy_output(
        "Enabled: Yes\nServer: 127.0.0.1\nPort: 7890\nAuthenticated Proxy Enabled: 0\n",
        &bypass,
    )
    .unwrap();
    assert_eq!(mac_ep.host, "127.0.0.1");
    assert_eq!(mac_ep.port, 7890);

    let linux_snap = parse_linux_gsettings_proxy(
        "'manual'",
        "'127.0.0.1'",
        "7890",
        "'127.0.0.1'",
        "7890",
        "'127.0.0.1'",
        "7891",
        "['localhost', '127.0.0.0/8']",
    );
    assert_eq!(linux_snap.http.as_ref().unwrap().port, 7890);
    assert_eq!(linux_snap.socks.as_ref().unwrap().port, 7891);

    let win_snap = parse_windows_reg_proxy(
        "    ProxyEnable    REG_DWORD    0x1\n    ProxyServer    REG_SZ    127.0.0.1:7890\n    ProxyOverride    REG_SZ    localhost;<local>\n",
    );
    assert_eq!(win_snap.http.as_ref().unwrap().port, 7890);
    assert_eq!(
        win_snap.http.as_ref().unwrap().bypass,
        vec!["localhost", "<local>"]
    );
}

#[test]
fn tun_l3_packet_unpack_fakeip_fastpath_reject_rst_icmp_and_malformed_negative_controls() {
    // 1. IPv4 with IHL=6 (24-byte header with options) + TCP + Fake-IP reverse lookup
    let mut fake_pool = FakeIpPool::default();
    let fake_ip = fake_pool.allocate("api.example.org");
    let pkt_v4 = build_ipv4_tcp_packet(
        [198, 18, 0, 1],
        fake_ip.octets(),
        54321,
        443,
        6, // IHL=6 (24 bytes with 4B IP options)
        1000,
        b"hello-tun",
    );
    assert!(verify_ipv4_header_checksum(&pkt_v4[..24]));
    let parsed_v4 = parse_l3_packet(&pkt_v4).unwrap();
    assert_eq!(parsed_v4.version, 4);
    assert_eq!(parsed_v4.header_len, 24);
    assert_eq!(parsed_v4.proto, IpProtocol::Tcp);
    assert_eq!(parsed_v4.src_port, Some(54321));
    assert_eq!(parsed_v4.dst_port, Some(443));
    assert_eq!(parsed_v4.payload, b"hello-tun");

    let ks = KillSwitch::new(true, true);
    let mut l3 = L3FastPathRouter::new(ks.clone());
    l3.register_l3_endpoint(
        "198.51.100.20:51820".parse().unwrap(),
        "wg-edge".into(),
        L3TunnelKind::WireGuard,
    );
    let proc = TunPacketProcessor::new(l3, ks.clone());
    let rules = vec![
        RouteRule {
            id: "proxy-example".into(),
            expr: RuleExpr::DomainSuffix("example.org".into()),
            outbound: "proxy-hk".into(),
        },
        RouteRule {
            id: "block-ads".into(),
            expr: RuleExpr::DomainExact("ads.tracker.test".into()),
            outbound: "reject".into(),
        },
    ];
    let routing = RoutingEngine::compile(&rules, "direct");

    // Fake-IP packet resolves to `api.example.org` and matches `proxy-hk`
    match proc.process_packet(&pkt_v4, &fake_pool, &routing, RoutingMode::Rule, "proxy-hk") {
        TunProcessAction::L4UserspaceProxy {
            outbound,
            resolved_domain,
            dst_port,
            payload_len,
            ..
        } => {
            assert_eq!(outbound, "proxy-hk");
            assert_eq!(resolved_domain.as_deref(), Some("api.example.org"));
            assert_eq!(dst_port, 443);
            assert_eq!(payload_len, 9);
        }
        other => panic!("expected L4UserspaceProxy, got {other:?}"),
    }

    // 2. Mesh CGNAT 100.64.x.x hits zero-unpack L3 fast-path
    let mesh_pkt = build_ipv4_tcp_packet([100, 64, 0, 1], [100, 64, 1, 2], 4000, 8080, 5, 1, b"m");
    assert!(matches!(
        proc.process_packet(
            &mesh_pkt,
            &fake_pool,
            &routing,
            RoutingMode::Rule,
            "proxy-hk"
        ),
        TunProcessAction::L3FastPath {
            tunnel_kind: L3TunnelKind::Mesh,
            ..
        }
    ));

    // 3. Reject rule synthesizes valid TCP RST+ACK packet
    let ads_ip = fake_pool.allocate("ads.tracker.test");
    let ads_pkt = build_ipv4_tcp_packet([198, 18, 0, 1], ads_ip.octets(), 50000, 443, 5, 77, b"x");
    match proc.process_packet(
        &ads_pkt,
        &fake_pool,
        &routing,
        RoutingMode::Rule,
        "proxy-hk",
    ) {
        TunProcessAction::RejectWithPacket {
            response_packet: Some(rst_raw),
            ..
        } => {
            assert!(verify_ipv4_header_checksum(&rst_raw[..20]));
            let rst = parse_l3_packet(&rst_raw).unwrap();
            assert_eq!(rst.src_ip, IpAddr::V4(ads_ip));
            assert_eq!(rst.dst_ip, IpAddr::V4(Ipv4Addr::new(198, 18, 0, 1)));
            assert_eq!(rst.src_port, Some(443));
            assert_eq!(rst.dst_port, Some(50000));
            assert_eq!(rst.tcp_flags, Some(0x14)); // RST | ACK
        }
        other => panic!("expected RejectWithPacket with TCP RST, got {other:?}"),
    }

    // 4. IPv6 UDP packet + KillSwitch armed unhealthy -> synthesizes ICMPv6 unreachable
    let v6_pkt = build_ipv6_udp_packet(
        Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1),
        Ipv6Addr::new(0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1111),
        55555,
        53,
        b"dns6",
    );
    let parsed_v6 = parse_l3_packet(&v6_pkt).unwrap();
    assert_eq!(parsed_v6.version, 6);
    assert_eq!(parsed_v6.proto, IpProtocol::Udp);
    assert_eq!(parsed_v6.payload, b"dns6");

    ks.set_tunnel_healthy(false);
    match proc.process_packet(&v6_pkt, &fake_pool, &routing, RoutingMode::Rule, "proxy-hk") {
        TunProcessAction::RejectWithPacket {
            outbound,
            response_packet: Some(icmp6_raw),
            ..
        } => {
            assert_eq!(outbound, "kill_switch");
            let icmp6 = parse_l3_packet(&icmp6_raw).unwrap();
            assert_eq!(icmp6.version, 6);
            assert_eq!(icmp6.proto, IpProtocol::IcmpV6);
        }
        other => panic!("expected KillSwitch ICMPv6 unreachable, got {other:?}"),
    }

    // 5. Negative controls: malformed/truncated/IHL<5/oversized total_len -> 0 panic, 0 OOM!
    assert_eq!(parse_l3_packet(&[]), Err(TunPacketError::Empty));
    assert_eq!(
        parse_l3_packet(&[0x75; 20]),
        Err(TunPacketError::UnsupportedVersion(7))
    );
    assert_eq!(
        parse_l3_packet(&[0x45; 10]),
        Err(TunPacketError::TruncatedIpHeader)
    );
    let mut bad_ihl = vec![0u8; 40];
    bad_ihl[0] = 0x43; // IHL = 3 (< 5)
    assert_eq!(
        parse_l3_packet(&bad_ihl),
        Err(TunPacketError::InvalidIpv4Ihl(12))
    );
    let mut huge_len = vec![0u8; 40];
    huge_len[0] = 0x45;
    huge_len[2] = 0xFF;
    huge_len[3] = 0xFF;
    assert!(matches!(
        parse_l3_packet(&huge_len),
        Err(TunPacketError::InvalidTotalLength { .. })
    ));
    let mut bad_v6 = vec![0u8; 40];
    bad_v6[0] = 0x60;
    bad_v6[4] = 0x04; // claims 1024B payload in 40B buffer
    assert!(matches!(
        parse_l3_packet(&bad_v6),
        Err(TunPacketError::InvalidTotalLength { .. })
    ));
}

#[test]
fn tun_os_capability_probe_and_deterministic_mixed_fallback() {
    let host_report = probe_tun_capability();
    assert!(!host_report.reason.is_empty());
    let outcome = open_tun_or_fallback(&TunConfig::default());
    if !host_report.privileged {
        assert_eq!(host_report.effective_mode, CaptureMode::MixedFallback);
        assert!(matches!(
            outcome,
            TunOpenOutcome::Fallback {
                fallback_mode: CaptureMode::MixedFallback,
                ..
            }
        ));
    }

    let mac_unpriv = probe_tun_capability_with_inputs("macos", TunBackend::MacOsUtun, false, true);
    assert_eq!(mac_unpriv.effective_mode, CaptureMode::MixedFallback);
    let linux_priv = probe_tun_capability_with_inputs("linux", TunBackend::LinuxTun, true, true);
    assert_eq!(linux_priv.effective_mode, CaptureMode::TunActive);
    let win_missing =
        probe_tun_capability_with_inputs("windows", TunBackend::WindowsWintun, true, false);
    assert_eq!(win_missing.effective_mode, CaptureMode::MixedFallback);

    assert!(parse_linux_proc_status_net_admin(
        "Uid:\t0\t0\t0\t0\nCapEff:\t0000000000000000\n"
    ));
    assert!(parse_linux_proc_status_net_admin(
        "Uid:\t1000\t1000\t1000\t1000\nCapEff:\t0000000000001000\n"
    ));
    assert!(!parse_linux_proc_status_net_admin(
        "Uid:\t1000\t1000\t1000\t1000\nCapEff:\t0000000000000000\n"
    ));
}
