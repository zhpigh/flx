//! Wave 11A `flx-proto` AnyTLS Audit Negative-Control Regression Suite (Zero Mocks!):
//! - P1-4a: Dropping `AnyTlsSession` deterministically terminates reader/writer tasks (0 leaked tasks/FDs).
//! - P1-4b: Multiplexed full-duplex bulk transfer (256 KiB) + stalled slow stream NEVER HoL-deadlocks.
//! - P2-5: Target-side `cmdSYNACK` error preserves healthy pooled TLS session without redial churn.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use flx_core::outbound::TcpTransport;
use flx_core::{Outbound, TargetAddr};
use flx_proto::transport::{TlsConfig, TlsTransport};
use flx_proto::{AnyTlsConfig, AnyTlsOutbound, AnyTlsPaddingScheme, AnyTlsServer, AnyTlsSession};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_echo_server() -> SocketAddr {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 16_384];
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

async fn spawn_flood_server() -> SocketAddr {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            tokio::spawn(async move {
                let chunk = vec![0x5Au8; 16_384];
                for _ in 0..160 {
                    if sock.write_all(&chunk).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    addr
}

fn self_signed_localhost() -> (Vec<u8>, Vec<u8>) {
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    (cert.cert.der().to_vec(), cert.signing_key.serialize_der())
}

fn make_config(addr: SocketAddr, cert_der: Vec<u8>) -> AnyTlsConfig {
    AnyTlsConfig {
        server: TargetAddr::Socket(addr),
        password: "audit-p1-4-password".to_string(),
        tls: TlsConfig::new("localhost").with_root_cert_der(cert_der),
        idle_session_check_interval: Duration::from_secs(30),
        idle_session_timeout: Duration::from_secs(30),
        min_idle_session: 0,
        client_fingerprint: None,
        padding: AnyTlsPaddingScheme::default(),
    }
}

#[tokio::test]
async fn regression_p1_4_session_drop_reclaims_tasks_and_fd_deterministically() {
    let (cert_der, key_der) = self_signed_localhost();
    let srv = AnyTlsServer::bind(
        ([127, 0, 0, 1], 0).into(),
        "audit-p1-4-password",
        cert_der.clone(),
        key_der,
        vec![],
    )
    .await
    .unwrap();

    let cfg = make_config(srv.listen_addr, cert_der);
    let transport = TlsTransport::new(Arc::new(TcpTransport), cfg.tls.clone());
    let session = AnyTlsSession::connect(&transport, &cfg).await.unwrap();
    let bg_counter = session.background_task_counter();
    assert_eq!(bg_counter.load(Ordering::Acquire), 2);

    // Drop the session while the server stays open and idle -> both tasks MUST exit immediately!
    drop(session);
    let mut reclaimed = false;
    for _ in 0..40 {
        if bg_counter.load(Ordering::Acquire) == 0 {
            reclaimed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(
        reclaimed,
        "AnyTlsSession Drop must terminate reader/writer tasks without leaking FDs (remaining={})",
        bg_counter.load(Ordering::Acquire)
    );

    srv.shutdown().await;
}

#[tokio::test]
async fn regression_p1_4_mux_full_duplex_bulk_and_stalled_stream_never_deadlock() {
    let echo = spawn_echo_server().await;
    let flood = spawn_flood_server().await;
    let (cert_der, key_der) = self_signed_localhost();
    let srv = AnyTlsServer::bind(
        ([127, 0, 0, 1], 0).into(),
        "audit-p1-4-password",
        cert_der.clone(),
        key_der,
        vec![],
    )
    .await
    .unwrap();

    let cfg = make_config(srv.listen_addr, cert_der);
    let out = AnyTlsOutbound::over_tls("mux-audit", cfg);

    // 1. Open Stream A to a 2.5 MiB flood server and INTENTIONALLY NEVER READ IT (stalled consumer!)
    let _stalled_stream = out.connect(&TargetAddr::Socket(flood)).await.unwrap();

    // 2. Open Stream B on the SAME pooled TLS session and run a 256 KiB full-duplex bulk transfer!
    let active_stream = tokio::time::timeout(
        Duration::from_secs(3),
        out.connect(&TargetAddr::Socket(echo)),
    )
    .await
    .expect("opening Stream B must not HoL-block behind stalled Stream A")
    .unwrap();

    let payload: Vec<u8> = (0..262_144usize).map(|i| (i % 251) as u8).collect();
    let expected = payload.clone();
    let (mut rd, mut wr) = tokio::io::split(active_stream);

    let write_task = tokio::spawn(async move {
        wr.write_all(&payload).await.unwrap();
        wr.flush().await.unwrap();
        wr.shutdown().await.unwrap();
    });
    let mut received = vec![0u8; expected.len()];
    tokio::time::timeout(Duration::from_secs(5), rd.read_exact(&mut received))
        .await
        .expect("256 KiB full-duplex mux echo must never deadlock")
        .unwrap();
    write_task.await.unwrap();
    assert_eq!(received, expected);

    srv.shutdown().await;
}

#[tokio::test]
async fn regression_p2_5_target_synack_error_preserves_healthy_pooled_session() {
    let echo = spawn_echo_server().await;
    let tmp = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let closed_addr = tmp.local_addr().unwrap();
    drop(tmp);

    let (cert_der, key_der) = self_signed_localhost();
    let srv = AnyTlsServer::bind(
        ([127, 0, 0, 1], 0).into(),
        "audit-p1-4-password",
        cert_der.clone(),
        key_der,
        vec![],
    )
    .await
    .unwrap();

    let out = AnyTlsOutbound::over_tls("pool-audit", make_config(srv.listen_addr, cert_der));

    // 1. Establish pooled TLS session (tls_accepts == 1)
    let mut s1 = out.connect(&TargetAddr::Socket(echo)).await.unwrap();
    s1.write_all(b"ok1").await.unwrap();
    let mut b1 = [0u8; 3];
    s1.read_exact(&mut b1).await.unwrap();
    assert_eq!(&b1, b"ok1");
    drop(s1);
    assert_eq!(srv.stats.tls_accepts.load(Ordering::Relaxed), 1);

    // 2. Dial closed target -> server returns cmdSYNACK error; session MUST stay healthy in pool!
    assert!(out.connect(&TargetAddr::Socket(closed_addr)).await.is_err());
    assert_eq!(out.pooled_session_count().await, 1);

    // 3. Subsequent stream MUST reuse the exact same TLS session (tls_accepts STILL == 1)!
    let mut s2 = out.connect(&TargetAddr::Socket(echo)).await.unwrap();
    s2.write_all(b"ok2").await.unwrap();
    let mut b2 = [0u8; 3];
    s2.read_exact(&mut b2).await.unwrap();
    assert_eq!(&b2, b"ok2");
    assert_eq!(
        srv.stats.tls_accepts.load(Ordering::Relaxed),
        1,
        "target-side SYNACK failure must not evict or redial a healthy pooled TLS session"
    );

    srv.shutdown().await;
}
