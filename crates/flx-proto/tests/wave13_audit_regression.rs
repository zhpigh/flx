//! Wave 13A Independent Audit Negative-Control Regression Suite (`flx-proto`):
//! - P1-1a: Concurrent `Hysteria2Outbound::connect` calls serialize initial QUIC dial (`auth_ok == 1`)
//!   and never kill each other's active multiplexed streams via `old.close(...)`.
//! - P1-1b: Remote upstream TCP refusal (`status != 0x00`) NEVER tears down the healthy shared
//!   QUIC connection or kills sibling active streams.
//! - P2-1: `UdpFragmentReassembler` cleans up `order` on packet completion (0 unbounded leak,
//!   safe across `u16` `packet_id` wraparound).
//! - P2-2: `Ss2022Server::bind` rejects mismatched PSK lengths fail-closed; `SaltReplayCache`
//!   enforces exact `<= max_entries` capacity without off-by-one growth.

use std::io::ErrorKind;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use flx_core::{Outbound, TargetAddr};
use flx_proto::transport::TlsConfig;
use flx_proto::{
    BrutalConfig, Hysteria2Outbound, Hysteria2Server, Hysteria2UdpPacket, SaltReplayCache,
    Ss2022Cipher, Ss2022Server, UdpFragmentReassembler, sha256_cert_fingerprint_hex,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_echo() -> SocketAddr {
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

fn self_signed_localhost() -> (Vec<u8>, Vec<u8>, String) {
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let der = cert.cert.der().to_vec();
    let pin = sha256_cert_fingerprint_hex(&der);
    (der, cert.signing_key.serialize_der(), pin)
}

#[tokio::test]
async fn regression_p1_1a_hy2_concurrent_connect_deduplicates_and_preserves_all_streams() {
    let echo = spawn_echo().await;
    let (cert_der, key_der, cert_pin) = self_signed_localhost();
    let srv = Hysteria2Server::bind(
        ([127, 0, 0, 1], 0).into(),
        "hy2-concurrent-pw",
        BrutalConfig::default(),
        cert_der,
        key_der,
    )
    .await
    .unwrap();

    let tls = TlsConfig::new("localhost")
        .with_alpn(vec![b"h3".to_vec()])
        .with_cert_sha256_pin(cert_pin);
    let out = Arc::new(Hysteria2Outbound::new(
        "hy2-pool-race",
        srv.listen_addr,
        "hy2-concurrent-pw",
        BrutalConfig::default(),
        tls,
    ));

    // Fire 6 concurrent connects against an initially empty QUIC pool
    let mut handles = Vec::new();
    for i in 0..6u8 {
        let o = Arc::clone(&out);
        handles.push(tokio::spawn(async move {
            let s = o.connect(&TargetAddr::Socket(echo)).await.unwrap();
            (i, s)
        }));
    }
    let mut streams = Vec::new();
    for h in handles {
        streams.push(h.await.unwrap());
    }

    // All 6 streams must remain alive & pass bidirectional traffic AFTER all connects finished
    for (i, mut s) in streams {
        let msg = format!("concurrent-hy2-stream-{i}-alive!");
        s.write_all(msg.as_bytes()).await.unwrap();
        s.flush().await.unwrap();
        let mut got = vec![0u8; msg.len()];
        s.read_exact(&mut got).await.unwrap();
        assert_eq!(got, msg.as_bytes());
    }

    assert_eq!(
        srv.stats.auth_ok.load(Ordering::Relaxed),
        1,
        "concurrent connects must share 1 serialized QUIC handshake, never racing/overwriting"
    );
    assert_eq!(srv.stats.streams_opened.load(Ordering::Relaxed), 6);
    srv.shutdown().await;
}

#[tokio::test]
async fn regression_p1_1b_hy2_target_refusal_never_tears_down_healthy_pooled_tunnel() {
    let echo = spawn_echo().await;
    // Allocate a guaranteed-closed loopback port for remote target refusal (status != 0x00)
    let tmp = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let closed_addr = tmp.local_addr().unwrap();
    drop(tmp);

    let (cert_der, key_der, cert_pin) = self_signed_localhost();
    let srv = Hysteria2Server::bind(
        ([127, 0, 0, 1], 0).into(),
        "hy2-target-refuse-pw",
        BrutalConfig::default(),
        cert_der,
        key_der,
    )
    .await
    .unwrap();

    let tls = TlsConfig::new("localhost")
        .with_alpn(vec![b"h3".to_vec()])
        .with_cert_sha256_pin(cert_pin);
    let out = Hysteria2Outbound::new(
        "hy2-healthy-pool",
        srv.listen_addr,
        "hy2-target-refuse-pw",
        BrutalConfig::default(),
        tls,
    );

    // 1. Establish healthy Stream A on shared QUIC connection
    let mut stream_a = out.connect(&TargetAddr::Socket(echo)).await.unwrap();
    stream_a.write_all(b"before-refuse").await.unwrap();
    let mut got1 = [0u8; 13];
    stream_a.read_exact(&mut got1).await.unwrap();
    assert_eq!(&got1, b"before-refuse");
    assert_eq!(srv.stats.auth_ok.load(Ordering::Relaxed), 1);

    // 2. Dial closed target -> server returns status=0x01 TargetRejected
    assert!(
        out.connect(&TargetAddr::Socket(closed_addr)).await.is_err(),
        "refused target must return Err"
    );

    // 3. Stream A MUST remain alive (healthy QUIC tunnel was NOT torn down!)
    stream_a.write_all(b"still-alive!!").await.unwrap();
    let mut got2 = [0u8; 13];
    stream_a.read_exact(&mut got2).await.unwrap();
    assert_eq!(&got2, b"still-alive!!");

    // 4. Stream C reuses the exact same healthy QUIC connection (auth_ok STILL == 1)
    let mut stream_c = out.connect(&TargetAddr::Socket(echo)).await.unwrap();
    stream_c.write_all(b"reused-conn!").await.unwrap();
    let mut got3 = [0u8; 12];
    stream_c.read_exact(&mut got3).await.unwrap();
    assert_eq!(&got3, b"reused-conn!");
    assert_eq!(
        srv.stats.auth_ok.load(Ordering::Relaxed),
        1,
        "target refusal must NOT reset healthy QUIC pool or trigger redundant /auth"
    );

    drop(stream_a);
    drop(stream_c);
    srv.shutdown().await;
}

#[test]
fn regression_p2_1_udp_fragment_reassembler_order_never_leaks() {
    let mut r = UdpFragmentReassembler::default();
    // 500 completed 2-fragment packets (including repeated packet_ids after wrap)
    for i in 0..500u32 {
        let pid = (i % 64) as u16;
        let f0 = Hysteria2UdpPacket {
            session_id: 1,
            packet_id: pid,
            frag_id: 0,
            frag_count: 2,
            addr: "1.1.1.1:53".into(),
            payload: b"ab".to_vec(),
        };
        let f1 = Hysteria2UdpPacket {
            session_id: 1,
            packet_id: pid,
            frag_id: 1,
            frag_count: 2,
            addr: "1.1.1.1:53".into(),
            payload: b"cd".to_vec(),
        };
        assert!(r.push(f0).is_none());
        let (_, full) = r.push(f1).expect("complete packet");
        assert_eq!(full, b"abcd");
    }
    assert_eq!(r.pending_len(), 0);
    assert_eq!(
        r.order_len(),
        0,
        "completed fragments must be evicted from order index too"
    );

    // 300 incomplete packets must stay strictly capped at 256 in BOTH pending and order
    for pid in 0..300u16 {
        let f0 = Hysteria2UdpPacket {
            session_id: 7,
            packet_id: pid,
            frag_id: 0,
            frag_count: 2,
            addr: "1.1.1.1:53".into(),
            payload: b"partial".to_vec(),
        };
        assert!(r.push(f0).is_none());
    }
    assert_eq!(r.pending_len(), 256);
    assert_eq!(r.order_len(), 256);
}

#[tokio::test]
async fn regression_p2_2_ss2022_server_psk_len_and_replay_cache_exact_cap() {
    let err = Ss2022Server::bind(
        ([127, 0, 0, 1], 0).into(),
        Ss2022Cipher::Blake3Aes256Gcm,
        vec![0x11u8; 16], // wrong length: expects 32
    )
    .await
    .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidInput);

    // SaltReplayCache strictly evicts before inserting when full (never exceeds max_entries)
    let mut cache = SaltReplayCache::new(64);
    for i in 0..100u32 {
        let salt = i.to_be_bytes();
        cache.check_and_insert(&salt, 1_000, 1_000).unwrap();
    }
    // Replaying the most recent salt MUST still be rejected
    assert_eq!(
        cache
            .check_and_insert(&99u32.to_be_bytes(), 1_000, 1_000)
            .unwrap_err()
            .kind(),
        ErrorKind::PermissionDenied
    );
    // Oldest salt (0) was evicted when bounded at 64 entries
    cache
        .check_and_insert(&0u32.to_be_bytes(), 1_000, 1_000)
        .unwrap();
}
