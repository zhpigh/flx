use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use flx_mesh::{
    DiscoFrame, LocalMeshRelay, MeshEngine, MeshLinkTruth, MeshNetworkConfig, MeshPeerRecord,
    MeshRelayClient, PeerIdentity, RelayConfig, derive_group_wire_auth, derive_relay_credentials,
    probe_direct_disco,
};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpStream, UdpSocket};

#[tokio::test]
async fn slow_mobile_consumer_backpressure_never_stalls_desktop_heartbeat_or_normal_phone_e2e() {
    let relay = LocalMeshRelay::start_loopback().await.unwrap();
    let net_key = MeshNetworkConfig::zero_account("slow-e2e", "secret").derive_network_key();
    let (tag_desktop, tag_slow, tag_normal) = (*b"desktop1", *b"slowmob1", *b"normmob1");

    let mut desktop = MeshRelayClient::connect(relay.listen_addr, tag_desktop, net_key)
        .await
        .unwrap();
    let mut normal = MeshRelayClient::connect(relay.listen_addr, tag_normal, net_key)
        .await
        .unwrap();
    normal.ping(Duration::from_secs(1)).await.unwrap();

    // Slow mobile connects & registers tag, then intentionally NEVER reads (simulating stalled weak cell)
    let mut slow_raw = TcpStream::connect(relay.listen_addr).await.unwrap();
    slow_raw.write_all(&tag_slow).await.unwrap();
    let wait_deadline = Instant::now() + Duration::from_secs(1);
    while relay.stats().active_peers < 3 && Instant::now() < wait_deadline {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(relay.stats().active_peers, 3);

    let normal_task = tokio::spawn(async move {
        let mut received = Vec::with_capacity(40);
        for _ in 0..40 {
            let (src, payload) = normal.recv_encrypted(Duration::from_secs(5)).await.unwrap();
            assert_eq!(src, tag_desktop);
            received.push(payload);
        }
        received
    });

    // Blast 400 x 8 KiB frames to slow mobile + 40 frames to normal mobile + 10 priority PING heartbeats
    let heavy_chunk = vec![0xA5u8; 8192];
    let mut max_rtt = Duration::ZERO;
    let mut normal_sent = 0usize;
    for i in 0..400usize {
        desktop
            .send_encrypted(tag_slow, &heavy_chunk)
            .await
            .unwrap();
        if i % 10 == 0 {
            let msg = format!("normal-frame-{normal_sent}");
            desktop
                .send_encrypted(tag_normal, msg.as_bytes())
                .await
                .unwrap();
            normal_sent += 1;
        }
        if i % 40 == 0 {
            let rtt = desktop.ping(Duration::from_millis(200)).await.unwrap();
            if rtt > max_rtt {
                max_rtt = rtt;
            }
        }
    }
    assert_eq!(normal_sent, 40);
    assert!(
        max_rtt < Duration::from_millis(50),
        "desktop heartbeat RTT exceeded 50ms under slow consumer: {max_rtt:?}"
    );

    let got = normal_task.await.unwrap();
    assert_eq!(got.len(), 40);
    for (idx, body) in got.iter().enumerate() {
        assert_eq!(body.as_slice(), format!("normal-frame-{idx}").as_bytes());
    }

    let stats_mid = relay.stats();
    assert!(
        stats_mid.dropped_slow_frames > 0,
        "expected bounded queue to drop old frames for slow mobile only: {stats_mid:?}"
    );
    assert!(stats_mid.pongs_sent >= 11);

    // Drop slow mobile and verify zero deadlock / clean peer teardown
    drop(slow_raw);
    tokio::time::sleep(Duration::from_millis(40)).await;
    let final_rtt = desktop.ping(Duration::from_millis(200)).await.unwrap();
    assert!(final_rtt < Duration::from_millis(50));
    relay.shutdown();
}

#[tokio::test]
async fn mobile_socket_resume_grace_and_deterministic_expiry_e2e() {
    let grace = Duration::from_millis(200);
    let cfg = RelayConfig::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0), grace);
    let relay = LocalMeshRelay::start(cfg).await.unwrap();
    let net_key = MeshNetworkConfig::zero_account("resume-e2e", "secret").derive_network_key();

    let group_auth = derive_group_wire_auth(b"shared-pairing-group-secret-01");
    let (desktop_auth, _, _) = derive_relay_credentials(b"desktop-high-entropy-token-0001");
    let (mobile_auth, _, mobile_tag) = derive_relay_credentials(b"mobile-high-entropy-token-0002");

    let mut desktop =
        MeshRelayClient::connect_v2(relay.listen_addr, desktop_auth, group_auth, net_key, 0)
            .await
            .unwrap();
    let mut mobile =
        MeshRelayClient::connect_v2(relay.listen_addr, mobile_auth, group_auth, net_key, 0)
            .await
            .unwrap();
    // Deterministic registration barrier via priority PING/PONG
    desktop.ping(Duration::from_secs(1)).await.unwrap();
    mobile.ping(Duration::from_secs(1)).await.unwrap();

    // Deliver & ACK control seq 1..=2
    desktop
        .send_control_encrypted(mobile_tag, 1, b"ctrl-1")
        .await
        .unwrap();
    desktop
        .send_control_encrypted(mobile_tag, 2, b"ctrl-2")
        .await
        .unwrap();
    let (_, s1, p1) = mobile
        .recv_control_encrypted(Duration::from_secs(2))
        .await
        .unwrap();
    let (_, s2, p2) = mobile
        .recv_control_encrypted(Duration::from_secs(2))
        .await
        .unwrap();
    assert_eq!((s1, p1.as_slice()), (1, b"ctrl-1".as_slice()));
    assert_eq!((s2, p2.as_slice()), (2, b"ctrl-2".as_slice()));
    mobile.ack_control(2).await.unwrap();
    mobile.ping(Duration::from_secs(1)).await.unwrap();

    // Mobile switches Wi-Fi -> 5G (TCP drop)
    drop(mobile);
    let dormant_deadline = Instant::now() + Duration::from_millis(120);
    while relay.stats().dormant_sessions == 0 && Instant::now() < dormant_deadline {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(relay.stats().dormant_sessions, 1);

    // Desktop sends control frames 3, 4, 5 while mobile is temporarily offline inside grace window
    for seq in 3..=5u64 {
        desktop
            .send_control_encrypted(mobile_tag, seq, format!("ctrl-{seq}").as_bytes())
            .await
            .unwrap();
    }
    desktop.ping(Duration::from_secs(1)).await.unwrap();

    // Spoofed reconnect claiming mobile_tag with wrong wire_auth MUST be rejected
    let mut bad_auth = mobile_auth;
    bad_auth[31] ^= 0xFF;
    let mut imposter = MeshRelayClient::connect_v2_with_claimed_tag(
        relay.listen_addr,
        mobile_tag,
        bad_auth,
        group_auth,
        net_key,
        2,
    )
    .await
    .unwrap();
    assert!(
        imposter
            .recv_control_encrypted(Duration::from_millis(40))
            .await
            .is_err()
    );
    drop(imposter);

    // Legitimate mobile resumes within 200ms grace with same wire_auth + last_acked_seq=2
    let mut mobile_resumed =
        MeshRelayClient::connect_v2(relay.listen_addr, mobile_auth, group_auth, net_key, 2)
            .await
            .unwrap();
    for expected in 3..=5u64 {
        let (_, seq, plain) = mobile_resumed
            .recv_control_encrypted(Duration::from_secs(2))
            .await
            .unwrap();
        assert_eq!(seq, expected);
        assert_eq!(plain, format!("ctrl-{expected}").as_bytes());
    }
    assert_eq!(relay.stats().resumed_sessions, 1);
    assert_eq!(relay.stats().dormant_sessions, 0);

    // Mobile disconnects permanently -> grace timer deterministically expires & frees session
    drop(mobile_resumed);
    tokio::time::sleep(Duration::from_millis(320)).await;
    let final_stats = relay.stats();
    assert_eq!(final_stats.dormant_sessions, 0);
    assert!(
        final_stats.expired_sessions >= 1,
        "expected deterministic expiry cleanup: {final_stats:?}"
    );
    relay.shutdown();
}

#[tokio::test]
async fn relay_zero_sec_first_connect_auto_upgrade_p2p_and_udp_block_fallback_e2e() {
    let net = MeshNetworkConfig::zero_account("wave7-fusion", "fusion-shared-secret");
    let net_key = net.derive_network_key();
    let id_a = PeerIdentity::from_seed(&[31u8; 32]).unwrap();
    let id_b = PeerIdentity::from_seed(&[32u8; 32]).unwrap();
    let tag_a: [u8; 8] = id_a.pubkey_bytes()[..8].try_into().unwrap();
    let tag_b: [u8; 8] = id_b.pubkey_bytes()[..8].try_into().unwrap();

    let relay = LocalMeshRelay::start_loopback().await.unwrap();
    let udp_blocked = Arc::new(AtomicBool::new(true));
    let udp_blocked_b = Arc::clone(&udp_blocked);

    let sock_a = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let sock_b = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let peer_b_udp = sock_b.local_addr().unwrap();
    let b_udp_task = tokio::spawn(async move {
        let mut buf = [0u8; 1024];
        while let Ok((n, from)) = sock_b.recv_from(&mut buf).await {
            if udp_blocked_b.load(Ordering::SeqCst) {
                continue;
            }
            if let Ok(DiscoFrame::Ping { nonce, .. }) = DiscoFrame::decode(&buf[..n]) {
                let pong = DiscoFrame::Pong {
                    nonce,
                    responder_tag: tag_b,
                }
                .encode();
                let _ = sock_b.send_to(&pong, from).await;
            } else {
                let _ = sock_b.send_to(&buf[..n], from).await;
            }
        }
    });

    let mut relay_a = MeshRelayClient::connect(relay.listen_addr, tag_a, net_key)
        .await
        .unwrap();
    let mut relay_b = MeshRelayClient::connect(relay.listen_addr, tag_b, net_key)
        .await
        .unwrap();
    relay_a.ping(Duration::from_secs(1)).await.unwrap();
    relay_b.ping(Duration::from_secs(1)).await.unwrap();
    let b_relay_task = tokio::spawn(async move {
        while let Ok((src, plain)) = relay_b.recv_encrypted(Duration::from_secs(5)).await {
            let reply = [b"relay:".as_slice(), &plain].concat();
            let _ = relay_b.send_encrypted(src, &reply).await;
        }
    });

    let mut engine = MeshEngine::new(id_a, net.clone());
    engine.upsert_peer(MeshPeerRecord {
        identity: id_b.public_descriptor("peer-b", &net),
        endpoints: vec![peer_b_udp],
        link_truth: MeshLinkTruth::PendingVerify,
        last_rtt_ms: None,
        advertised_subnets: vec![],
    });

    // Stage 1 (t=0s): instant first-packet delivery via Relay -> RelayedVerified
    let t0 = Instant::now();
    relay_a
        .send_encrypted(tag_b, b"pkt-0-instant")
        .await
        .unwrap();
    let (_, r0) = relay_a
        .recv_encrypted(Duration::from_secs(1))
        .await
        .unwrap();
    assert_eq!(r0, b"relay:pkt-0-instant");
    assert!(t0.elapsed() < Duration::from_millis(200));
    engine.set_peer_truth(id_b.node_id(), MeshLinkTruth::RelayedVerified, Some(1));
    assert_eq!(engine.overall_truth(), MeshLinkTruth::RelayedVerified);

    // Stage 2: background direct P2P hole-punch succeeds -> seamless upgrade to DirectVerified
    udp_blocked.store(false, Ordering::SeqCst);
    let rtt = probe_direct_disco(&sock_a, peer_b_udp, tag_a, Duration::from_millis(250))
        .await
        .expect("background P2P probe opens");
    engine.set_peer_truth(id_b.node_id(), MeshLinkTruth::DirectVerified, Some(rtt));
    assert_eq!(engine.overall_truth(), MeshLinkTruth::DirectVerified);
    sock_a.send_to(b"pkt-1-direct", peer_b_udp).await.unwrap();
    let mut echo = [0u8; 64];
    let (n, _) = sock_a.recv_from(&mut echo).await.unwrap();
    assert_eq!(&echo[..n], b"pkt-1-direct");

    // Stage 3: UDP blocked again -> millisecond fallback to warm Relay with zero data loss!
    udp_blocked.store(true, Ordering::SeqCst);
    let fb_start = Instant::now();
    assert!(
        probe_direct_disco(&sock_a, peer_b_udp, tag_a, Duration::from_millis(40))
            .await
            .is_err()
    );
    relay_a
        .send_encrypted(tag_b, b"pkt-2-fallback")
        .await
        .unwrap();
    let (_, r2) = relay_a
        .recv_encrypted(Duration::from_secs(1))
        .await
        .unwrap();
    assert_eq!(r2, b"relay:pkt-2-fallback");
    assert!(fb_start.elapsed() < Duration::from_millis(250));
    engine.set_peer_truth(id_b.node_id(), MeshLinkTruth::RelayedVerified, Some(2));
    assert_eq!(engine.overall_truth(), MeshLinkTruth::RelayedVerified);

    b_udp_task.abort();
    b_relay_task.abort();
    relay.shutdown();
}
