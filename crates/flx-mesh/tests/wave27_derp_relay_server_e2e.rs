//! Wave 27 zero-mock E2E test for the lightweight stateless DERP-equivalent
//! `MeshRelayServer` + `DerpRelayClient` (multi-peer E2EE forwarding, per-IP/per-peer
//! quotas, idle peer reaping, and deadlock-free `watch::Receiver<bool>` shutdown).

use std::time::Duration;

use flx_mesh::{
    DerpClientState, DerpFrame, DerpRelayClient, MeshRelayServer, MeshRelayServerConfig,
};
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio::time::{sleep, timeout};

#[tokio::test]
async fn derp_mesh_relay_server_e2ee_quota_idle_reap_and_graceful_shutdown() {
    let mut cfg = MeshRelayServerConfig::loopback();
    cfg.region_id = 7;
    cfg.max_conns_per_ip = 3;
    cfg.max_packets_per_sec_per_peer = 2;
    cfg.idle_timeout = Duration::from_millis(220);

    let (stop_tx, stop_rx) = watch::channel(false);
    let server = MeshRelayServer::start(cfg, stop_rx)
        .await
        .expect("start derp server");
    let addr = server.listen_addr();

    let key_alice = [1u8; 32];
    let key_bob = [2u8; 32];
    let key_idle = [3u8; 32];
    let e2ee_key = [0xA5u8; 32];

    let mut alice = DerpRelayClient::connect(addr, key_alice, 7, Duration::from_secs(1))
        .await
        .expect("alice connect");
    let mut bob = DerpRelayClient::connect(addr, key_bob, 7, Duration::from_secs(1))
        .await
        .expect("bob connect");
    let _idle_peer = DerpRelayClient::connect(addr, key_idle, 7, Duration::from_secs(1))
        .await
        .expect("idle peer connect");
    assert_eq!(alice.state(), DerpClientState::Ready);
    assert_eq!(alice.server_region_id(), 7);

    // 4th connection from same loopback IP hits `max_conns_per_ip == 3`.
    let _excess = TcpStream::connect(addr).await.expect("tcp connect");
    sleep(Duration::from_millis(40)).await;
    assert!(server.stats().rejected_conn_quota >= 1);

    // E2EE encrypted forwarding Alice -> Bob + keepalive RTT + zero plaintext check.
    let _rtt = alice
        .keepalive(Duration::from_secs(1))
        .await
        .expect("keepalive");
    let secret = b"DERP-ZERO-PLAINTEXT-SECRET-MESSAGE-2026";
    alice
        .send_encrypted(key_bob, &e2ee_key, secret)
        .await
        .expect("send 1");
    let (src, plain) = bob
        .recv_encrypted(&e2ee_key, Duration::from_secs(1))
        .await
        .expect("bob recv 1");
    assert_eq!(src, key_alice);
    assert_eq!(plain, secret);
    let server_seen = server
        .last_forwarded_ciphertext()
        .expect("server saw ciphertext");
    assert!(!server_seen.windows(secret.len()).any(|w| w == secret));

    // Per-peer rate limit (max 2 pps): 2nd succeeds, 3rd triggers QuotaExceeded.
    alice
        .send_encrypted(key_bob, &e2ee_key, b"pkt-2")
        .await
        .unwrap();
    let _ = bob
        .recv_encrypted(&e2ee_key, Duration::from_secs(1))
        .await
        .unwrap();
    alice
        .send_encrypted(key_bob, &e2ee_key, b"pkt-3-throttled")
        .await
        .unwrap();
    let throttled = alice
        .recv_frame(Duration::from_secs(1))
        .await
        .expect("receive QuotaExceeded");
    assert!(matches!(throttled, DerpFrame::QuotaExceeded { .. }));
    assert_eq!(alice.state(), DerpClientState::Throttled);
    assert!(server.stats().dropped_rate_limited >= 1);

    // Idle peer is automatically reaped after `idle_timeout` (220ms).
    sleep(Duration::from_millis(320)).await;
    assert!(
        server.stats().reaped_idle_peers >= 1,
        "idle peer MUST be reaped automatically"
    );

    // Deadlock-free graceful shutdown via watch::Receiver<bool> while clients remain open.
    let _ = stop_tx.send(true);
    timeout(Duration::from_secs(2), server.join())
        .await
        .expect("MeshRelayServer MUST shut down cleanly without deadlock")
        .expect("server join ok");
}
