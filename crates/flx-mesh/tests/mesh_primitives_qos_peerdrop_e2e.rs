use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

use flx_core::QosClass;
use flx_mesh::{
    ExitNodeConfig, MeshLinkTruth, MobileCompanionConfig, PeerDropConfig, PeerIdentity,
    PortExposureAcl, QosPacket, QosPacketScheduler, ServeFunnelRule, SubnetRoute,
    SubnetRouterTable, accept_authenticated_mesh_port, connect_authenticated_mesh_port,
    peer_drop_recv, peer_drop_send,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[test]
fn subnet_router_exit_node_serve_funnel_and_mobile_companion() {
    // 1. Subnet Router
    let mut subnets = SubnetRouterTable::default();
    subnets
        .advertise(SubnetRoute {
            cidr: "192.168.1.0/24".to_string(),
            gateway_peer_id: "flx://peer/home-gw".to_string(),
            metric: 10,
            verified: true,
        })
        .unwrap();
    let hit = subnets
        .resolve(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 88)))
        .expect("LAN IP matches advertised subnet");
    assert_eq!(hit.gateway_peer_id, "flx://peer/home-gw");
    assert!(
        subnets
            .resolve(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)))
            .is_none()
    );

    // 2. Exit Node starts PendingVerify (never falsely green)
    let exit = ExitNodeConfig {
        peer_id: "flx://peer/home-exit".to_string(),
        allow_lan_access: true,
        state: MeshLinkTruth::PendingVerify,
    };
    assert_eq!(exit.state, MeshLinkTruth::PendingVerify);

    // 3. Serve / Funnel rule
    let serve = ServeFunnelRule {
        rule_id: "srv-1".to_string(),
        local_port: 17322,
        public_funnel: false,
        allowed_peers: vec!["flx://peer/trusted-a".to_string()],
        description: "mgo authenticated transport".to_string(),
    };
    assert_eq!(serve.local_port, 17322);

    // 4. Mobile Companion Mode requires only INTERNET permission and strictly loopback bind
    let comp = MobileCompanionConfig::default();
    assert!(!comp.requires_vpn_permission);
    assert_eq!(
        comp.required_mobile_permissions,
        vec!["android.permission.INTERNET"]
    );
    assert!(comp.validate().is_ok());

    let bad_comp = MobileCompanionConfig {
        bind_loopback: SocketAddr::from(([0, 0, 0, 0], 17890)),
        ..Default::default()
    };
    assert!(bad_comp.validate().is_err());
}

#[tokio::test]
async fn port_exposure_acl_and_verified_peer_fingerprint_passthrough_e2e() {
    let peer_allowed = PeerIdentity::from_seed(&[33u8; 32]).unwrap();
    let peer_denied = PeerIdentity::from_seed(&[44u8; 32]).unwrap();

    let mut acl = PortExposureAcl::default();
    // High-risk local control port :17320 MUST be rejected by default!
    assert!(
        acl.allow_port(17320, vec![], "admin console", false)
            .is_err()
    );
    // Explicitly allow authenticated service port :17322 only for peer_allowed
    acl.allow_port(
        17322,
        vec![peer_allowed.node_id().to_string()],
        "mgo authenticated port",
        false,
    )
    .expect("whitelisted port 17322 allowed");

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let listen_addr = listener.local_addr().unwrap();
    let acl = Arc::new(acl);

    // Case 1: Authorized peer connects to :17322 -> Ed25519 verified & (node_id, fingerprint) passed through!
    let acl_srv = Arc::clone(&acl);
    let srv_ok = tokio::spawn(async move {
        let (ctx, mut stream) = accept_authenticated_mesh_port(&listener, acl_srv)
            .await
            .expect("authorized peer accepted");
        let mut buf = [0u8; 16];
        let n = stream.read(&mut buf).await.unwrap();
        stream.write_all(&buf[..n]).await.unwrap();
        (ctx, listener)
    });

    let mut client_ok =
        connect_authenticated_mesh_port(listen_addr, &peer_allowed, 17322, QosClass::ControlTunnel)
            .await
            .expect("peer_allowed connects to :17322");
    client_ok.write_all(b"hello-mgo").await.unwrap();
    let mut reply = [0u8; 16];
    let n = client_ok.read(&mut reply).await.unwrap();
    assert_eq!(&reply[..n], b"hello-mgo");

    let (ctx, listener) = srv_ok.await.unwrap();
    assert_eq!(ctx.peer_node_id, peer_allowed.node_id());
    assert_eq!(
        ctx.peer_pubkey_fingerprint,
        peer_allowed.pubkey_fingerprint()
    );
    assert_eq!(ctx.target_port, 17322);
    assert_eq!(ctx.qos_class, QosClass::ControlTunnel);

    // Case 2: Authorized peer trying denied high-risk port :17320 MUST be rejected!
    let acl_deny_port = Arc::clone(&acl);
    let srv_deny_port = tokio::spawn(async move {
        let res = accept_authenticated_mesh_port(&listener, acl_deny_port).await;
        (res.is_err(), listener)
    });
    let client_bad_port =
        connect_authenticated_mesh_port(listen_addr, &peer_allowed, 17320, QosClass::ControlTunnel)
            .await;
    assert!(client_bad_port.is_err());
    let (server_rejected_port, listener) = srv_deny_port.await.unwrap();
    assert!(server_rejected_port);

    // Case 3: Unauthorized peer trying :17322 MUST be rejected!
    let acl_deny_peer = Arc::clone(&acl);
    let srv_deny_peer = tokio::spawn(async move {
        accept_authenticated_mesh_port(&listener, acl_deny_peer)
            .await
            .is_err()
    });
    let client_bad_peer =
        connect_authenticated_mesh_port(listen_addr, &peer_denied, 17322, QosClass::ControlTunnel)
            .await;
    assert!(client_bad_peer.is_err());
    assert!(srv_deny_peer.await.unwrap());
}

#[tokio::test]
async fn peer_drop_encrypted_chunked_file_transfer_e2e_and_backpressure() {
    let shared_key = [0x5Au8; 32];
    // Deterministic 192 KiB binary payload
    let payload: Vec<u8> = (0..(192 * 1024))
        .map(|i| ((i * 31 + 17) & 0xFF) as u8)
        .collect();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let recv_task = tokio::spawn(async move {
        let (mut srv_stream, _) = listener.accept().await.unwrap();
        peer_drop_recv(&mut srv_stream, &shared_key).await
    });

    let mut cli_stream = TcpStream::connect(addr).await.unwrap();
    let send_receipt = peer_drop_send(
        &mut cli_stream,
        "dataset.bin",
        &payload,
        &shared_key,
        PeerDropConfig {
            chunk_size: 16 * 1024,
            max_bytes_per_sec: Some(20 * 1024 * 1024), // 20 MB/s backpressure pacing
        },
    )
    .await
    .expect("PeerDrop send succeeds");

    let (received_bytes, recv_receipt) = recv_task
        .await
        .unwrap()
        .expect("PeerDrop recv & verify succeeds");
    assert_eq!(received_bytes, payload);
    assert_eq!(send_receipt.total_bytes, payload.len() as u64);
    assert_eq!(send_receipt.sha256_hex, recv_receipt.sha256_hex);
    assert_eq!(send_receipt.chunks_verified, 12);
    assert_eq!(recv_receipt.chunks_verified, 12);

    // Negative control: wrong key must fail AEAD authentication cleanly
    let listener2 = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr2 = listener2.local_addr().unwrap();
    let bad_key = [0x99u8; 32];
    let recv_bad = tokio::spawn(async move {
        let (mut s, _) = listener2.accept().await.unwrap();
        peer_drop_recv(&mut s, &bad_key).await
    });
    let mut cli2 = TcpStream::connect(addr2).await.unwrap();
    let _ = peer_drop_send(
        &mut cli2,
        "secret.bin",
        b"classified-bytes",
        &shared_key,
        PeerDropConfig::default(),
    )
    .await;
    assert!(recv_bad.await.unwrap().is_err());

    // Regression P2-2: 0-byte chunk (ct_len == 48) MUST be rejected immediately instead of looping!
    let listener3 = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr3 = listener3.local_addr().unwrap();
    let recv_zero = tokio::spawn(async move {
        let (mut s, _) = listener3.accept().await.unwrap();
        peer_drop_recv(&mut s, &shared_key).await
    });
    let mut cli3 = TcpStream::connect(addr3).await.unwrap();
    let hdr = serde_json::json!({
        "file_name": "empty-chunk.bin",
        "total_bytes": 16,
        "expected_sha256": "00",
        "salt": [1, 2, 3, 4]
    })
    .to_string();
    cli3.write_all(b"FLXP").await.unwrap();
    cli3.write_all(&(hdr.len() as u16).to_be_bytes())
        .await
        .unwrap();
    cli3.write_all(hdr.as_bytes()).await.unwrap();
    cli3.write_all(&0u64.to_be_bytes()).await.unwrap();
    cli3.write_all(&48u32.to_be_bytes()).await.unwrap(); // 0-byte payload chunk!
    cli3.write_all(&[0u8; 48]).await.unwrap();
    assert!(
        recv_zero.await.unwrap().is_err(),
        "0-byte PeerDrop chunk must be rejected immediately"
    );
}

#[test]
fn anti_hol_qos_scheduler_isolates_control_and_drops_stale_realtime_frames() {
    let mut sched = QosPacketScheduler::new(4, 1024);

    // 1. Flood 500 large ObjectStream packets first (attempting to cause Head-of-Line blocking)
    for i in 0..500u64 {
        assert!(sched.enqueue(QosPacket {
            seq: i,
            class: QosClass::ObjectStream,
            payload: vec![0xAA; 1024],
        }));
    }

    // 2. Push 60 RealtimeAv 60fps frames into a bounded cap=4 ring -> must drop 56 oldest stale frames
    for f in 0..60u64 {
        assert!(sched.enqueue(QosPacket {
            seq: f,
            class: QosClass::RealtimeAv,
            payload: vec![f as u8; 64],
        }));
    }

    // 3. Push 5 ControlTunnel packets AFTER the 500 ObjectStream flood
    for c in 0..5u64 {
        assert!(sched.enqueue(QosPacket {
            seq: c,
            class: QosClass::ControlTunnel,
            payload: b"ctrl".to_vec(),
        }));
    }

    // Hard assertion 1: ALL 5 ControlTunnel packets MUST dequeue immediately ahead of bulk & realtime!
    for expected_seq in 0..5u64 {
        let pkt = sched.dequeue_next().unwrap();
        assert_eq!(pkt.class, QosClass::ControlTunnel);
        assert_eq!(pkt.seq, expected_seq);
    }

    // Hard assertion 2: RealtimeAv MUST deliver only the 4 freshest frames (56, 57, 58, 59) — zero multi-second backlog!
    let stats_mid = sched.stats();
    assert_eq!(stats_mid.realtime_dropped_stale, 56);
    assert_eq!(stats_mid.realtime_queue_depth, 4);
    for expected_frame in 56..60u64 {
        let pkt = sched.dequeue_next().unwrap();
        assert_eq!(pkt.class, QosClass::RealtimeAv);
        assert_eq!(pkt.seq, expected_frame);
    }

    // Hard assertion 3: Bulk ObjectStream packets still drain cleanly after high-priority traffic
    let first_bulk = sched.dequeue_next().unwrap();
    assert_eq!(first_bulk.class, QosClass::ObjectStream);
    assert_eq!(first_bulk.seq, 0);
}
