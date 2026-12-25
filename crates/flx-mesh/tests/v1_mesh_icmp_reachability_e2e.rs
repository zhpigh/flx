//! Zero-mock end-to-end tests for cross-subnet Mesh IPv4 ICMP reachability:
//! 1. Two live peers across simulated different subnets + blocked direct UDP (symmetric NAT /
//!    CGNAT) automatically fail over within `<= 1.5s` to a live TLS/443 DERP relay, exchange
//!    authentic IPv4 ICMP Echo Request -> Echo Reply with valid checksums & real RTT, and
//!    automatically upgrade back to Direct UDP P2P once UDP hole-punching succeeds!
//! 2. Subnet Router + user-space SNAT: Peer A (`100.64.1.1`) pings Peer B's advertised LAN
//!    subnet IP (`192.168.55.10`); Peer B SNAT-forwards to a live LAN host responder (which
//!    strictly rejects `100.64/10` and only accepts `192.168.55.1`), then reverse-NATs the
//!    ICMP Echo Reply (`src=192.168.55.10, dst=100.64.1.1`) back over the encrypted tunnel!

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use flx_mesh::{
    FaultableUdpPath, LanHostIcmpResponder, MeshIcmpPath, MeshIcmpPeer, MeshIcmpTransportConfig,
    TlsMeshRelayServer, UdpLanIcmpForwarder, connect_tls_derp_relay, parse_ipv4_icmp_echo,
    verify_ipv4_icmp_checksums,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::net::UdpSocket;
use tokio::sync::watch;
use tokio::time::sleep;

fn generate_test_tls_cert() -> (CertificateDer<'static>, PrivateKeyDer<'static>) {
    let ck = rcgen::generate_simple_self_signed(vec!["relay.flx.test".to_string()])
        .expect("generate self-signed relay cert");
    let cert_der = CertificateDer::from(ck.cert.der().to_vec());
    let key_der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(ck.signing_key.serialize_der()));
    (cert_der, key_der)
}

#[tokio::test]
async fn cross_subnet_blocked_udp_auto_failover_to_tls_relay_and_direct_upgrade_icmp_e2e() {
    let (cert_der, key_der) = generate_test_tls_cert();
    let (stop_tx, stop_rx) = watch::channel(false);
    let relay = TlsMeshRelayServer::start(
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
        1,
        vec![cert_der.clone()],
        key_der,
        stop_rx,
    )
    .await
    .expect("start live TLS relay");
    let relay_addr = relay.listen_addr();

    let key_a = [0x11u8; 32];
    let key_b = [0x22u8; 32];
    let e2ee_key = [0x77u8; 32];
    let vip_a = Ipv4Addr::new(100, 64, 1, 1);
    let vip_b = Ipv4Addr::new(100, 64, 2, 2);

    let (rd_a, wr_a) = connect_tls_derp_relay(
        relay_addr,
        "relay.flx.test",
        cert_der.clone(),
        key_a,
        1,
        Duration::from_secs(3),
    )
    .await
    .expect("peer A TLS relay connect");
    let (rd_b, wr_b) = connect_tls_derp_relay(
        relay_addr,
        "relay.flx.test",
        cert_der,
        key_b,
        1,
        Duration::from_secs(3),
    )
    .await
    .expect("peer B TLS relay connect");

    let udp_a = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let udp_b = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let udp_b_addr = udp_b.local_addr().unwrap();

    // Simulate symmetric NAT / strict carrier CGNAT blocking direct UDP completely.
    let nat_udp_path = FaultableUdpPath::start_loopback(udp_b_addr)
        .await
        .expect("start faultable UDP path");
    nat_udp_path.set_blackhole(true);

    let mut cfg_a = MeshIcmpTransportConfig::new(key_a, key_b, vip_a, vip_b, e2ee_key);
    cfg_a.direct_peer_addr = Some(nat_udp_path.entry_addr);
    cfg_a.failover_timeout = Duration::from_millis(200);
    cfg_a.direct_upgrade_probe_interval = Duration::from_millis(50);
    cfg_a.direct_upgrade_streak = 2;

    let mut cfg_b = MeshIcmpTransportConfig::new(key_b, key_a, vip_b, vip_a, e2ee_key);
    cfg_b.enable_userspace_self_echo = true;

    let peer_b = MeshIcmpPeer::start(udp_b, rd_b, wr_b, cfg_b)
        .await
        .expect("start peer B");
    let peer_a = MeshIcmpPeer::start(udp_a, rd_a, wr_a, cfg_a)
        .await
        .expect("start peer A");

    // 1. First ping starts on blocked DirectUdp -> MUST auto-failover to TlsRelay within <= 1.5s!
    let p1 = peer_a
        .ping_ipv4(
            vip_b,
            0xA1B2,
            1,
            b"home-wifi-to-5g-cgnat-seq1".to_vec(),
            Duration::from_secs(3),
        )
        .await
        .expect("ping 1 must succeed via automatic TLS relay failover");
    assert_eq!(p1.reply_src_ip, vip_b);
    assert_eq!(p1.reply_dst_ip, vip_a);
    assert_eq!(p1.icmp_id, 0xA1B2);
    assert_eq!(p1.icmp_seq, 1);
    assert_eq!(p1.path_used, MeshIcmpPath::TlsRelay);
    assert!(p1.failover_occurred);
    assert!(p1.checksums_valid);
    assert!(verify_ipv4_icmp_checksums(&p1.raw_reply));
    assert!(p1.payload_matched);
    assert!(
        p1.rtt_ms <= 1_500,
        "failover + ICMP echo RTT must stay <= 1500ms, got {}ms",
        p1.rtt_ms
    );
    assert!(relay.forwarded_packets() >= 2);

    // 2. Subsequent ping immediately uses TlsRelay with zero blackhole
    let p2 = peer_a
        .ping_ipv4(
            vip_b,
            0xA1B2,
            2,
            b"steady-tls-relay-seq2".to_vec(),
            Duration::from_secs(2),
        )
        .await
        .expect("ping 2 via TLS relay");
    assert_eq!(p2.path_used, MeshIcmpPath::TlsRelay);
    assert!(!p2.failover_occurred);
    assert!(p2.checksums_valid && p2.payload_matched);

    // 3. Open UDP hole-punch pinhole -> background probes auto-upgrade back to DirectUdp!
    nat_udp_path.set_blackhole(false);
    let mut upgraded = false;
    for _ in 0..30 {
        let tel = peer_a.telemetry().await.unwrap();
        if tel.active_path == Some(MeshIcmpPath::DirectUdp) && tel.upgrades_to_direct >= 1 {
            upgraded = true;
            break;
        }
        sleep(Duration::from_millis(40)).await;
    }
    assert!(
        upgraded,
        "peer A MUST automatically upgrade from TlsRelay back to DirectUdp once hole-punch succeeds"
    );

    let p3 = peer_a
        .ping_ipv4(
            vip_b,
            0xA1B2,
            3,
            b"upgraded-direct-udp-seq3".to_vec(),
            Duration::from_secs(2),
        )
        .await
        .expect("ping 3 via upgraded direct UDP");
    assert_eq!(p3.path_used, MeshIcmpPath::DirectUdp);
    assert!(!p3.failover_occurred);
    assert!(p3.checksums_valid && p3.payload_matched);

    let tel_a = peer_a.telemetry().await.unwrap();
    assert_eq!(tel_a.failovers_to_relay, 1);
    assert!(tel_a.upgrades_to_direct >= 1);
    assert!(tel_a.last_failover_ms.is_some_and(|ms| ms <= 1_500));

    drop(peer_a);
    drop(peer_b);
    let _ = stop_tx.send(true);
    let _ = relay.join().await;
}

#[tokio::test]
async fn subnet_router_snat_cross_subnet_icmp_echo_reply_e2e() {
    let (cert_der, key_der) = generate_test_tls_cert();
    let (stop_tx, stop_rx) = watch::channel(false);
    let relay = TlsMeshRelayServer::start(
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
        2,
        vec![cert_der.clone()],
        key_der,
        stop_rx,
    )
    .await
    .expect("start live TLS relay");
    let relay_addr = relay.listen_addr();

    let key_a = [0x33u8; 32];
    let key_b = [0x44u8; 32];
    let e2ee_key = [0x88u8; 32];
    let vip_a = Ipv4Addr::new(100, 64, 1, 1);
    let vip_b = Ipv4Addr::new(100, 64, 2, 2);
    let exit_lan_ip = Ipv4Addr::new(192, 168, 55, 1);
    let lan_host_ip = Ipv4Addr::new(192, 168, 55, 10);

    // Live physical LAN target host: knows ONLY 192.168.55.1 (no flx installed, no 100.64/10 route!)
    let lan_host = LanHostIcmpResponder::start_loopback(lan_host_ip, exit_lan_ip)
        .await
        .expect("start LAN host ICMP responder");

    let (rd_a, wr_a) = connect_tls_derp_relay(
        relay_addr,
        "relay.flx.test",
        cert_der.clone(),
        key_a,
        2,
        Duration::from_secs(3),
    )
    .await
    .unwrap();
    let (rd_b, wr_b) = connect_tls_derp_relay(
        relay_addr,
        "relay.flx.test",
        cert_der,
        key_b,
        2,
        Duration::from_secs(3),
    )
    .await
    .unwrap();

    let udp_a = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let udp_b = UdpSocket::bind("127.0.0.1:0").await.unwrap();

    let cfg_a = MeshIcmpTransportConfig::new(key_a, key_b, vip_a, vip_b, e2ee_key);
    let mut cfg_b = MeshIcmpTransportConfig::new(key_b, key_a, vip_b, vip_a, e2ee_key);
    cfg_b.advertised_local_subnets = vec!["192.168.55.0/24".to_string()];
    cfg_b.exit_lan_ip = Some(exit_lan_ip);
    cfg_b.icmp_forwarder = Some(Arc::new(UdpLanIcmpForwarder::new(lan_host.listen_addr)));

    let peer_b = MeshIcmpPeer::start(udp_b, rd_b, wr_b, cfg_b).await.unwrap();
    let peer_a = MeshIcmpPeer::start(udp_a, rd_a, wr_a, cfg_a).await.unwrap();

    // Peer A (100.64.1.1) pings Peer B's advertised physical LAN host (192.168.55.10)!
    for seq in 1..=3u16 {
        let payload = format!("subnet-snat-seq-{seq}").into_bytes();
        let res = peer_a
            .ping_ipv4(
                lan_host_ip,
                0x5544,
                seq,
                payload.clone(),
                Duration::from_secs(3),
            )
            .await
            .expect("subnet router SNAT ICMP ping must succeed");
        assert_eq!(res.reply_src_ip, lan_host_ip);
        assert_eq!(res.reply_dst_ip, vip_a);
        assert_eq!(res.icmp_id, 0x5544);
        assert_eq!(res.icmp_seq, seq);
        assert!(res.checksums_valid);
        assert!(res.payload_matched);

        let parsed = parse_ipv4_icmp_echo(&res.raw_reply).expect("parse reverse-NAT reply");
        assert!(parsed.is_reply());
        assert_eq!(parsed.src_ip, lan_host_ip);
        assert_eq!(parsed.dst_ip, vip_a);
        assert_eq!(parsed.identifier, 0x5544);
        assert_eq!(parsed.payload, payload);
    }

    let tel_b = peer_b.telemetry().await.unwrap();
    assert_eq!(tel_b.snat_forwarded, 3);
    assert_eq!(tel_b.snat_replies, 3);

    drop(peer_a);
    drop(peer_b);
    drop(lan_host);
    let _ = stop_tx.send(true);
    let _ = relay.join().await;
}
