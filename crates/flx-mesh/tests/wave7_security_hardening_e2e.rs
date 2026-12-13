use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use flx_mesh::{
    LocalMeshRelay, MeshNetworkConfig, MeshRelayClient, RelayConfig, derive_group_wire_auth,
    derive_pair_fingerprint, derive_relay_credentials,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;

fn lo_cfg(grace: Duration) -> RelayConfig {
    RelayConfig::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0), grace)
}

#[tokio::test]
async fn p1_1_session_cap_resume_byte_cap_and_slowloris_timeouts() {
    // 1. max_sessions & max_active_peers cap + resume_cache byte cap
    let mut cfg = lo_cfg(Duration::from_secs(5));
    cfg.max_active_peers = 2;
    cfg.max_sessions = 2;
    cfg.resume_cache_max_bytes = 256;
    cfg.global_resume_cache_max_bytes = 256;
    cfg.per_sender_cache_max_bytes = 256;
    cfg.handshake_timeout = Duration::from_millis(80);
    cfg.frame_body_timeout = Duration::from_millis(80);

    let relay = LocalMeshRelay::start(cfg).await.unwrap();
    let net_key = MeshNetworkConfig::zero_account("p1-1", "secret").derive_network_key();
    let grp = derive_group_wire_auth(b"grp-p1-1");
    let (a1, _, _) = derive_relay_credentials(b"token-peer-1-entropy");
    let (a2, _, tag2) = derive_relay_credentials(b"token-peer-2-entropy");
    let (a3, _, _) = derive_relay_credentials(b"token-peer-3-entropy");

    let mut c1 = MeshRelayClient::connect_v2(relay.listen_addr, a1, grp, net_key, 0)
        .await
        .unwrap();
    let mut c2 = MeshRelayClient::connect_v2(relay.listen_addr, a2, grp, net_key, 0)
        .await
        .unwrap();
    c1.ping(Duration::from_secs(1)).await.unwrap();
    c2.ping(Duration::from_secs(1)).await.unwrap();
    assert_eq!(relay.stats().total_sessions, 2);

    // Peer 3 exceeds max_sessions=2 -> rejected immediately
    let mut c3 = MeshRelayClient::connect_v2(relay.listen_addr, a3, grp, net_key, 0)
        .await
        .unwrap();
    assert!(c3.ping(Duration::from_millis(120)).await.is_err());
    assert!(relay.stats().rejected_connections >= 1);
    assert_eq!(relay.stats().total_sessions, 2);

    // Peer 2 becomes dormant (still counts against max_sessions=2) -> Peer 3 still rejected
    drop(c2);
    let dl = Instant::now() + Duration::from_millis(200);
    while relay.stats().dormant_sessions == 0 && Instant::now() < dl {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let mut c3_again = MeshRelayClient::connect_v2(relay.listen_addr, a3, grp, net_key, 0)
        .await
        .unwrap();
    assert!(c3_again.ping(Duration::from_millis(120)).await.is_err());
    assert_eq!(relay.stats().total_sessions, 2);

    // Blast 20 x 100-byte FLXC frames to dormant Peer 2 -> resume cache byte cap <= 256 strictly held!
    let payload = vec![0x5Au8; 100];
    for seq in 1..=20u64 {
        c1.send_control_encrypted(tag2, seq, &payload)
            .await
            .unwrap();
    }
    c1.ping(Duration::from_secs(1)).await.unwrap();
    let st = relay.stats();
    assert!(
        st.cached_resume_bytes > 0 && st.cached_resume_bytes <= 256,
        "bytes={st:?}"
    );

    // 2. Slowloris handshake & frame-body read timeouts (dedicated relay so max_sessions never interferes)
    drop(c1);
    relay.shutdown_graceful().await;

    let mut slow_cfg = lo_cfg(Duration::from_secs(5));
    slow_cfg.handshake_timeout = Duration::from_millis(80);
    slow_cfg.frame_body_timeout = Duration::from_millis(80);
    let slow_relay = LocalMeshRelay::start(slow_cfg).await.unwrap();

    // 2a. Slowloris handshake timeout: connect and send nothing -> server closes after ~80ms
    let t_hs = Instant::now();
    let mut slow_hs = TcpStream::connect(slow_relay.listen_addr).await.unwrap();
    let mut b = [0u8; 1];
    let hs_res = timeout(Duration::from_millis(400), slow_hs.read(&mut b))
        .await
        .expect("handshake timeout should close socket");
    assert!(
        matches!(hs_res, Ok(0))
            || hs_res
                .as_ref()
                .is_err_and(|e| e.kind() == ErrorKind::ConnectionReset),
        "unexpected handshake timeout result: {hs_res:?}"
    );
    assert!(t_hs.elapsed() >= Duration::from_millis(60));
    assert!(slow_relay.stats().rejected_connections >= 1);

    // 2b. Slowloris frame body timeout: handshake admitted, then partial body stalls -> closes after ~80ms
    let mut slow_body = TcpStream::connect(slow_relay.listen_addr).await.unwrap();
    slow_body.write_all(b"slowbdy1").await.unwrap();
    let admit_dl = Instant::now() + Duration::from_millis(200);
    while slow_relay.stats().active_peers == 0 && Instant::now() < admit_dl {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(slow_relay.stats().active_peers, 1);

    let t_body = Instant::now();
    slow_body.write_all(&100u32.to_be_bytes()).await.unwrap();
    slow_body.write_all(&[0xAA, 0xBB]).await.unwrap();
    let body_res = timeout(Duration::from_millis(400), slow_body.read(&mut b))
        .await
        .expect("frame body timeout should close socket");
    assert!(
        matches!(body_res, Ok(0))
            || body_res
                .as_ref()
                .is_err_and(|e| e.kind() == ErrorKind::ConnectionReset),
        "unexpected frame body timeout result: {body_res:?}"
    );
    assert!(t_body.elapsed() >= Duration::from_millis(60));
    let drop_dl = Instant::now() + Duration::from_millis(200);
    while slow_relay.stats().active_peers > 0 && Instant::now() < drop_dl {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(slow_relay.stats().active_peers, 0);

    slow_relay.shutdown_graceful().await;
}

#[tokio::test]
async fn p1_2_pass_the_hash_fingerprint_and_server_verifier_cannot_hijack_session() {
    let relay = LocalMeshRelay::start(lo_cfg(Duration::from_secs(5)))
        .await
        .unwrap();
    let net_key = MeshNetworkConfig::zero_account("p1-2", "secret").derive_network_key();
    let raw_token = b"victim-secret-pairing-token-256b";
    let display_fp = derive_pair_fingerprint(raw_token);
    let (wire_auth, server_verifier, victim_tag) = derive_relay_credentials(raw_token);
    let grp = derive_group_wire_auth(b"victim-group");

    let mut victim = MeshRelayClient::connect_v2(relay.listen_addr, wire_auth, grp, net_key, 0)
        .await
        .unwrap();
    victim.ping(Duration::from_secs(1)).await.unwrap();

    // Attack 1: Pass display token_fingerprint (from `pair inspect` / logs) to connect_v2
    let mut atk_fp = MeshRelayClient::connect_v2_with_claimed_tag(
        relay.listen_addr,
        victim_tag,
        display_fp,
        grp,
        net_key,
        0,
    )
    .await
    .unwrap();
    assert!(atk_fp.ping(Duration::from_millis(120)).await.is_err());

    // Attack 2: Pass server RAM `server_verifier` directly to connect_v2
    let mut atk_ver = MeshRelayClient::connect_v2_with_claimed_tag(
        relay.listen_addr,
        victim_tag,
        server_verifier,
        grp,
        net_key,
        0,
    )
    .await
    .unwrap();
    assert!(atk_ver.ping(Duration::from_millis(120)).await.is_err());

    // Victim's existing active session MUST remain unbroken (prev.peer_stop NEVER triggered!)
    victim
        .ping(Duration::from_millis(200))
        .await
        .expect("victim session must survive failed hijack attempts");
    assert!(relay.stats().rejected_connections >= 2);
    relay.shutdown_graceful().await;
}

#[tokio::test]
async fn p1_3_aead_reflection_redirect_superseded_ack_and_flxc_eviction_guards() {
    let net_key = MeshNetworkConfig::zero_account("p1-3", "secret").derive_network_key();

    // 1. Malicious relay reflecting own frame or redirecting another peer's frame MUST fail PermissionDenied
    let evil = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let evil_addr = evil.local_addr().unwrap();
    let (tag_a, tag_b, tag_c) = (*b"peera001", *b"peerb001", *b"peerc001");
    let evil_task = tokio::spawn(async move {
        let (mut s_a, _) = evil.accept().await.unwrap();
        let mut hs = [0u8; 8];
        s_a.read_exact(&mut hs).await.unwrap();
        let mut len_b = [0u8; 4];
        s_a.read_exact(&mut len_b).await.unwrap();
        let n = u32::from_be_bytes(len_b) as usize;
        let mut body = vec![0u8; n];
        s_a.read_exact(&mut body).await.unwrap();
        // Reflect/redirect that exact ciphertext right back to sender A AND to innocent peer C!
        s_a.write_all(&len_b).await.unwrap();
        s_a.write_all(&body).await.unwrap();

        let (mut s_c, _) = evil.accept().await.unwrap();
        s_c.read_exact(&mut hs).await.unwrap();
        s_c.write_all(&len_b).await.unwrap();
        s_c.write_all(&body).await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
    });

    let mut client_a = MeshRelayClient::connect(evil_addr, tag_a, net_key)
        .await
        .unwrap();
    // Send frame with dst=tag_a, src=tag_a (self-reflection) -> MUST be rejected!
    client_a
        .send_encrypted(tag_a, b"self-reflect")
        .await
        .unwrap();
    let reflect_err = client_a
        .recv_encrypted(Duration::from_secs(1))
        .await
        .unwrap_err();
    assert_eq!(reflect_err.kind(), ErrorKind::PermissionDenied);

    // Redirected frame (dst=tag_a delivered to client_c whose my_tag=tag_c) -> MUST be rejected!
    let mut client_c = MeshRelayClient::connect(evil_addr, tag_c, net_key)
        .await
        .unwrap();
    let redirect_err = client_c
        .recv_encrypted(Duration::from_secs(1))
        .await
        .unwrap_err();
    assert_eq!(redirect_err.kind(), ErrorKind::PermissionDenied);
    let _ = evil_task.await;
    let _ = tag_b;

    // 2. Superseded old connection sending FLXA(999) CANNOT wipe new session's resume cache,
    //    AND unrelated sender in different group CANNOT poison/evict dormant victim's FLXC cache!
    let relay = LocalMeshRelay::start(lo_cfg(Duration::from_secs(5)))
        .await
        .unwrap();
    let grp_legit = derive_group_wire_auth(b"legit-pair-group");
    let grp_stranger = derive_group_wire_auth(b"stranger-attacker-group");
    let (desk_auth, _, _) = derive_relay_credentials(b"desk-token-legit-01");
    let (mob_auth, _, mob_tag) = derive_relay_credentials(b"mob-token-legit-02");
    let (atk_auth, _, _) = derive_relay_credentials(b"stranger-token-03");

    let mut desk = MeshRelayClient::connect_v2(relay.listen_addr, desk_auth, grp_legit, net_key, 0)
        .await
        .unwrap();
    let mut mob_old =
        MeshRelayClient::connect_v2(relay.listen_addr, mob_auth, grp_legit, net_key, 0)
            .await
            .unwrap();
    let mut stranger =
        MeshRelayClient::connect_v2(relay.listen_addr, atk_auth, grp_stranger, net_key, 0)
            .await
            .unwrap();
    desk.ping(Duration::from_secs(1)).await.unwrap();
    mob_old.ping(Duration::from_secs(1)).await.unwrap();
    stranger.ping(Duration::from_secs(1)).await.unwrap();

    // New mobile connection legitimately supersedes mob_old
    let mut mob_new =
        MeshRelayClient::connect_v2(relay.listen_addr, mob_auth, grp_legit, net_key, 0)
            .await
            .unwrap();
    mob_new.ping(Duration::from_secs(1)).await.unwrap();

    // Desktop sends ctrl-1; superseded mob_old tries to send FLXA(999) to wipe cache!
    desk.send_control_encrypted(mob_tag, 1, b"legit-ctrl-1")
        .await
        .unwrap();
    let _ = mob_old.ack_control(999).await;
    tokio::time::sleep(Duration::from_millis(30)).await;
    // Superseded mob_old's read loop must already be terminated (ping fails)
    assert!(mob_old.ping(Duration::from_millis(120)).await.is_err());

    // mob_new drops (dormant) WITHOUT acking ctrl-1; desk sends ctrl-2; stranger floods 64 FLXC frames!
    drop(mob_new);
    let dl = Instant::now() + Duration::from_millis(200);
    while relay.stats().dormant_sessions == 0 && Instant::now() < dl {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    desk.send_control_encrypted(mob_tag, 2, b"legit-ctrl-2")
        .await
        .unwrap();
    for seq in 10..74u64 {
        stranger
            .send_control_encrypted(mob_tag, seq, b"evil-evict")
            .await
            .unwrap();
    }
    desk.ping(Duration::from_secs(1)).await.unwrap();
    stranger.ping(Duration::from_secs(1)).await.unwrap();

    // Mobile resumes with last_acked_seq=0 -> MUST still receive BOTH legit ctrl-1 and ctrl-2 intact!
    let mut mob_resumed =
        MeshRelayClient::connect_v2(relay.listen_addr, mob_auth, grp_legit, net_key, 0)
            .await
            .unwrap();
    let (_, s1, p1) = mob_resumed
        .recv_control_encrypted(Duration::from_secs(1))
        .await
        .unwrap();
    let (_, s2, p2) = mob_resumed
        .recv_control_encrypted(Duration::from_secs(1))
        .await
        .unwrap();
    assert_eq!((s1, p1.as_slice()), (1, b"legit-ctrl-1".as_slice()));
    assert_eq!((s2, p2.as_slice()), (2, b"legit-ctrl-2".as_slice()));
    // No stranger-injected control frames queued after ctrl-2
    assert!(
        mob_resumed
            .recv_control_encrypted(Duration::from_millis(60))
            .await
            .is_err()
    );
    relay.shutdown_graceful().await;
}
