//! Comprehensive Zero-VPS Mesh Transport E2E tests:
//! 1. RFC 5389 STUN encode/decode, XOR-MAPPED-ADDRESS, Clash Fake-IP filtering
//! 2. MQTT 3.1.1 wire codec, WebSocket/ntfy codec, & strict zero-metadata AEAD privacy
//! 3. Dual-peer live loopback E2E: Direct UDP -> `<= 1.5s` Serverless E2E Relay failover
//!    -> real IPv4 ICMP Echo roundtrip -> background hole-punch auto-upgrade
//! 4. Default Zero-VPS RelayPool hygiene (zero unreachable `flx.network` placeholders).

use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use flx_mesh::{
    DEFAULT_PUBLIC_RELAY_URLS, LocalMqttTestBroker, LocalStunServer, MqttPacket, NatType,
    RelayPool, StunPacket, ZERO_VPS_KIND_L3_PACKET, ZERO_VPS_KIND_RENDEZVOUS, ZeroVpsCircleCrypto,
    ZeroVpsMeshSession, ZeroVpsSessionConfig, ZeroVpsTransportTier, compute_ws_accept,
    decode_ntfy_ws_message, encode_connect, encode_ntfy_http_post, encode_publish_qos0,
    encode_subscribe, is_global_unicast_ipv6, is_virtual_tun_ipv4, probe_public_stun_parallel,
    read_mqtt_packet,
};
use tokio::net::UdpSocket;

#[tokio::test]
async fn rfc5389_stun_parallel_probe_and_fake_ip_filter() {
    let stun = LocalStunServer::start_loopback()
        .await
        .expect("start local STUN");
    let sock = UdpSocket::bind("127.0.0.1:0").await.expect("bind udp");
    let local_addr = sock.local_addr().expect("local addr");

    // Verify RFC 5389 encode/decode roundtrip directly
    let tx = [0x42u8; 12];
    let req_bytes = StunPacket::binding_request(tx).encode();
    let decoded_req = StunPacket::decode(&req_bytes).expect("decode stun req");
    assert_eq!(decoded_req.transaction_id, tx);

    let resp_bytes = StunPacket::binding_success(tx, local_addr).encode();
    let decoded_resp = StunPacket::decode(&resp_bytes).expect("decode stun resp");
    assert_eq!(decoded_resp.xor_mapped_addr, Some(local_addr));

    // Live parallel STUN probe against loopback server
    let servers = vec![(stun.listen_addr.ip().to_string(), stun.listen_addr.port())];
    let report = probe_public_stun_parallel(&sock, &servers, Duration::from_secs(2)).await;
    assert_eq!(report.probes_attempted, 1);
    assert_eq!(report.probes_succeeded, 1);
    assert_eq!(report.reflexive_addrs, vec![local_addr]);
    assert!(matches!(
        report.nat_type,
        NatType::FullOrRestrictedCone | NatType::OpenInternet
    ));

    // Clash Fake-IP (198.18.0.0/15) and CGNAT (100.64.0.0/10) must be classified as virtual TUN
    assert!(is_virtual_tun_ipv4(Ipv4Addr::new(198, 18, 0, 1)));
    assert!(is_virtual_tun_ipv4(Ipv4Addr::new(198, 19, 255, 254)));
    assert!(is_virtual_tun_ipv4(Ipv4Addr::new(100, 64, 1, 1)));
    assert!(!is_virtual_tun_ipv4(Ipv4Addr::new(192, 168, 31, 3)));
    assert!(!is_virtual_tun_ipv4(Ipv4Addr::new(111, 206, 174, 2)));

    // Global unicast IPv6 (2000::/3) vs link-local / ULA
    assert!(is_global_unicast_ipv6(
        "2408:850d:f20:6660::1".parse().unwrap()
    ));
    assert!(!is_global_unicast_ipv6("fe80::1".parse().unwrap()));
    assert!(!is_global_unicast_ipv6("fd00::1".parse().unwrap()));
}

#[tokio::test]
async fn mqtt_wire_ws_codec_and_zero_metadata_aead_privacy() {
    // 1. MQTT 3.1.1 wire encode/decode roundtrip
    let connect = encode_connect("flx-test-client", 30).expect("encode connect");
    let mut cursor = std::io::Cursor::new(connect);
    let pkt = read_mqtt_packet(&mut cursor, 4096)
        .await
        .expect("read connect");
    assert_eq!(
        pkt,
        MqttPacket::Connect {
            client_id: "flx-test-client".to_string()
        }
    );

    let sub = encode_subscribe(7, &["flx/v1/abc/rv", "flx/v1/abc/p/123"]).expect("encode sub");
    let mut cursor = std::io::Cursor::new(sub);
    let pkt = read_mqtt_packet(&mut cursor, 4096).await.expect("read sub");
    assert_eq!(
        pkt,
        MqttPacket::Subscribe {
            packet_id: 7,
            topics: vec!["flx/v1/abc/rv".to_string(), "flx/v1/abc/p/123".to_string()],
        }
    );

    let pub_pkt = encode_publish_qos0("flx/v1/abc/rv", b"opaque-bytes").expect("encode pub");
    // QoS 0, DUP=0, RETAIN=0 -> fixed header byte 0x30
    assert_eq!(pub_pkt[0], 0x30);
    let mut cursor = std::io::Cursor::new(pub_pkt);
    let pkt = read_mqtt_packet(&mut cursor, 4096).await.expect("read pub");
    assert_eq!(
        pkt,
        MqttPacket::Publish {
            topic: "flx/v1/abc/rv".to_string(),
            payload: b"opaque-bytes".to_vec(),
        }
    );

    // 2. RFC 6455 Sec-WebSocket-Accept official test vector + ntfy codec
    assert_eq!(
        compute_ws_accept("dGhlIHNhbXBsZSBub25jZQ=="),
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
    );
    let ntfy_req = encode_ntfy_http_post("ntfy.sh", "flx1_slug", b"cipher");
    let ntfy_txt = String::from_utf8(ntfy_req).expect("utf8");
    assert!(ntfy_txt.starts_with("POST /flx1_slug HTTP/1.1\r\n"));
    let decoded = decode_ntfy_ws_message(r#"{"event":"message","message":"Y2lwaGVy"}"#);
    assert_eq!(decoded, Some(b"cipher".to_vec()));

    // 3. Zero-metadata topic hashing + AEAD AAD & key isolation
    let secret = "super-secret-circle-passphrase-2026";
    let c1 = ZeroVpsCircleCrypto::from_secret(secret.as_bytes()).expect("crypto");
    let c2 = ZeroVpsCircleCrypto::from_secret(b"other-circle-secret").expect("crypto2");
    assert!(c1.circle_topic().starts_with("flx/v1/"));
    assert_eq!(c1.circle_topic().len(), "flx/v1/".len() + 24);
    assert!(!c1.circle_topic().contains("super-secret"));
    let inbox = c1.peer_inbox_topic("macbook-pro-secret-node");
    assert!(inbox.starts_with(&format!("{}/p/", c1.circle_topic())));
    assert!(!inbox.contains("macbook-pro"));

    let plain = b"100.64.10.1 -> 100.64.10.2 secret icmp payload";
    let sealed = c1
        .seal(&inbox, ZERO_VPS_KIND_L3_PACKET, plain)
        .expect("seal");
    assert!(!sealed.windows(4).any(|w| w == b"100."));
    assert!(!sealed.windows(6).any(|w| w == b"secret"));
    let (kind, opened) = c1.open(&inbox, &sealed).expect("open");
    assert_eq!(kind, ZERO_VPS_KIND_L3_PACKET);
    assert_eq!(opened, plain);
    // Cross-topic AAD replay rejected
    assert!(c1.open(c1.rendezvous_topic(), &sealed).is_err());
    // Wrong-circle key rejected
    assert!(c2.open(&inbox, &sealed).is_err());
    // Tampered ciphertext rejected
    let mut tampered = sealed.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 0xff;
    assert!(c1.open(&inbox, &tampered).is_err());
    let _ = ZERO_VPS_KIND_RENDEZVOUS;
}

#[tokio::test]
async fn dual_peer_zero_vps_failover_icmp_roundtrip_and_auto_upgrade() {
    let broker = LocalMqttTestBroker::start().await.expect("start broker");
    let secret = "zero-vps-e2e-circle-secret-999";
    let vip_a = Ipv4Addr::new(100, 64, 77, 1);
    let vip_b = Ipv4Addr::new(100, 64, 77, 2);

    let mut cfg_a = ZeroVpsSessionConfig::new("peer-mac-alpha", vip_a, secret);
    cfg_a.relay_urls = vec![broker.url()];
    cfg_a.stun_servers.clear();
    cfg_a.enable_ipv6 = false;
    cfg_a.bind_v4_override = Some("127.0.0.1:0".parse().unwrap());
    cfg_a.failover_timeout = Duration::from_millis(180);
    cfg_a.direct_upgrade_interval = Duration::from_millis(60);
    cfg_a.direct_upgrade_streak = 2;

    let mut cfg_b = ZeroVpsSessionConfig::new("peer-oppo-beta", vip_b, secret);
    cfg_b.relay_urls = vec![broker.url()];
    cfg_b.stun_servers.clear();
    cfg_b.enable_ipv6 = false;
    cfg_b.bind_v4_override = Some("127.0.0.1:0".parse().unwrap());
    cfg_b.failover_timeout = Duration::from_millis(180);
    cfg_b.direct_upgrade_interval = Duration::from_millis(60);
    cfg_b.direct_upgrade_streak = 2;

    let peer_a = ZeroVpsMeshSession::start(cfg_a).await.expect("start A");
    let peer_b = ZeroVpsMeshSession::start(cfg_b).await.expect("start B");

    // 1. Encrypted rendezvous auto-discovers peers
    let discovered = peer_a
        .wait_for_peer("100.64.77.2", Duration::from_secs(3))
        .await
        .expect("A discovers B");
    assert_eq!(discovered.node_id, "peer-oppo-beta");
    peer_b
        .wait_for_peer("100.64.77.1", Duration::from_secs(3))
        .await
        .expect("B discovers A");

    // 2. Wait for automatic UDP hole-punch upgrade to direct LanUdp
    let mut upgraded_initial = false;
    for _ in 0..30 {
        let st = peer_a.transport_status().await.expect("status A");
        if st
            .peers
            .iter()
            .any(|p| p.node_id == "peer-oppo-beta" && p.active_tier == ZeroVpsTransportTier::LanUdp)
        {
            upgraded_initial = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(upgraded_initial, "peers should auto-upgrade to direct UDP");

    // 3. Direct UDP IPv4 ICMP Echo roundtrip
    let direct_ping = peer_a
        .ping_ipv4(
            "100.64.77.2",
            0x1234,
            1,
            b"direct-icmp-check".to_vec(),
            Duration::from_secs(2),
        )
        .await
        .expect("direct ping");
    assert_eq!(direct_ping.transport_tier, ZeroVpsTransportTier::LanUdp);
    assert!(!direct_ping.failover_occurred);
    assert!(direct_ping.checksums_valid);
    assert!(direct_ping.payload_matched);
    assert_eq!(direct_ping.reply_src_ip, vip_b);
    assert_eq!(direct_ping.reply_dst_ip, vip_a);

    // 4. Simulate UDP blackhole -> must auto-failover to ServerlessE2eRelay in <= 1.5s!
    let blackhole: SocketAddr = "127.0.0.1:9".parse().unwrap();
    peer_a
        .set_peer_direct_override(
            "peer-oppo-beta",
            Some(blackhole),
            ZeroVpsTransportTier::StunP2p,
        )
        .await
        .expect("inject UDP blackhole");
    let failover_ping = peer_a
        .ping_ipv4(
            "100.64.77.2",
            0x1234,
            2,
            b"failover-icmp-payload-xyz".to_vec(),
            Duration::from_secs(3),
        )
        .await
        .expect("failover ping");
    assert_eq!(
        failover_ping.transport_tier,
        ZeroVpsTransportTier::ServerlessE2eRelay
    );
    assert!(failover_ping.failover_occurred);
    assert!(failover_ping.rtt_ms <= 1500);
    assert!(failover_ping.checksums_valid);
    assert!(failover_ping.payload_matched);

    let st_after_failover = peer_a.transport_status().await.expect("status");
    assert!(st_after_failover.failovers_to_relay >= 1);
    assert!(st_after_failover.last_failover_ms.unwrap_or(9999) <= 1500);

    // 5. Restore direct UDP candidate -> background hole-punch must auto-upgrade back to Direct!
    let prev_upgrades = st_after_failover.upgrades_to_direct;
    peer_a
        .set_peer_direct_override(
            "peer-oppo-beta",
            Some(peer_b.local_udp_v4),
            ZeroVpsTransportTier::ServerlessE2eRelay,
        )
        .await
        .expect("restore direct candidate");
    let mut re_upgraded = false;
    for _ in 0..40 {
        let st = peer_a.transport_status().await.expect("status");
        if st.upgrades_to_direct > prev_upgrades
            && st.peers.iter().any(|p| {
                p.node_id == "peer-oppo-beta" && p.active_tier == ZeroVpsTransportTier::LanUdp
            })
        {
            re_upgraded = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        re_upgraded,
        "relayed peer should auto-upgrade back to direct UDP"
    );

    // 6. Strict zero-plaintext broker audit: broker NEVER saw plaintext peer IDs, IPs, or ICMP payloads!
    let observed = broker.observed_publishes();
    assert!(!observed.is_empty());
    for frame in &observed {
        assert!(!frame.topic.contains("peer-mac-alpha"));
        assert!(!frame.topic.contains("peer-oppo-beta"));
        assert!(!frame.topic.contains("zero-vps-e2e"));
        assert!(!frame.payload.windows(10).any(|w| w == b"peer-oppo-"));
        assert!(!frame.payload.windows(10).any(|w| w == b"100.64.77."));
        assert!(!frame.payload.windows(12).any(|w| w == b"failover-icm"));
    }
}

#[test]
fn default_relay_pool_uses_zero_vps_serverless_providers() {
    assert!(DEFAULT_PUBLIC_RELAY_URLS.len() >= 3);
    for (url, _) in DEFAULT_PUBLIC_RELAY_URLS {
        assert!(
            !url.contains("flx.network"),
            "unreachable placeholder relay must not be in default pool: {url}"
        );
    }
    let pool = RelayPool::with_defaults();
    let best = pool.select_pairing_relay_url().expect("best relay");
    assert_eq!(best, "mqtts://broker.emqx.io:8883");
    assert!(
        pool.entries()
            .iter()
            .any(|e| e.url == "wss://broker.emqx.io:8084/mqtt")
    );
    assert!(
        pool.entries()
            .iter()
            .any(|e| e.url == "https://ntfy.sh:443")
    );
}
