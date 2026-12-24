use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use flx_core::outbound::{DirectOutbound, Socks5Outbound};
use flx_core::{IsolatedProxyManager, Outbound, TargetAddr};
use flx_proto::transport::TlsConfig;
use flx_proto::{
    AmneziaWgConfig, AnyTlsCommand, AnyTlsFrame, AnyTlsPaddingScheme, BrutalConfig, ChainOutbound,
    Hysteria2Outbound, Hysteria2Server, Hysteria2UdpPacket, MasqueCapsule, MasqueDatagram,
    MasqueMode, TuicOutbound, TuicServer, TuicUdpPacket, VlessOutbound, VlessServer,
    VmessRequestHeader, WireGuardPeer, build_test_ipv4_packet, generate_wg_keypair,
    open_vmess_aead_request, parse_uuid, seal_vmess_aead_request,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_echo_server() -> SocketAddr {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                while let Ok(n) = sock.read(&mut buf).await {
                    if n == 0 || sock.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    addr
}

fn generate_self_signed_localhost() -> (Vec<u8>, Vec<u8>) {
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    (cert.cert.der().to_vec(), cert.signing_key.serialize_der())
}

#[tokio::test]
async fn hysteria2_real_quic_auth_tcp_stream_and_fragmented_udp_datagram_e2e() {
    let echo_addr = spawn_echo_server().await;
    let (cert_der, key_der) = generate_self_signed_localhost();

    let server_brutal = BrutalConfig {
        tx_bps: 200_000_000,
        rx_bps: 150_000_000,
    };
    let srv = Hysteria2Server::bind(
        ([127, 0, 0, 1], 0).into(),
        "hy2-secret-pw",
        server_brutal,
        cert_der.clone(),
        key_der,
    )
    .await
    .unwrap();

    let tls = TlsConfig::new("localhost")
        .with_alpn(vec![b"h3".to_vec()])
        .with_root_cert_der(cert_der);
    let out = Hysteria2Outbound::new(
        "hy2-local",
        srv.listen_addr,
        "hy2-secret-pw",
        BrutalConfig::default(),
        tls,
    );

    // 1. Authenticated QUIC connection + Brutal CC RX negotiation
    let (_ep, conn, negotiated_rx) = out.connect_authenticated().await.unwrap();
    assert_eq!(negotiated_rx, 150_000_000);

    // 2. TCP stream (0x401 + addr + padding) -> real echo server
    let mut tcp_stream = Hysteria2Outbound::open_tcp_stream(&conn, &TargetAddr::Socket(echo_addr))
        .await
        .unwrap();
    let msg = b"hysteria2-over-real-quinn-quic-tcp!";
    tcp_stream.write_all(msg).await.unwrap();
    tcp_stream.flush().await.unwrap();
    let mut got = vec![0u8; msg.len()];
    tcp_stream.read_exact(&mut got).await.unwrap();
    assert_eq!(&got, msg);

    // 3. Fragmented QUIC Datagram UDP packets -> server reassembles & echoes full payload
    let frag0 = Hysteria2UdpPacket {
        session_id: 99,
        packet_id: 7,
        frag_id: 0,
        frag_count: 2,
        addr: "1.1.1.1:53".to_string(),
        payload: b"part-one-".to_vec(),
    };
    let frag1 = Hysteria2UdpPacket {
        session_id: 99,
        packet_id: 7,
        frag_id: 1,
        frag_count: 2,
        addr: "1.1.1.1:53".to_string(),
        payload: b"part-two!".to_vec(),
    };
    conn.send_datagram(Bytes::from(frag0.encode().unwrap()))
        .unwrap();
    conn.send_datagram(Bytes::from(frag1.encode().unwrap()))
        .unwrap();

    let reply_raw = tokio::time::timeout(Duration::from_secs(3), conn.read_datagram())
        .await
        .unwrap()
        .unwrap();
    let reply = Hysteria2UdpPacket::decode(&reply_raw).unwrap();
    assert_eq!(reply.session_id, 99);
    assert_eq!(reply.payload, b"part-one-part-two!");

    conn.close(0u32.into(), b"done");
    srv.shutdown().await;
}

#[tokio::test]
async fn tuic_v5_real_quic_authenticate_connect_and_udp_datagram_e2e() {
    let echo_addr = spawn_echo_server().await;
    let (cert_der, key_der) = generate_self_signed_localhost();
    let uuid = parse_uuid("123e4567-e89b-12d3-a456-426614174000").unwrap();

    let srv = TuicServer::bind(
        ([127, 0, 0, 1], 0).into(),
        uuid,
        "tuic-v5-pass",
        cert_der.clone(),
        key_der,
    )
    .await
    .unwrap();

    let tls = TlsConfig::new("localhost")
        .with_alpn(vec![b"tuic".to_vec()])
        .with_root_cert_der(cert_der);
    let out = TuicOutbound::new("tuic-local", srv.listen_addr, uuid, "tuic-v5-pass", tls);

    let (_ep, conn) = out.connect_authenticated().await.unwrap();

    // 1. Connect bidirectional stream -> real echo server
    let mut stream = TuicOutbound::open_connect_stream(&conn, &TargetAddr::Socket(echo_addr))
        .await
        .unwrap();
    let msg = b"tuic-v5-quic-connect-payload!";
    stream.write_all(msg).await.unwrap();
    stream.flush().await.unwrap();
    let mut got = vec![0u8; msg.len()];
    stream.read_exact(&mut got).await.unwrap();
    assert_eq!(&got, msg);

    // 2. Native QUIC Datagram UDP packet echo
    let udp_pkt = TuicUdpPacket {
        assoc_id: 1,
        pkt_id: 42,
        frag_total: 1,
        frag_id: 0,
        addr: TargetAddr::Domain("dns.example".to_string(), 53),
        payload: b"tuic-native-udp-dgram".to_vec(),
    };
    conn.send_datagram(Bytes::from(udp_pkt.encode().unwrap()))
        .unwrap();
    let echoed_raw = tokio::time::timeout(Duration::from_secs(3), conn.read_datagram())
        .await
        .unwrap()
        .unwrap();
    let echoed = TuicUdpPacket::decode(&echoed_raw).unwrap();
    assert_eq!(echoed, udp_pkt);

    conn.close(0u32.into(), b"done");
    srv.shutdown().await;
}

#[tokio::test]
async fn wireguard_and_amneziawg_real_udp_noise_ikpsk2_handshake_and_l3_ipv4_e2e() {
    let (priv_a, pub_a) = generate_wg_keypair().unwrap();
    let (priv_b, pub_b) = generate_wg_keypair().unwrap();
    let psk = Some([0x5Au8; 32]);
    let awg = Some(AmneziaWgConfig::sample_obfuscation());

    let placeholder: SocketAddr = "127.0.0.1:1".parse().unwrap();
    let mut peer_a = WireGuardPeer::bind(
        ([127, 0, 0, 1], 0).into(),
        placeholder,
        priv_a,
        pub_b,
        psk,
        awg.clone(),
    )
    .await
    .unwrap();
    let mut peer_b = WireGuardPeer::bind(
        ([127, 0, 0, 1], 0).into(),
        placeholder,
        priv_b,
        pub_a,
        psk,
        awg,
    )
    .await
    .unwrap();

    let addr_a = peer_a.local_addr().unwrap();
    let addr_b = peer_b.local_addr().unwrap();
    peer_a.set_peer_addr(addr_b);
    peer_b.set_peer_addr(addr_a);

    // Peer A sends AmneziaWG junk packets + obfuscated H1 handshake init
    let junk_count = peer_a.initiate_handshake().await.unwrap();
    assert_eq!(junk_count, 3);

    // Peer B discards the 3 junk packets and processes H1 init -> replies with H2 response
    for _ in 0..4 {
        let res = peer_b.step_receive().await.unwrap();
        assert!(res.is_none());
    }
    // Peer A processes H2 response -> completes Noise_IKpsk2 handshake and sends keepalive
    let _ = peer_a.step_receive().await.unwrap();
    let _ = peer_b.step_receive().await.unwrap();

    // Send a real L3 IPv4 packet encrypted over WireGuard+AmneziaWG from Peer A to Peer B
    let ipv4_pkt = build_test_ipv4_packet([10, 0, 0, 1], [10, 0, 0, 2], b"wireguard-amnezia-l3-ok");
    peer_a.send_ip_packet(&ipv4_pkt).await.unwrap();

    let mut decrypted = None;
    for _ in 0..4 {
        if let Some(pkt) = tokio::time::timeout(Duration::from_secs(2), peer_b.step_receive())
            .await
            .unwrap()
            .unwrap()
        {
            decrypted = Some(pkt);
            break;
        }
    }
    assert_eq!(decrypted.as_deref(), Some(ipv4_pkt.as_slice()));
}

#[tokio::test]
async fn vmess_aead_anytls_masque_and_two_hop_chain_loopback_e2e() {
    // 1. VMess AEAD request seal/open roundtrip + tamper detection
    let uuid = parse_uuid("a1b2c3d4-e5f6-4789-abcd-0123456789ef").unwrap();
    let hdr = VmessRequestHeader {
        body_iv: [1u8; 16],
        body_key: [2u8; 16],
        resp_auth_v: 0x77,
        options: 0x01,
        security: 0x03, // AES-128-GCM
        command: 0x01,  // TCP
        target: TargetAddr::Domain("api.flx.dev".to_string(), 443),
    };
    let mut wire = seal_vmess_aead_request(&uuid, 1_765_000_000, &hdr).unwrap();
    let (ts, opened) = open_vmess_aead_request(&uuid, &wire).unwrap();
    assert_eq!(ts, 1_765_000_000);
    assert_eq!(opened, hdr);
    wire[20] ^= 0xFF; // tamper AEAD header length tag
    assert!(open_vmess_aead_request(&uuid, &wire).is_err());

    // 2. AnyTLS dynamic padding scheme + 7-byte wire frame roundtrip
    let scheme = AnyTlsPaddingScheme::default();
    let pad = scheme.padding_for_packet(0).unwrap();
    assert!((scheme.min_padding..=scheme.max_padding).contains(&pad));
    assert_eq!(scheme.padding_for_packet(10).unwrap(), 0);
    let af = AnyTlsFrame::psh(7, b"anytls-payload".to_vec());
    let af_bytes = af.encode().unwrap();
    assert_eq!(af_bytes.len(), 7 + b"anytls-payload".len());
    let (af_dec, consumed) = AnyTlsFrame::decode(&af_bytes).unwrap();
    assert_eq!(consumed, af_bytes.len());
    assert_eq!(af_dec, af);
    let waste = AnyTlsFrame::waste(pad).unwrap();
    let waste_bytes = waste.encode().unwrap();
    let (waste_dec, w_consumed) = AnyTlsFrame::decode(&waste_bytes).unwrap();
    assert_eq!(w_consumed, waste_bytes.len());
    assert_eq!(waste_dec.cmd, AnyTlsCommand::Waste);
    assert_eq!(waste_dec.data.len(), pad as usize);

    // 3. MASQUE RFC 9298 CONNECT-UDP / RFC 9484 CONNECT-IP capsule & datagram roundtrip
    let cap = MasqueCapsule {
        capsule_type: MasqueCapsule::DATAGRAM,
        payload: b"masque-ip-packet".to_vec(),
    };
    let cap_bytes = cap.encode().unwrap();
    let (cap_dec, cap_len) = MasqueCapsule::decode(&cap_bytes).unwrap();
    assert_eq!(cap_len, cap_bytes.len());
    assert_eq!(cap_dec, cap);

    let dgram = MasqueDatagram {
        quarter_stream_id: 3,
        context_id: 0,
        payload: b"masque-udp-dgram".to_vec(),
    };
    assert_eq!(
        MasqueDatagram::decode(&dgram.encode().unwrap()).unwrap(),
        dgram
    );
    let req_udp = MasqueDatagram::format_connect_request(
        MasqueMode::ConnectUdp,
        "masque.example",
        &TargetAddr::Domain("1.1.1.1".into(), 53),
    );
    assert!(req_udp.contains(":protocol: connect-udp"));

    // 4. Real 2-hop ChainOutbound E2E: Hop 1 (Socks5 proxy) -> Hop 2 (VLESS server) -> Echo target
    let echo_addr = spawn_echo_server().await;
    let vless_srv = VlessServer::bind(([127, 0, 0, 1], 0).into(), uuid, false)
        .await
        .unwrap();
    let iso_mgr = IsolatedProxyManager::new();
    let hop1_proxy = iso_mgr
        .create(
            "hop1".to_string(),
            Arc::new(DirectOutbound::new("direct")),
            "test".to_string(),
            "chain hop1".to_string(),
            Duration::from_secs(30),
        )
        .await
        .unwrap();
    let hop1_addr: SocketAddr = hop1_proxy.listen_addr.parse().unwrap();
    let hop1: Arc<dyn Outbound> = Arc::new(Socks5Outbound::new(
        "hop1-socks5",
        hop1_addr.ip().to_string(),
        hop1_addr.port(),
    ));
    let vless_srv_addr = vless_srv.listen_addr;
    let chain = ChainOutbound::two_hop("chain-2hop", hop1, move |transport| {
        Arc::new(VlessOutbound::with_transport(
            "hop2-vless",
            TargetAddr::Socket(vless_srv_addr),
            uuid,
            None,
            transport,
        ))
    });
    assert_eq!(chain.hop_names(), &["hop1-socks5", "hop2-vless"]);

    let mut chained_stream = chain.connect(&TargetAddr::Socket(echo_addr)).await.unwrap();
    let chain_msg = b"two-hop-chained-socks5-to-vless-e2e!";
    chained_stream.write_all(chain_msg).await.unwrap();
    chained_stream.flush().await.unwrap();
    let mut chain_got = vec![0u8; chain_msg.len()];
    chained_stream.read_exact(&mut chain_got).await.unwrap();
    assert_eq!(&chain_got, chain_msg);

    vless_srv.shutdown().await;
    iso_mgr.shutdown_all().await;
}
