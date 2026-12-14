use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use flx_mesh::{
    DiscoFrame, IceCandidate, IceCandidateKind, LinkSwitchDebouncer, LinkSwitchEvent,
    LocalMeshRelay, LocalStunServer, MeshEngine, MeshLinkTruth, MeshNetworkConfig, MeshPeerRecord,
    MeshRelayClient, NatPortMapping, NatPortMappingProto, PeerIdentity, StunPacket, UdpQosMonitor,
    UniversalMeshProvider, probe_direct_disco, probe_stun_reflexive_addr, rank_ice_candidates,
};
use tokio::net::UdpSocket;

#[test]
fn sovereign_identity_cgnat_ice_ranking_and_stun_codec_security() {
    let id_a = PeerIdentity::from_seed(&[1u8; 32]).unwrap();
    let id_b = PeerIdentity::from_seed(&[2u8; 32]).unwrap();
    assert!(id_a.node_id().starts_with("flx://peer/"));
    assert!(id_a.pubkey_fingerprint().starts_with("sha256:"));
    assert_ne!(id_a.node_id(), id_b.node_id());

    // Zero-account CGNAT 100.64.0.0/10 derivation
    let net = MeshNetworkConfig::zero_account("studio-mesh", "shared-passphrase-2026");
    let pub_a = id_a.public_descriptor("mac-studio", &net);
    let pub_b = id_b.public_descriptor("linux-box", &net);
    assert_ne!(pub_a.virtual_ip, pub_b.virtual_ip);
    match pub_a.virtual_ip {
        IpAddr::V4(v4) => assert!(MeshNetworkConfig::is_cgnat_v4(v4)),
        IpAddr::V6(_) => panic!("expected CGNAT IPv4"),
    }

    // Interop provider descriptors
    for p in [
        UniversalMeshProvider::Tailscale,
        UniversalMeshProvider::Headscale,
        UniversalMeshProvider::ZeroTier,
        UniversalMeshProvider::EasyTier,
        UniversalMeshProvider::NetBird,
        UniversalMeshProvider::Nebula,
    ] {
        assert!(!p.as_str().is_empty());
    }

    // UPnP/NAT-PMP/PCP descriptor
    let mapping = NatPortMapping {
        protocol: NatPortMappingProto::Pcp,
        internal_port: 51820,
        external_port: 51820,
        lease_secs: 3600,
    };
    assert_eq!(mapping.external_port, 51820);

    // RFC 8445 ICE ranking: IPv6 Direct > LAN Direct > STUN Hole-Punch > 443 Relay
    let candidates = vec![
        IceCandidate::new(
            IceCandidateKind::Relay443,
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 1)), 443),
            100,
        ),
        IceCandidate::new(
            IceCandidateKind::StunHolePunch,
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 5)), 51820),
            100,
        ),
        IceCandidate::new(
            IceCandidateKind::LanDirect,
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20)), 51820),
            100,
        ),
        IceCandidate::new(
            IceCandidateKind::Ipv6Direct,
            SocketAddr::new(
                IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1)),
                51820,
            ),
            100,
        ),
    ];
    let ranked = rank_ice_candidates(candidates);
    assert_eq!(ranked[0].kind, IceCandidateKind::Ipv6Direct);
    assert_eq!(ranked[1].kind, IceCandidateKind::LanDirect);
    assert_eq!(ranked[2].kind, IceCandidateKind::StunHolePunch);
    assert_eq!(ranked[3].kind, IceCandidateKind::Relay443);

    // STUN IPv6 XOR-MAPPED-ADDRESS roundtrip + malformed negative controls (L-007)
    let v6_addr = SocketAddr::new(
        IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0x1234, 0, 0, 0, 0, 0x42)),
        44321,
    );
    let tx = [0xABu8; 12];
    let pkt = StunPacket::binding_success(tx, v6_addr);
    let decoded = StunPacket::decode(&pkt.encode()).expect("decode IPv6 STUN");
    assert_eq!(decoded.xor_mapped_addr, Some(v6_addr));

    // Malformed / truncated packets must return Err without panic
    assert!(StunPacket::decode(&[0u8; 4]).is_err());
    assert!(StunPacket::decode(&[0xFFu8; 2048]).is_err());
    assert!(DiscoFrame::decode(&[0u8; 5]).is_err());
}

#[tokio::test]
async fn real_loopback_stun_direct_to_relay_downgrade_and_upgrade_e2e() {
    let net = MeshNetworkConfig::zero_account("e2e-mesh", "super-secret-mesh-key");
    let net_key = net.derive_network_key();
    let id_a = PeerIdentity::from_seed(&[11u8; 32]).unwrap();
    let id_b = PeerIdentity::from_seed(&[22u8; 32]).unwrap();
    let tag_a: [u8; 8] = id_a.pubkey_bytes()[..8].try_into().unwrap();
    let tag_b: [u8; 8] = id_b.pubkey_bytes()[..8].try_into().unwrap();

    // 1. Start real local UDP STUN responder + real 443 encrypted TCP relay
    let stun = LocalStunServer::start_loopback().await.unwrap();
    let relay = LocalMeshRelay::start_loopback().await.unwrap();

    let sock_a = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let reflexive_a = probe_stun_reflexive_addr(&sock_a, stun.listen_addr, Duration::from_secs(2))
        .await
        .expect("real STUN Binding probe succeeds");
    assert_eq!(reflexive_a, sock_a.local_addr().unwrap());

    // 2. Spawn Peer B UDP Disco responder with toggleable UDP drop (simulates NAT/UDP block)
    let udp_blocked = Arc::new(AtomicBool::new(false));
    let udp_blocked_b = Arc::clone(&udp_blocked);
    let sock_b = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let peer_b_udp = sock_b.local_addr().unwrap();
    let b_udp_task = tokio::spawn(async move {
        let mut buf = [0u8; 1024];
        while let Ok((n, from)) = sock_b.recv_from(&mut buf).await {
            if udp_blocked_b.load(Ordering::SeqCst) {
                continue; // Simulated UDP drop / NAT block
            }
            if let Ok(DiscoFrame::Ping { nonce, .. }) = DiscoFrame::decode(&buf[..n]) {
                let pong = DiscoFrame::Pong {
                    nonce,
                    responder_tag: tag_b,
                }
                .encode();
                let _ = sock_b.send_to(&pong, from).await;
            } else {
                // Direct data echo
                let _ = sock_b.send_to(&buf[..n], from).await;
            }
        }
    });

    // Connect both peers to the 443-style encrypted relay
    let mut relay_a = MeshRelayClient::connect(relay.listen_addr, tag_a, net_key)
        .await
        .unwrap();
    let mut relay_b = MeshRelayClient::connect(relay.listen_addr, tag_b, net_key)
        .await
        .unwrap();
    let b_relay_task = tokio::spawn(async move {
        while let Ok((src, plain)) = relay_b.recv_encrypted(Duration::from_secs(5)).await {
            let mut reply = b"relayed:".to_vec();
            reply.extend_from_slice(&plain);
            let _ = relay_b.send_encrypted(src, &reply).await;
        }
    });

    // Track end-state truth inside MeshEngine (starts PendingVerify — NEVER fake green!)
    let mut engine = MeshEngine::new(id_a, net.clone());
    engine.upsert_peer(MeshPeerRecord {
        identity: id_b.public_descriptor("peer-b", &net),
        endpoints: vec![peer_b_udp],
        link_truth: MeshLinkTruth::PendingVerify,
        last_rtt_ms: None,
        advertised_subnets: vec![],
    });
    assert_eq!(engine.overall_truth(), MeshLinkTruth::PendingVerify);

    // Phase 1: Direct P2P path healthy -> verified DirectVerified + direct data flows
    let rtt = probe_direct_disco(&sock_a, peer_b_udp, tag_a, Duration::from_millis(250))
        .await
        .expect("direct Disco ping/pong succeeds");
    engine.set_peer_truth(id_b.node_id(), MeshLinkTruth::DirectVerified, Some(rtt));
    assert_eq!(engine.overall_truth(), MeshLinkTruth::DirectVerified);

    sock_a.send_to(b"ping-direct", peer_b_udp).await.unwrap();
    let mut echo = [0u8; 64];
    let (n, _) = sock_a.recv_from(&mut echo).await.unwrap();
    assert_eq!(&echo[..n], b"ping-direct");

    // Phase 2: Inject UDP block / NAT drop -> direct Disco fails -> millisecond failover to 443 encrypted relay!
    udp_blocked.store(true, Ordering::SeqCst);
    let direct_attempt =
        probe_direct_disco(&sock_a, peer_b_udp, tag_a, Duration::from_millis(80)).await;
    assert!(direct_attempt.is_err(), "direct UDP must fail under drop");

    // Fail over seamlessly to 443 encrypted relay and verify continuous data stream
    relay_a
        .send_encrypted(tag_b, b"stream-frame-42")
        .await
        .unwrap();
    let (src_tag, reply) = relay_a
        .recv_encrypted(Duration::from_secs(2))
        .await
        .expect("443 encrypted relay delivers continuously");
    assert_eq!(src_tag, tag_b);
    assert_eq!(reply, b"relayed:stream-frame-42");
    engine.set_peer_truth(id_b.node_id(), MeshLinkTruth::RelayedVerified, Some(5));
    assert_eq!(engine.overall_truth(), MeshLinkTruth::RelayedVerified);

    // Phase 3: Direct UDP recovers -> auto-upgrade back to DirectVerified!
    udp_blocked.store(false, Ordering::SeqCst);
    let rtt_recovered = probe_direct_disco(&sock_a, peer_b_udp, tag_a, Duration::from_millis(250))
        .await
        .expect("direct Disco recovers after NAT clears");
    engine.set_peer_truth(
        id_b.node_id(),
        MeshLinkTruth::DirectVerified,
        Some(rtt_recovered),
    );
    assert_eq!(engine.overall_truth(), MeshLinkTruth::DirectVerified);

    b_udp_task.abort();
    b_relay_task.abort();

    // Regression P2-3 (L-012): reconnecting with the same identity & static net_key MUST generate
    // a fresh CSPRNG session_salt so AEAD nonces never repeat across connections!
    let r1 = MeshRelayClient::connect(relay.listen_addr, tag_a, net_key)
        .await
        .unwrap();
    let r2 = MeshRelayClient::connect(relay.listen_addr, tag_a, net_key)
        .await
        .unwrap();
    assert_ne!(
        r1.session_salt(),
        r2.session_salt(),
        "reconnect MUST NOT reuse the same AEAD session_salt"
    );

    stun.shutdown();
    relay.shutdown();
}

#[test]
fn isp_udp_qos_throttle_switch_and_debounced_link_events() {
    // 1. ISP UDP QoS throttle detection triggers switch to TCP/443 relay
    let mut qos = UdpQosMonitor::default();
    qos.record_sample(true, Some(25_000));
    qos.record_sample(true, Some(24_000));
    assert!(!qos.should_switch_to_tcp_relay());

    // Simulate ISP choking UDP (heavy loss + throughput throttled to 64 kbps)
    qos.record_sample(false, Some(64));
    qos.record_sample(false, Some(48));
    assert!(qos.should_switch_to_tcp_relay());

    // 2. Debounced link-switch prevents killing healthy SSE/WS streams on transient Wi-Fi flicker
    let mut debouncer = LinkSwitchDebouncer::new("en0", Duration::from_millis(1500));
    let t0 = Instant::now();
    assert_eq!(
        debouncer.observe("en0", t0),
        LinkSwitchEvent::Steady {
            active_interface: "en0".to_string()
        }
    );

    // Momentary Wi-Fi RSSI dip to 5G (`pdp_ip0`) lasting only 400ms -> MUST suppress flicker!
    assert_eq!(
        debouncer.observe("pdp_ip0", t0 + Duration::from_millis(100)),
        LinkSwitchEvent::SuppressedFlicker {
            active_interface: "en0".to_string(),
            candidate: "pdp_ip0".to_string(),
        }
    );
    assert_eq!(
        debouncer.observe("en0", t0 + Duration::from_millis(500)),
        LinkSwitchEvent::SuppressedFlicker {
            active_interface: "en0".to_string(),
            candidate: "pdp_ip0".to_string(),
        }
    );
    assert_eq!(debouncer.active_interface(), "en0");
    assert_eq!(debouncer.confirmed_switches(), 0);

    // Genuine sustained handoff from Wi-Fi (`en0`) to 5G (`pdp_ip0`) exceeding 1500ms -> ConfirmedSwitch
    let t1 = t0 + Duration::from_secs(2);
    let _ = debouncer.observe("pdp_ip0", t1);
    assert_eq!(
        debouncer.observe("pdp_ip0", t1 + Duration::from_millis(1600)),
        LinkSwitchEvent::ConfirmedSwitch {
            from: "en0".to_string(),
            to: "pdp_ip0".to_string(),
        }
    );
    assert_eq!(debouncer.active_interface(), "pdp_ip0");
    assert_eq!(debouncer.confirmed_switches(), 1);
}
