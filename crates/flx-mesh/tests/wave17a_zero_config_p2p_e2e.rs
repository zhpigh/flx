//! Wave 17A Zero-Mock P2P Traversal Suite (`flx-mesh`):
//! RFC 5389 STUN cluster codec + NAT classification + RFC 6886 NAT-PMP +
//! 4-tier `ZeroConfigConnector` live loopback cascade (LAN -> IPv6/NAT-PMP -> STUN Hole Punch -> RelayPool).

use std::net::SocketAddr;
use std::time::Duration;

use flx_mesh::{
    DEFAULT_PUBLIC_STUN_SERVERS, DiscoFrame, LocalMeshRelay, LocalStunServer, MeshLinkTruth,
    NatType, RelayConfig, RelayEndpointKind, RelayPool, StunPacket, TraversalTier,
    ZeroConfigConfig, ZeroConfigConnector, coordinate_udp_hole_punch, decode_nat_pmp_udp_response,
    encode_nat_pmp_udp_request, probe_nat_pmp_mapping, probe_stun_cluster,
};
use tokio::net::UdpSocket;

async fn spawn_disco_pong_responder() -> (SocketAddr, tokio::task::JoinHandle<()>) {
    let sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let addr = sock.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let mut buf = [0u8; 256];
        while let Ok((n, peer)) = sock.recv_from(&mut buf).await {
            if let Ok(DiscoFrame::Ping { nonce, .. }) = DiscoFrame::decode(&buf[..n]) {
                let pong = DiscoFrame::Pong {
                    nonce,
                    responder_tag: [0xBB; 8],
                }
                .encode();
                let _ = sock.send_to(&pong, peer).await;
            }
        }
    });
    (addr, task)
}

async fn spawn_nat_pmp_responder(ext_port: u16) -> (SocketAddr, tokio::task::JoinHandle<()>) {
    let sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let addr = sock.local_addr().unwrap();
    let task = tokio::spawn(async move {
        let mut buf = [0u8; 64];
        while let Ok((n, peer)) = sock.recv_from(&mut buf).await {
            if n >= 12 && buf[0] == 0 && buf[1] == 1 {
                let internal = u16::from_be_bytes([buf[4], buf[5]]);
                let mut resp = [0u8; 16];
                resp[0] = 0;
                resp[1] = 129; // UDP mapping response
                resp[8..10].copy_from_slice(&internal.to_be_bytes());
                resp[10..12].copy_from_slice(&ext_port.to_be_bytes());
                resp[12..16].copy_from_slice(&3600u32.to_be_bytes());
                let _ = sock.send_to(&resp, peer).await;
            }
        }
    });
    (addr, task)
}

#[tokio::test]
async fn e2e_1_stun_cluster_nat_pmp_and_4tier_zero_config_traversal_loopback() {
    assert!(DEFAULT_PUBLIC_STUN_SERVERS.len() >= 4);

    // 1A. RFC 5389 STUN XOR-MAPPED-ADDRESS IPv4 & IPv6 roundtrip + live dual-STUN probe
    let v6_addr: SocketAddr = "[2001:db8::42]:51820".parse().unwrap();
    let pkt_v6 = StunPacket::binding_success([0x12; 12], v6_addr);
    let dec_v6 = StunPacket::decode(&pkt_v6.encode()).unwrap();
    assert_eq!(dec_v6.xor_mapped_addr, Some(v6_addr));

    let stun1 = LocalStunServer::start_loopback().await.unwrap();
    let stun2 = LocalStunServer::start_loopback().await.unwrap();
    let probe_sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let report = probe_stun_cluster(
        &probe_sock,
        &[stun1.listen_addr, stun2.listen_addr],
        Duration::from_millis(200),
    )
    .await;
    assert_eq!(report.probes_succeeded, 2);
    assert_eq!(report.nat_type, NatType::FullOrRestrictedCone);
    assert_eq!(
        report.reflexive_addrs,
        vec![probe_sock.local_addr().unwrap()]
    );

    // NAT-PMP codec + live loopback probe
    let req = encode_nat_pmp_udp_request(51820, 51820, 3600);
    assert_eq!(req[1], 1);
    let (pmp_addr, pmp_task) = spawn_nat_pmp_responder(54321).await;
    let mapping = probe_nat_pmp_mapping(pmp_addr, 51820, 3600, Duration::from_millis(200))
        .await
        .unwrap();
    assert_eq!(mapping.external_port, 54321);
    assert!(decode_nat_pmp_udp_response(&[0u8; 4]).is_err());

    let connector = ZeroConfigConnector::new();

    // 1B. Tier 1: Same-LAN dynamic-port UDP discovery direct connect
    let (lan_peer, lan_task) = spawn_disco_pong_responder().await;
    let c1 = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let res1 = connector
        .connect_peer(
            &c1,
            [0xAA; 8],
            &ZeroConfigConfig {
                lan_candidates: vec![lan_peer],
                relay_pool: RelayPool::empty(),
                tier_timeout: Duration::from_millis(150),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(res1.selected_tier, TraversalTier::Tier1LanDirect);
    assert_eq!(res1.link_truth, MeshLinkTruth::DirectVerified);

    // 1C. Tier 2: NAT-PMP port mapping + direct reachability
    let res2 = connector
        .connect_peer(
            &c1,
            [0xAA; 8],
            &ZeroConfigConfig {
                nat_pmp_gateway: Some(pmp_addr),
                port_mapped_peer_candidates: vec![lan_peer],
                relay_pool: RelayPool::empty(),
                tier_timeout: Duration::from_millis(150),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(res2.selected_tier, TraversalTier::Tier2Ipv6OrPortMap);
    assert_eq!(res2.port_mapping.as_ref().unwrap().external_port, 54321);

    // 1D. Tier 3: Concurrent bidirectional UDP hole punching + STUN cluster discovery
    let peer_a = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let peer_b = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let addr_a = peer_a.local_addr().unwrap();
    let addr_b = peer_b.local_addr().unwrap();
    let stun_addrs = vec![stun1.listen_addr, stun2.listen_addr];
    let cfg_a = ZeroConfigConfig {
        stun_servers: stun_addrs,
        peer_reflexive_candidates: vec![addr_b],
        relay_pool: RelayPool::empty(),
        tier_timeout: Duration::from_millis(120),
        hole_punch_rounds: 6,
        ..Default::default()
    };
    let cands_b = [addr_a];
    let (res_a, res_b) = tokio::join!(
        connector.connect_peer(&peer_a, [0x11; 8], &cfg_a),
        coordinate_udp_hole_punch(&peer_b, &cands_b, [0x22; 8], 6, Duration::from_millis(40))
    );
    let res_a = res_a.unwrap();
    assert_eq!(res_a.selected_tier, TraversalTier::Tier3StunHolePunch);
    assert_eq!(res_a.link_truth, MeshLinkTruth::DirectVerified);
    assert_eq!(res_a.nat_type, NatType::FullOrRestrictedCone);
    assert!(res_b.is_ok());

    // 1E. Tier 4: RelayPool with trust-circle public node auto-fallback
    let relay = LocalMeshRelay::start(RelayConfig::new(
        "127.0.0.1:0".parse().unwrap(),
        Duration::from_secs(5),
    ))
    .await
    .unwrap();
    let mut pool = RelayPool::with_defaults();
    let tc_url = format!("tcp://{}", relay.listen_addr);
    pool.register_trust_circle_node(&tc_url, "trust-circle-sg")
        .unwrap();
    assert_eq!(
        pool.select_best_relay().unwrap().kind,
        RelayEndpointKind::TrustCirclePublicNode
    );
    let res4 = connector
        .connect_peer(
            &c1,
            [0xAA; 8],
            &ZeroConfigConfig {
                relay_pool: pool,
                tier_timeout: Duration::from_millis(150),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(res4.selected_tier, TraversalTier::Tier4RelayFallback);
    assert_eq!(res4.link_truth, MeshLinkTruth::RelayedVerified);
    assert_eq!(
        res4.relay_kind,
        Some(RelayEndpointKind::TrustCirclePublicNode)
    );
    assert_eq!(res4.selected_endpoint, tc_url);

    relay.shutdown_graceful().await;
    lan_task.abort();
    pmp_task.abort();
    stun1.shutdown();
    stun2.shutdown();
}
