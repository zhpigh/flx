//! Wave 27 zero-mock E2E tests:
//! - Concurrent Multi-STUN NAT classification (Full-Cone / Restricted / Port-Restricted / Symmetric)
//! - Symmetric NAT Birthday-Paradox UDP port-prediction hole punching
//! - RFC 6887 PCP MAP & UPnP IGD SOAP port-mapping wire codecs + live UDP probe
//! - Trust-circle Peer-Assisted Auto-Relay E2EE zero-plaintext forwarding

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use flx_mesh::{
    BirthdayPunchConfig, DetailedNatType, DiscoFrame, NatPortMapping, NatPortMappingProto,
    NatStridePattern, PCP_OPCODE_MAP, PCP_VERSION, PeerAssistedRelayNode, PeerRelayCandidate,
    PeerRelayConfig, PeerRelayEnvelope, StunPacket, birthday_paradox_udp_punch,
    build_upnp_add_port_mapping_soap, decode_stun_change_request, encode_peer_relay_register,
    parse_upnp_external_ip_soap, parse_upnp_ssdp_location, probe_best_port_mapping,
    probe_stun_concurrent, probe_stun_with_filtering, select_peer_relay_helper,
};
use tokio::net::UdpSocket;
use tokio::sync::watch;
use tokio::time::timeout;

async fn spawn_stun_responder(
    mapped_port_override: Option<u16>,
    allow_change_ip: bool,
    allow_change_port: bool,
) -> (SocketAddr, watch::Sender<bool>) {
    let sock = UdpSocket::bind("127.0.0.1:0").await.expect("bind stun");
    let addr = sock.local_addr().expect("stun addr");
    let (stop_tx, mut stop_rx) = watch::channel(false);
    tokio::spawn(async move {
        let mut buf = [0u8; 1500];
        loop {
            tokio::select! {
                biased;
                _ = stop_rx.changed() => break,
                res = sock.recv_from(&mut buf) => {
                    let Ok((n, src)) = res else { break };
                    let Ok(pkt) = StunPacket::decode(&buf[..n]) else { continue };
                    let change = decode_stun_change_request(&buf[..n]).ok().flatten();
                    match change {
                        Some((true, _)) if !allow_change_ip => continue,
                        Some((false, true)) if !allow_change_port => continue,
                        _ => {}
                    }
                    let mapped = match mapped_port_override {
                        Some(p) => SocketAddr::new(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7)), p),
                        None => SocketAddr::new(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7)), src.port()),
                    };
                    let resp = StunPacket::binding_success(pkt.transaction_id, mapped).encode();
                    let _ = sock.send_to(&resp, src).await;
                }
            }
        }
    });
    (addr, stop_tx)
}

#[tokio::test]
async fn multi_stun_concurrent_nat_classification_and_birthday_punch() {
    // 1) Symmetric NAT with sequential +2 stride across 3 real loopback STUN servers.
    let (s1, stop1) = spawn_stun_responder(Some(41000), false, false).await;
    let (s2, stop2) = spawn_stun_responder(Some(41002), false, false).await;
    let (s3, stop3) = spawn_stun_responder(Some(41004), false, false).await;
    let cli = UdpSocket::bind("127.0.0.1:0").await.expect("cli");
    let report = probe_stun_concurrent(&cli, &[s1, s2, s3], Duration::from_millis(500)).await;
    assert_eq!(report.probes_succeeded, 3);
    assert_eq!(report.nat_type, DetailedNatType::Symmetric);
    assert!(matches!(
        report.stride,
        NatStridePattern::Sequential { delta: 2 } | NatStridePattern::Random
    ));
    let _ = (stop1.send(true), stop2.send(true), stop3.send(true));

    // 2) FullCone vs RestrictedCone vs PortRestrictedCone via real RFC 5780 CHANGE-REQUEST replies.
    let (fc_srv, stop_fc) = spawn_stun_responder(Some(45000), true, true).await;
    let fc_report = probe_stun_with_filtering(
        &cli,
        &[fc_srv],
        Some(Duration::from_millis(120)),
        Duration::from_millis(400),
    )
    .await;
    assert_eq!(fc_report.nat_type, DetailedNatType::FullCone);

    let (rc_srv, stop_rc) = spawn_stun_responder(Some(45000), false, true).await;
    let rc_report = probe_stun_with_filtering(
        &cli,
        &[rc_srv],
        Some(Duration::from_millis(120)),
        Duration::from_millis(400),
    )
    .await;
    assert_eq!(rc_report.nat_type, DetailedNatType::RestrictedCone);

    let (prc_srv, stop_prc) = spawn_stun_responder(Some(45000), false, false).await;
    let prc_report = probe_stun_with_filtering(
        &cli,
        &[prc_srv],
        Some(Duration::from_millis(80)),
        Duration::from_millis(400),
    )
    .await;
    assert_eq!(prc_report.nat_type, DetailedNatType::PortRestrictedCone);
    let _ = (stop_fc.send(true), stop_rc.send(true), stop_prc.send(true));

    // 3) Symmetric NAT Birthday-Paradox UDP punch with predicted stride hitting a real peer socket.
    let peer_b = UdpSocket::bind("127.0.0.1:0").await.expect("bind peer b");
    let peer_b_addr = peer_b.local_addr().expect("b addr");
    let observed_base = peer_b_addr.port().saturating_sub(2);
    let (b_stop_tx, mut b_stop_rx) = watch::channel(false);
    let b_task = tokio::spawn(async move {
        let mut buf = [0u8; 256];
        loop {
            tokio::select! {
                biased;
                _ = b_stop_rx.changed() => break,
                res = peer_b.recv_from(&mut buf) => {
                    let Ok((n, src)) = res else { break };
                    if let Ok(DiscoFrame::Ping { nonce, .. }) = DiscoFrame::decode(&buf[..n]) {
                        let pong = DiscoFrame::Pong { nonce, responder_tag: *b"PEERBBBB" }.encode();
                        let _ = peer_b.send_to(&pong, src).await;
                    }
                }
            }
        }
    });

    let peer_a = Arc::new(UdpSocket::bind("127.0.0.1:0").await.expect("bind peer a"));
    let punch_cfg = BirthdayPunchConfig {
        peer_ip: peer_b_addr.ip(),
        observed_base_port: observed_base,
        stride: NatStridePattern::Sequential { delta: 2 },
        probe_count: 16,
        local_spray_sockets: 4,
        rounds: 3,
        round_interval: Duration::from_millis(120),
        port_range: (1024, 65535),
    };
    let punched = birthday_paradox_udp_punch(peer_a, &punch_cfg, *b"PEERAAAA")
        .await
        .expect("birthday paradox punch succeeds");
    assert_eq!(punched.remote_addr, peer_b_addr);
    assert!(punched.probes_sent >= 1);
    let _ = b_stop_tx.send(true);
    let _ = b_task.await;
}

#[tokio::test]
async fn pcp_and_upnp_port_mapping_live_udp_and_xml_guard() {
    let gw = UdpSocket::bind("127.0.0.1:0").await.expect("bind pcp gw");
    let gw_addr = gw.local_addr().expect("gw addr");
    let gw_task = tokio::spawn(async move {
        let mut buf = [0u8; 128];
        if let Ok((n, src)) = gw.recv_from(&mut buf).await
            && n >= 60
            && buf[0] == PCP_VERSION
            && buf[1] == PCP_OPCODE_MAP
        {
            let mut resp = [0u8; 60];
            resp[0] = PCP_VERSION;
            resp[1] = 0x80 | PCP_OPCODE_MAP;
            resp[3] = 0; // SUCCESS
            resp[4..8].copy_from_slice(&3600u32.to_be_bytes());
            resp[24..36].copy_from_slice(&buf[24..36]); // echo nonce
            resp[36] = buf[36];
            resp[40..42].copy_from_slice(&buf[40..42]); // internal port
            resp[42..44].copy_from_slice(&51820u16.to_be_bytes()); // assigned ext port
            resp[44..60].copy_from_slice(&Ipv4Addr::new(198, 51, 100, 9).to_ipv6_mapped().octets());
            let _ = gw.send_to(&resp, src).await;
        }
    });

    let mapped = probe_best_port_mapping(
        gw_addr,
        IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50)),
        51820,
        3600,
        Duration::from_millis(500),
    )
    .await
    .expect("pcp mapping");
    assert_eq!(mapped.protocol, NatPortMappingProto::Pcp);
    assert_eq!(mapped.external_port, 51820);
    assert_eq!(mapped.lease_secs, 3600);
    let _ = gw_task.await;

    // UPnP SSDP & SOAP codec + injection guard.
    let ssdp = b"HTTP/1.1 200 OK\r\nLOCATION: http://192.168.1.1:5000/rootDesc.xml\r\n\r\n";
    assert_eq!(
        parse_upnp_ssdp_location(ssdp).as_deref(),
        Some("http://192.168.1.1:5000/rootDesc.xml")
    );
    let ext_xml =
        b"<s:Envelope><NewExternalIPAddress>198.51.100.42</NewExternalIPAddress></s:Envelope>";
    assert_eq!(
        parse_upnp_external_ip_soap(ext_xml),
        Some(Ipv4Addr::new(198, 51, 100, 42))
    );
    let soap = build_upnp_add_port_mapping_soap(
        "urn:schemas-upnp-org:service:WANIPConnection:1",
        &NatPortMapping {
            protocol: NatPortMappingProto::UpnpIgd,
            internal_port: 51820,
            external_port: 51820,
            lease_secs: 3600,
        },
        Ipv4Addr::new(192, 168, 1, 50),
        "flx-mesh-udp",
    )
    .expect("valid soap");
    assert!(soap.contains("<NewExternalPort>51820</NewExternalPort>"));
    assert!(
        build_upnp_add_port_mapping_soap(
            "urn:schemas-upnp-org:service:WANIPConnection:1",
            &mapped,
            Ipv4Addr::new(192, 168, 1, 50),
            "bad<xml>inject",
        )
        .is_err()
    );
}

#[tokio::test]
async fn peer_assisted_auto_relay_selection_and_e2ee_zero_plaintext_forwarding() {
    let candidates = vec![
        PeerRelayCandidate {
            peer_id: "sym-node".to_string(),
            endpoint: "198.51.100.1:4000".parse().unwrap(),
            nat_type: DetailedNatType::Symmetric,
            rtt_ms: 5,
            trusted: true,
            connected: true,
            relay_opt_in: true,
        },
        PeerRelayCandidate {
            peer_id: "cone-node".to_string(),
            endpoint: "198.51.100.2:4000".parse().unwrap(),
            nat_type: DetailedNatType::FullCone,
            rtt_ms: 15,
            trusted: true,
            connected: true,
            relay_opt_in: true,
        },
        PeerRelayCandidate {
            peer_id: "public-vps".to_string(),
            endpoint: "198.51.100.3:4000".parse().unwrap(),
            nat_type: DetailedNatType::OpenInternet,
            rtt_ms: 25,
            trusted: true,
            connected: true,
            relay_opt_in: true,
        },
    ];
    let best = select_peer_relay_helper(&candidates).expect("select helper");
    assert_eq!(best.peer_id, "public-vps");

    let tag_a = *b"SYMM_A01";
    let tag_b = *b"SYMM_B02";
    let tag_untrusted = *b"EVIL_999";
    let auth_a = [0x11u8; 32];
    let auth_b = [0x22u8; 32];
    let auth_evil = [0x99u8; 32];
    let allowed: BTreeMap<[u8; 8], [u8; 32]> =
        [(tag_a, auth_a), (tag_b, auth_b)].into_iter().collect();
    let (stop_tx, stop_rx) = watch::channel(false);
    let helper = PeerAssistedRelayNode::start(PeerRelayConfig::default(), allowed, stop_rx)
        .await
        .expect("start peer relay");
    let helper_addr = helper.listen_addr();

    let sock_a = UdpSocket::bind("127.0.0.1:0").await.expect("sock a");
    let sock_b = UdpSocket::bind("127.0.0.1:0").await.expect("sock b");
    let sock_evil = UdpSocket::bind("127.0.0.1:0").await.expect("sock evil");

    // Register A and B with the trust-circle helper using MAC-authenticated registration.
    sock_a
        .send_to(
            &encode_peer_relay_register(tag_a, &auth_a, [1u8; 12]),
            helper_addr,
        )
        .await
        .unwrap();
    sock_b
        .send_to(
            &encode_peer_relay_register(tag_b, &auth_b, [2u8; 12]),
            helper_addr,
        )
        .await
        .unwrap();
    let mut ack = [0u8; 64];
    let _ = timeout(Duration::from_secs(1), sock_a.recv_from(&mut ack))
        .await
        .unwrap()
        .unwrap();
    let _ = timeout(Duration::from_secs(1), sock_b.recv_from(&mut ack))
        .await
        .unwrap()
        .unwrap();

    // Untrusted peer registration is dropped fail-closed.
    sock_evil
        .send_to(
            &encode_peer_relay_register(tag_untrusted, &auth_evil, [3u8; 12]),
            helper_addr,
        )
        .await
        .unwrap();

    // A -> B end-to-end encrypted envelope through helper (helper holds ZERO keys!).
    let e2ee_key = [0x5Au8; 32];
    let secret_msg = b"TOP-SECRET-WAVE27-DUAL-SYMMETRIC-PAYLOAD";
    let env = PeerRelayEnvelope::seal_e2ee(tag_a, tag_b, &e2ee_key, [9u8; 12], secret_msg)
        .expect("seal e2ee");
    sock_a
        .send_to(&env.encode().expect("encode"), helper_addr)
        .await
        .expect("send via helper");

    let mut rx_buf = [0u8; 2048];
    let (n, _) = timeout(Duration::from_secs(1), sock_b.recv_from(&mut rx_buf))
        .await
        .expect("b recv timeout")
        .expect("b recv");
    let recvd = PeerRelayEnvelope::decode(&rx_buf[..n]).expect("decode envelope");
    let decrypted = recvd.open_e2ee(tag_b, &e2ee_key).expect("open e2ee");
    assert_eq!(decrypted, secret_msg);

    // Cryptographically prove the helper node NEVER saw plaintext bytes on the wire.
    let helper_wire = helper
        .last_forwarded_wire()
        .expect("helper forwarded frame");
    assert!(
        !helper_wire
            .windows(secret_msg.len())
            .any(|w| w == secret_msg),
        "helper node MUST only see ciphertext, zero plaintext"
    );
    let stats = helper.stats();
    assert_eq!(stats.packets_forwarded, 1);
    assert!(stats.dropped_untrusted >= 1);

    let _ = stop_tx.send(true);
    timeout(Duration::from_secs(2), helper.join())
        .await
        .expect("clean shutdown no deadlock")
        .expect("helper join");
}
