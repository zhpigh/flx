//! Wave 27 security audit zero-mock negative regression suite (`flx-mesh`):
//! - P0-2 & P2-5: DERP unauthenticated hijack blocked, stalled-socket <500ms shutdown, KeepAlive throttle
//! - P0-3: PeerAssistedRelayNode unauthenticated/replayed/spoofed/reflected UDP hijack blocked
//! - P2-1 & P2-2: SubnetRouteGuard roaming/FakeIP/status_snapshot, MagicDNS QR=1/TLD/IP conflict

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use flx_mesh::{
    DerpFrame, DerpRelayClient, MagicDnsResolver, MeshEngine, MeshRelayServer,
    MeshRelayServerConfig, PeerAssistedRelayNode, PeerIdentity, PeerRelayConfig, PeerRelayEnvelope,
    SubnetApprovalState, SubnetRouteGuard, build_dns_query_packet, encode_peer_relay_register,
};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpStream, UdpSocket};
use tokio::sync::watch;
use tokio::time::{sleep, timeout};

#[tokio::test]
async fn p0_2_and_p2_5_derp_hijack_blocked_stalled_shutdown_fast_and_keepalive_throttled() {
    let mut cfg = MeshRelayServerConfig::loopback();
    cfg.max_packets_per_sec_per_peer = 2;
    cfg.require_self_signed_peer_key = true;
    let (stop_tx, stop_rx) = watch::channel(false);
    let server = MeshRelayServer::start(cfg, stop_rx).await.unwrap();
    let addr = server.listen_addr();

    let alice_id = PeerIdentity::generate().unwrap();
    let bob_id = PeerIdentity::generate().unwrap();
    let alice_key: [u8; 32] = alice_id.pubkey_bytes().try_into().unwrap();
    let e2ee = [0x42u8; 32];

    let mut alice =
        DerpRelayClient::connect_with_identity(addr, &alice_id, 1, Duration::from_secs(1))
            .await
            .unwrap();
    let mut bob = DerpRelayClient::connect_with_identity(addr, &bob_id, 1, Duration::from_secs(1))
        .await
        .unwrap();

    // 1. Raw unauthenticated DerpFrame::Register trying to hijack alice MUST be rejected
    let mut raw = TcpStream::connect(addr).await.unwrap();
    let unauth = DerpFrame::Register {
        peer_key: alice_key,
        region_id: 1,
    }
    .encode()
    .unwrap();
    let _ = raw.write_all(&unauth).await;
    assert!(
        DerpRelayClient::connect(addr, alice_key, 1, Duration::from_millis(500))
            .await
            .is_err()
    );

    // Legitimate Alice & Bob still forward E2EE traffic uninterrupted!
    bob.send_encrypted(alice_key, &e2ee, b"still-alive")
        .await
        .unwrap();
    let (_, msg) = alice
        .recv_encrypted(&e2ee, Duration::from_secs(1))
        .await
        .unwrap();
    assert_eq!(msg, b"still-alive");

    // 2. P2-5: Rapid KeepAlive flood MUST be rate-limited (max_packets=2 -> 3rd triggers QuotaExceeded)
    assert!(alice.keepalive(Duration::from_secs(1)).await.is_ok());
    assert!(alice.keepalive(Duration::from_secs(1)).await.is_ok());
    assert!(alice.keepalive(Duration::from_secs(1)).await.is_err());
    assert!(server.stats().dropped_rate_limited >= 1);

    // 3. Stalled peer with unread outbound buffer MUST NOT deadlock shutdown (< 500ms)
    for _ in 0..8 {
        let _ = bob.send_raw_ciphertext(alice_key, vec![0xAA; 16_384]).await;
    }
    let t0 = Instant::now();
    let _ = stop_tx.send(true);
    timeout(Duration::from_millis(500), server.join())
        .await
        .expect("DERP server shutdown MUST finish < 500ms even with stalled reader")
        .unwrap();
    assert!(t0.elapsed() < Duration::from_millis(500));
}

#[tokio::test]
async fn p0_3_peer_relay_blocks_unauth_hijack_replay_spoofed_data_and_reflection() {
    let tag_a = *b"PEERA_01";
    let tag_b = *b"PEERB_02";
    let key_a = [0x11u8; 32];
    let key_b = [0x22u8; 32];
    let allowed = BTreeMap::from([(tag_a, key_a), (tag_b, key_b)]);
    let (stop_tx, stop_rx) = watch::channel(false);
    let node = PeerAssistedRelayNode::start(PeerRelayConfig::default(), allowed, stop_rx)
        .await
        .unwrap();
    let addr = node.listen_addr();

    let sock_a = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let sock_b = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let sock_evil = UdpSocket::bind("127.0.0.1:0").await.unwrap();

    let reg_a = encode_peer_relay_register(tag_a, &key_a, [1; 12]);
    let reg_b = encode_peer_relay_register(tag_b, &key_b, [2; 12]);
    sock_a.send_to(&reg_a, addr).await.unwrap();
    sock_b.send_to(&reg_b, addr).await.unwrap();
    let mut ack = [0u8; 32];
    let _ = timeout(Duration::from_secs(1), sock_a.recv_from(&mut ack))
        .await
        .unwrap()
        .unwrap();
    let _ = timeout(Duration::from_secs(1), sock_b.recv_from(&mut ack))
        .await
        .unwrap()
        .unwrap();

    // 1. Legacy 14-byte unauth FLXPRR hijack, forged MAC, and replayed reg_a from evil MUST fail
    let mut legacy_unauth = [0u8; 14];
    legacy_unauth[0..6].copy_from_slice(b"FLXPRR");
    legacy_unauth[6..14].copy_from_slice(&tag_a);
    sock_evil.send_to(&legacy_unauth, addr).await.unwrap();
    sock_evil
        .send_to(
            &encode_peer_relay_register(tag_a, &[0xFF; 32], [9; 12]),
            addr,
        )
        .await
        .unwrap();
    sock_evil.send_to(&reg_a, addr).await.unwrap();

    // 2. Spoofed FLXPR1 from evil claiming src_tag = tag_a MUST NOT hijack tag_a endpoint
    let e2ee = [0x77u8; 32];
    let spoofed = PeerRelayEnvelope::seal_e2ee(tag_a, tag_b, &e2ee, [5; 12], b"spoof").unwrap();
    sock_evil
        .send_to(&spoofed.encode().unwrap(), addr)
        .await
        .unwrap();

    // 3. Reflection packet (src_tag == dst_tag) MUST be dropped
    let mut refl = spoofed.encode().unwrap();
    refl[14..22].copy_from_slice(&tag_a);
    sock_a.send_to(&refl, addr).await.unwrap();

    sleep(Duration::from_millis(40)).await;
    assert!(node.stats().dropped_untrusted >= 4);
    assert_eq!(node.stats().packets_forwarded, 0);

    // 4. Legitimate B -> A still reaches real sock_a (not sock_evil!)
    let legit = PeerRelayEnvelope::seal_e2ee(tag_b, tag_a, &e2ee, [6; 12], b"legit").unwrap();
    sock_b
        .send_to(&legit.encode().unwrap(), addr)
        .await
        .unwrap();
    let mut rx = [0u8; 256];
    let (n, _) = timeout(Duration::from_secs(1), sock_a.recv_from(&mut rx))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        PeerRelayEnvelope::decode(&rx[..n])
            .unwrap()
            .open_e2ee(tag_a, &e2ee)
            .unwrap(),
        b"legit"
    );

    let _ = stop_tx.send(true);
    let _ = node.join().await;
}

#[test]
fn p2_1_and_p2_2_subnet_guard_and_magic_dns_hardening() {
    // P2-1: SubnetRouteGuard roaming overlap, Fake-IP/0.0.0.0/8/::ffff forbidden, status_snapshot wired
    let mut guard = SubnetRouteGuard::new("local");
    guard.set_peer_trusted("gw1", true);
    let gw_ip = IpAddr::V4(Ipv4Addr::new(100, 64, 0, 2));
    for bad in ["198.18.0.0/15", "0.0.0.0/8", "::ffff:0:0/96"] {
        assert!(
            guard.advertise_route("gw1", gw_ip, bad, 10, 1).is_err(),
            "forbidden CIDR {bad}"
        );
    }
    guard
        .advertise_route("gw1", gw_ip, "10.50.0.0/16", 10, 1)
        .unwrap();
    guard.approve_route("gw1", "10.50.0.0/16", 2).unwrap();
    assert!(
        guard
            .lookup(IpAddr::V4(Ipv4Addr::new(10, 50, 1, 1)))
            .is_some()
    );
    guard.add_local_subnet("10.50.0.0/16").unwrap();
    assert!(
        guard
            .lookup(IpAddr::V4(Ipv4Addr::new(10, 50, 1, 1)))
            .is_none()
    );
    assert_eq!(guard.list_all()[0].state, SubnetApprovalState::Revoked);

    let mut engine = MeshEngine::default();
    engine.subnet_guard.set_peer_trusted("gw2", true);
    engine
        .subnet_guard
        .advertise_route("gw2", gw_ip, "10.60.0.0/16", 10, 1)
        .unwrap();
    engine
        .subnet_guard
        .approve_route("gw2", "10.60.0.0/16", 2)
        .unwrap();
    assert!(
        engine
            .status_snapshot()
            .subnet_routes
            .iter()
            .any(|r| r.cidr == "10.60.0.0/16")
    );

    // P2-2: MagicDns QR=1 rejection, >63B TLD fallback, IP conflict rejection
    let mut dns = MagicDnsResolver::with_tld("a".repeat(70));
    assert_eq!(dns.tld(), "flx");
    dns.register_trusted_peer("p1", "mac", Ipv4Addr::new(100, 64, 1, 1), true)
        .unwrap();
    assert!(
        dns.register_trusted_peer("p2", "phone", Ipv4Addr::new(100, 64, 1, 1), true)
            .is_err()
    );
    let mut qr1_pkt = build_dns_query_packet(1, "mac.flx", 1);
    qr1_pkt[2] |= 0x80;
    assert!(dns.answer_dns_packet(&qr1_pkt).is_err());
}
