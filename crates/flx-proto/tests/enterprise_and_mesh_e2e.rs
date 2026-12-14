use std::net::{IpAddr, SocketAddr};

use flx_core::OutboundProtocol;
use flx_proto::{
    CstpFrame, CstpType, DerpFrame, DerpRelayPolicy, EnterpriseProtocolDescriptor,
    IKEV2_EXCHANGE_SA_INIT, IKEV2_FLAG_INITIATOR, IKEV2_VERSION_2_0, IkeV2Message, IkeV2Payload,
    MeshOverlay, MeshPeer, MeshPeerState, MeshProvider, MeshRouteDecision, OpenConnectAuthXml,
    OvpnConfig, OvpnPacket, OvpnProto, cgnat_ipv4, parse_enterprise_uri, protocol_capabilities,
};

#[test]
fn openvpn_config_import_and_udp_tcp_frame_roundtrip_plus_malformed() {
    let ovpn = r#"
        client
        dev tun
        proto tcp4
        remote corp-vpn.example.com 443
        cipher AES-256-GCM
        auth SHA256
        <ca>
        -----BEGIN CERTIFICATE-----
        MIIBTESTCERTDATA
        -----END CERTIFICATE-----
        </ca>
    "#;
    let cfg = OvpnConfig::parse(ovpn).unwrap();
    assert_eq!(cfg.remote_host, "corp-vpn.example.com");
    assert_eq!(cfg.remote_port, 443);
    assert_eq!(cfg.proto, OvpnProto::Tcp);
    assert_eq!(cfg.cipher, "AES-256-GCM");
    assert_eq!(cfg.auth.as_deref(), Some("SHA256"));
    assert!(cfg.ca_inline_pem.as_deref().unwrap().contains("MIIBTEST"));

    let node = cfg.to_outbound_node("corp-ovpn");
    assert_eq!(node.protocol, OutboundProtocol::OpenVpn);
    assert_eq!(node.port, 443);

    // P_CONTROL_HARD_RESET_CLIENT_V2 roundtrip over UDP and TCP
    let ctrl = OvpnPacket::ControlHardResetClientV2 {
        key_id: 2,
        session_id: 0x0102_0304_0506_0708,
        packet_id: 1,
        payload: b"client-hello".to_vec(),
    };
    let udp = ctrl.encode_udp().unwrap();
    assert_eq!(OvpnPacket::decode_udp(&udp).unwrap(), ctrl);

    let tcp = ctrl.encode_tcp().unwrap();
    let (decoded_tcp, consumed) = OvpnPacket::decode_tcp(&tcp).unwrap();
    assert_eq!(decoded_tcp, ctrl);
    assert_eq!(consumed, tcp.len());

    // P_DATA_V2 roundtrip
    let data = OvpnPacket::DataV2 {
        key_id: 1,
        peer_id: 0x0012_3456,
        payload: vec![0xAA; 64],
    };
    let encoded_data = data.encode_udp().unwrap();
    assert_eq!(OvpnPacket::decode_udp(&encoded_data).unwrap(), data);

    // Malformed / oversized / truncated negative controls (zero panic, zero OOM)
    assert!(OvpnPacket::decode_udp(&[]).is_err());
    assert!(OvpnPacket::decode_udp(&[7 << 3, 1, 2]).is_err());
    assert!(OvpnPacket::decode_tcp(&[0xFF, 0xFF, 0x00]).is_err());
    assert!(OvpnPacket::decode_tcp(&[0x00, 0x00]).is_err());
}

#[test]
fn openconnect_cstp_xml_and_ikev2_framing_plus_malformed() {
    // CSTP frame roundtrip
    let frame = CstpFrame {
        frame_type: CstpType::Data,
        payload: b"ipv4-packet-payload".to_vec(),
    };
    let raw = frame.encode().unwrap();
    assert_eq!(&raw[0..4], b"STF\x01");
    let (dec, consumed) = CstpFrame::decode(&raw).unwrap();
    assert_eq!(dec, frame);
    assert_eq!(consumed, raw.len());

    // Malformed CSTP negative controls
    assert!(CstpFrame::decode(b"BAD\x01\x00\x00\x00\x00").is_err());
    assert!(CstpFrame::decode(b"STF\x01\xFF\xFF\x00\x00").is_err());
    assert!(CstpFrame::decode(b"STF\x01\x00\x04\x00\x00ab").is_err());

    // OpenConnect XML auth roundtrip + XXE rejection
    let xml = r#"<config-auth client="vpn" type="auth-request">
        <group-access>https://vpn.corp.example/eng</group-access>
        <auth id="main"><username>alice</username><session-token>tok_ok</session-token></auth>
    </config-auth>"#;
    let parsed = OpenConnectAuthXml::parse(xml).unwrap();
    assert_eq!(parsed.auth_type, "auth-request");
    assert_eq!(
        parsed.group_access.as_deref(),
        Some("https://vpn.corp.example/eng")
    );
    assert_eq!(parsed.auth_id.as_deref(), Some("main"));
    assert_eq!(parsed.username.as_deref(), Some("alice"));
    assert!(
        OpenConnectAuthXml::parse(
            "<!DOCTYPE foo [<!ENTITY x \"bomb\">]><config-auth type=\"init\"/>"
        )
        .is_err()
    );

    // IKEv2 RFC 7296 28-byte header + SA/KE/Nonce payload chain
    let ike = IkeV2Message {
        initiator_spi: 0x1122_3344_5566_7788,
        responder_spi: 0,
        version: IKEV2_VERSION_2_0,
        exchange_type: IKEV2_EXCHANGE_SA_INIT,
        flags: IKEV2_FLAG_INITIATOR,
        message_id: 0,
        payloads: vec![
            IkeV2Payload {
                payload_type: 33, // SA
                critical: false,
                body: vec![0x01, 0x02, 0x03, 0x04],
            },
            IkeV2Payload {
                payload_type: 34, // KE
                critical: true,
                body: vec![0xAB; 32],
            },
        ],
    };
    let wire = ike.encode().unwrap();
    assert_eq!(wire.len(), 28 + 8 + 36);
    assert_eq!(IkeV2Message::decode(&wire).unwrap(), ike);

    // Malformed IKEv2 negative controls
    assert!(IkeV2Message::decode(&wire[..12]).is_err());
    let mut bad_len = wire.clone();
    bad_len[24..28].copy_from_slice(&99_999u32.to_be_bytes());
    assert!(IkeV2Message::decode(&bad_len).is_err());
    let mut bad_plen = wire.clone();
    bad_plen[30..32].copy_from_slice(&2u16.to_be_bytes()); // payload len < 4
    assert!(IkeV2Message::decode(&bad_plen).is_err());
}

#[test]
fn enterprise_p2_uris_and_capability_registry() {
    let (name_ssh, d_ssh) =
        parse_enterprise_uri("ssh://ops@bastion.example.com:2222?fp=SHA256:abc#bastion").unwrap();
    assert_eq!(name_ssh, "bastion");
    assert!(matches!(
        d_ssh,
        EnterpriseProtocolDescriptor::SshDirectTcpip { port: 2222, .. }
    ));
    assert_eq!(
        d_ssh.to_outbound_node(&name_ssh).protocol,
        OutboundProtocol::Ssh
    );

    let (name_snell, d_snell) =
        parse_enterprise_uri("snell://psk123@snell.example.com:6160?v=4&obfs=tls#snell-jp")
            .unwrap();
    assert_eq!(name_snell, "snell-jp");
    assert_eq!(
        d_snell.to_outbound_node(&name_snell).protocol,
        OutboundProtocol::Snell
    );

    let (_, d_naive) =
        parse_enterprise_uri("naive+https://u:p@edge.example.com:443#naive-us").unwrap();
    assert_eq!(
        d_naive.to_outbound_node("naive-us").protocol,
        OutboundProtocol::NaiveProxy
    );

    let (_, d_mieru) =
        parse_enterprise_uri("mieru://alice@m.example.com:8443?transport=UDP#mieru-sg").unwrap();
    assert_eq!(
        d_mieru.to_outbound_node("mieru-sg").protocol,
        OutboundProtocol::Mieru
    );

    let (_, d_tt) =
        parse_enterprise_uri("trusttunnel://tok@tt.example.com:443?alpn=h3&sni=tt.example.com#tt")
            .unwrap();
    assert_eq!(
        d_tt.to_outbound_node("tt").protocol,
        OutboundProtocol::TrustTunnel
    );

    let caps = protocol_capabilities();
    for required in [
        "openvpn",
        "openconnect",
        "ikev2",
        "ssh",
        "snell",
        "naiveproxy",
        "mieru",
        "trusttunnel",
        "tailscale",
        "easytier",
        "zerotier",
    ] {
        assert!(
            caps.protocols.iter().any(|p| p == required),
            "missing protocol capability '{required}'"
        );
    }
}

#[test]
fn orthogonal_p2p_mesh_magic_dns_cgnat_derp_fallback_and_malformed() {
    let mut mesh = MeshOverlay::new(
        vec!["ts.net".into(), "corp.tailnet".into()],
        DerpRelayPolicy {
            enabled: true,
            home_region: 10,
            fallback_regions: vec![10, 2],
            direct_punch_timeout_ms: 1200,
        },
    );

    let peer_ip = cgnat_ipv4(1, 2, 3); // 100.65.2.3
    let direct_ep: SocketAddr = "203.0.113.10:41641".parse().unwrap();
    mesh.upsert_peer(MeshPeer {
        peer_id: "ts-mac-studio".into(),
        hostname: "mac-studio".into(),
        fqdn: "mac-studio.eng.ts.net".into(),
        virtual_ip: peer_ip,
        provider: MeshProvider::Tailscale,
        direct_endpoints: vec![direct_ep],
        derp_region: Some(10),
        state: MeshPeerState::DirectConnected,
        last_rtt_ms: Some(12),
    })
    .unwrap();

    // EasyTier peer in CGNAT without direct endpoint -> falls back to DERP relay
    let et_ip = cgnat_ipv4(2, 10, 20);
    mesh.upsert_peer(MeshPeer {
        peer_id: "et-nas".into(),
        hostname: "nas".into(),
        fqdn: "nas.corp.tailnet".into(),
        virtual_ip: et_ip,
        provider: MeshProvider::EasyTier,
        direct_endpoints: vec![],
        derp_region: Some(2),
        state: MeshPeerState::DerpRelayed,
        last_rtt_ms: Some(45),
    })
    .unwrap();

    // 1. MagicDNS matches Tailscale peer directly
    assert_eq!(
        mesh.resolve_route(Some("mac-studio.eng.ts.net"), None),
        Some(MeshRouteDecision::DirectPeer {
            peer_id: "ts-mac-studio".into(),
            virtual_ip: peer_ip,
            endpoint: direct_ep,
            provider: MeshProvider::Tailscale,
        })
    );

    // 2. Direct NAT fails -> peer flips to DerpRelayed -> routes seamlessly via DERP region 10
    assert!(mesh.set_peer_state("ts-mac-studio", MeshPeerState::DerpRelayed, Some(52)));
    assert_eq!(
        mesh.resolve_route(None, Some(peer_ip)),
        Some(MeshRouteDecision::DerpRelay {
            peer_id: "ts-mac-studio".into(),
            virtual_ip: peer_ip,
            derp_region: 10,
            provider: MeshProvider::Tailscale,
        })
    );

    // 3. Custom tailnet suffix matches EasyTier peer
    assert!(matches!(
        mesh.resolve_route(Some("nas.corp.tailnet"), None),
        Some(MeshRouteDecision::DerpRelay {
            provider: MeshProvider::EasyTier,
            derp_region: 2,
            ..
        })
    ));

    // 4. Orthogonality invariant: normal internet traffic returns None (never hijacks exit VPN!)
    assert_eq!(
        mesh.resolve_route(
            Some("www.google.com"),
            Some("8.8.8.8".parse::<IpAddr>().unwrap())
        ),
        None
    );

    // 5. DERP frame encode/decode + malformed packet negative controls
    let df = DerpFrame {
        frame_type: DerpFrame::SEND_PACKET,
        peer_key: [0x5A; 32],
        payload: b"wg-encrypted-l3".to_vec(),
    };
    let raw = df.encode().unwrap();
    let (dec, consumed) = DerpFrame::decode(&raw).unwrap();
    assert_eq!(dec, df);
    assert_eq!(consumed, raw.len());

    assert!(DerpFrame::decode(&[0x04, 0, 0, 0, 10]).is_err()); // body < 32
    assert!(DerpFrame::decode(&[0x04, 0xFF, 0xFF, 0xFF, 0xFF]).is_err()); // huge length cap
    assert!(DerpFrame::decode(&[0x99, 0, 0, 0, 32]).is_err()); // invalid frame type
}
