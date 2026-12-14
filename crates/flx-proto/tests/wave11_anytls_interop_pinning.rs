//! Wave 11A Production AnyTLS Interop & Leaf-Cert SHA-256 Pinning Regression Suite (Zero Mocks!):
//! 1. Camouflaged SNI (`ixigua.com`) + ALPN `h2` + matching leaf cert SHA-256 `fingerprint` -> 100% connects.
//! 2. 1-byte tampered `fingerprint` -> fail-closed rejection (never connects).
//! 3. Malformed `fingerprint` (empty / short / non-hex) -> fail-closed explicit error.
//! 4. Real AnyTLS v1 server (no `cmdServerSettings`, no `cmdSYNACK`) -> smooth v1/v2 auto-negotiation.
//! 5. Stale peer-closed pooled TLS session -> immediate redial on very first subsequent request.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use flx_core::{Outbound, OutboundNode, OutboundProtocol, TargetAddr};
use flx_proto::addr::read_socks5_addr;
use flx_proto::anytls_wire::{
    AnyTlsCommand, AnyTlsFrame, anytls_password_hash, constant_time_eq_32, read_anytls_handshake,
};
use flx_proto::transport::build_tls_server_config;
use flx_proto::{
    AnyTlsOutbound, AnyTlsServer, parse_sha256_fingerprint, sha256_cert_fingerprint_hex,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;

async fn spawn_echo_server() -> SocketAddr {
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

fn self_signed_for_san(san: &str) -> (Vec<u8>, Vec<u8>) {
    let cert = rcgen::generate_simple_self_signed(vec![san.to_string()]).unwrap();
    (cert.cert.der().to_vec(), cert.signing_key.serialize_der())
}

fn format_colon_uppercase(hex64: &str) -> String {
    hex64
        .as_bytes()
        .chunks(2)
        .map(|c| std::str::from_utf8(c).unwrap().to_ascii_uppercase())
        .collect::<Vec<_>>()
        .join(":")
}

async fn assert_echo(mut stream: flx_core::outbound::BoxedStream, msg: &[u8]) {
    stream.write_all(msg).await.unwrap();
    let mut got = vec![0u8; msg.len()];
    stream.read_exact(&mut got).await.unwrap();
    assert_eq!(got.as_slice(), msg);
}

fn make_prod_anytls_node(
    name: &str,
    port: u16,
    password: &str,
    sni: &str,
    alpn: &str,
    fingerprint: Option<&str>,
) -> OutboundNode {
    let mut opts = BTreeMap::from([
        ("sni".into(), sni.into()),
        ("alpn".into(), alpn.into()),
        ("client-fingerprint".into(), "chrome".into()),
        ("idle-session-check-interval".into(), "30".into()),
        ("idle-session-timeout".into(), "30".into()),
        ("min-idle-session".into(), "0".into()),
    ]);
    if let Some(fp) = fingerprint {
        opts.insert("fingerprint".into(), fp.into());
    }
    OutboundNode::new(
        name,
        OutboundProtocol::AnyTls,
        "127.0.0.1",
        port,
        Some(password.into()),
        opts,
    )
}

#[tokio::test]
async fn pinned_cert_with_camouflaged_sni_and_alpn_h2_connects_end_to_end() {
    let echo = spawn_echo_server().await;
    // Leaf cert has unrelated SAN and is self-signed (not trusted by WebPKI, does not match SNI `ixigua.com`).
    let (cert_der, key_der) = self_signed_for_san("edge-internal.invalid");
    let fp_lower = sha256_cert_fingerprint_hex(&cert_der);
    let fp_colon_upper = format_colon_uppercase(&fp_lower);
    assert_eq!(
        parse_sha256_fingerprint(&fp_lower).unwrap(),
        parse_sha256_fingerprint(&fp_colon_upper).unwrap()
    );

    let srv = AnyTlsServer::bind(
        ([127, 0, 0, 1], 0).into(),
        "prod-pin-pw",
        cert_der,
        key_der,
        vec![b"h2".to_vec()],
    )
    .await
    .unwrap();

    // Test both lowercase 64-hex and uppercase colon-separated formats with camouflaged SNI + ALPN h2.
    for (idx, fp) in [fp_lower.as_str(), fp_colon_upper.as_str()]
        .iter()
        .enumerate()
    {
        let node = make_prod_anytls_node(
            &format!("HK-Pin-{idx}"),
            srv.listen_addr.port(),
            "prod-pin-pw",
            "ixigua.com",
            "h2",
            Some(fp),
        );
        let out = AnyTlsOutbound::from_node(&node);
        let stream = out
            .connect(&TargetAddr::Socket(echo))
            .await
            .expect("pinned self-signed leaf cert with camouflaged SNI must succeed");
        assert_echo(stream, format!("pinned-h2-ok-{idx}").as_bytes()).await;
    }

    assert_eq!(srv.stats.auth_ok.load(Ordering::Relaxed), 2);
    srv.shutdown().await;
}

#[tokio::test]
async fn tampered_one_byte_fingerprint_fails_closed() {
    let echo = spawn_echo_server().await;
    let (cert_der, key_der) = self_signed_for_san("edge-internal.invalid");
    let mut fp_tampered = sha256_cert_fingerprint_hex(&cert_der);
    // Flip 1 byte (first two hex chars) of the SHA-256 leaf fingerprint.
    let flipped = if fp_tampered.starts_with("00") {
        "ff"
    } else {
        "00"
    };
    fp_tampered.replace_range(0..2, flipped);

    let srv = AnyTlsServer::bind(
        ([127, 0, 0, 1], 0).into(),
        "prod-pin-pw",
        cert_der,
        key_der,
        vec![b"h2".to_vec()],
    )
    .await
    .unwrap();

    let node = make_prod_anytls_node(
        "HK-Tampered-Pin",
        srv.listen_addr.port(),
        "prod-pin-pw",
        "ixigua.com",
        "h2",
        Some(&fp_tampered),
    );
    let out = AnyTlsOutbound::from_node(&node);
    let err = match out.connect(&TargetAddr::Socket(echo)).await {
        Ok(_) => panic!("1-byte tampered leaf fingerprint MUST fail closed"),
        Err(e) => e,
    };
    assert!(
        err.to_string().to_ascii_lowercase().contains("tls")
            || err.to_string().to_ascii_lowercase().contains("cert")
            || err.to_string().to_ascii_lowercase().contains("pin")
            || err.to_string().to_ascii_lowercase().contains("handshake"),
        "expected TLS pin failure error, got: {err}"
    );
    assert_eq!(
        srv.stats.auth_ok.load(Ordering::Relaxed),
        0,
        "server must never receive AnyTLS auth bytes when leaf cert pin mismatches"
    );
    srv.shutdown().await;
}

#[tokio::test]
async fn malformed_fingerprint_fails_closed_explicitly() {
    let echo = spawn_echo_server().await;
    let (cert_der, key_der) = self_signed_for_san("localhost");
    let srv = AnyTlsServer::bind(
        ([127, 0, 0, 1], 0).into(),
        "prod-pin-pw",
        cert_der,
        key_der,
        vec![],
    )
    .await
    .unwrap();

    for bad_fp in [
        "",
        "   ",
        "deadbeef",
        "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz",
        "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcde",
    ] {
        assert!(
            parse_sha256_fingerprint(bad_fp).is_err(),
            "malformed fingerprint `{bad_fp}` must be rejected by parser"
        );
        let node = make_prod_anytls_node(
            "HK-BadFp",
            srv.listen_addr.port(),
            "prod-pin-pw",
            "localhost",
            "h2",
            Some(bad_fp),
        );
        let out = AnyTlsOutbound::from_node(&node);
        let res = out.connect(&TargetAddr::Socket(echo)).await;
        assert!(
            res.is_err(),
            "malformed fingerprint `{bad_fp}` must fail closed on connect"
        );
    }
    assert_eq!(srv.stats.auth_ok.load(Ordering::Relaxed), 0);
    srv.shutdown().await;
}

#[tokio::test]
async fn anytls_v1_server_without_server_settings_or_synack_interops_cleanly() {
    let echo = spawn_echo_server().await;
    let (cert_der, key_der) = self_signed_for_san("edge-v1.invalid");
    let fp = sha256_cert_fingerprint_hex(&cert_der);

    let srv = AnyTlsServer::bind_v1(
        ([127, 0, 0, 1], 0).into(),
        "v1-compat-pw",
        cert_der,
        key_der,
        vec![b"h2".to_vec()],
    )
    .await
    .unwrap();

    let node = make_prod_anytls_node(
        "JP-AnyTLS-v1",
        srv.listen_addr.port(),
        "v1-compat-pw",
        "example.com",
        "h2",
        Some(&fp),
    );
    let out = AnyTlsOutbound::from_node(&node);

    // Stream 1: must NOT stall for 10s SYNACK timeout on a v1 server!
    let t0 = Instant::now();
    let s1 = tokio::time::timeout(
        Duration::from_secs(2),
        out.connect(&TargetAddr::Socket(echo)),
    )
    .await
    .expect("AnyTLS v1 first stream must complete well before 10s SYNACK timeout")
    .unwrap();
    assert_echo(s1, b"hello-v1-first").await;
    assert!(t0.elapsed() < Duration::from_secs(2));

    // Stream 2 on the same pooled session: v1 is cached, so it opens near-instantly!
    let t1 = Instant::now();
    let s2 = out.connect(&TargetAddr::Socket(echo)).await.unwrap();
    assert_echo(s2, b"hello-v1-second").await;
    assert!(t1.elapsed() < Duration::from_millis(250));
    assert_eq!(srv.stats.tls_accepts.load(Ordering::Relaxed), 1);
    assert_eq!(srv.stats.streams_opened.load(Ordering::Relaxed), 2);

    srv.shutdown().await;
}

#[tokio::test]
async fn stale_peer_closed_pooled_session_redials_immediately_on_first_request() {
    let echo = spawn_echo_server().await;
    let (cert_der, key_der) = self_signed_for_san("edge-stale.invalid");
    let fp = sha256_cert_fingerprint_hex(&cert_der);
    let expected_hash = anytls_password_hash("stale-pool-pw");

    let server_cfg =
        build_tls_server_config(vec![cert_der], key_der, vec![b"h2".to_vec()]).unwrap();
    let acceptor = TlsAcceptor::from(Arc::new(server_cfg));
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let listen_addr = listener.local_addr().unwrap();
    let conn_count = Arc::new(AtomicUsize::new(0));
    let conn_count_srv = Arc::clone(&conn_count);

    // Real local TLS server: conn #1 serves stream #1 then abruptly drops TLS when stream #2 SYN
    // arrives (exact race where peer idle-closes a pooled session mid-SYNACK); conn #2 serves cleanly.
    let srv_task = tokio::spawn(async move {
        for _ in 0..2 {
            let Ok((tcp, _)) = listener.accept().await else {
                break;
            };
            let idx = conn_count_srv.fetch_add(1, Ordering::SeqCst);
            let acc = acceptor.clone();
            tokio::spawn(async move {
                let Ok(mut tls) = acc.accept(tcp).await else {
                    return;
                };
                let Ok((hash, _)) = read_anytls_handshake(&mut tls).await else {
                    return;
                };
                if !constant_time_eq_32(&hash, &expected_hash) {
                    return;
                }
                let mut syn_seen = 0usize;
                loop {
                    let Ok(frame) = AnyTlsFrame::read_from(&mut tls).await else {
                        break;
                    };
                    match frame.cmd {
                        AnyTlsCommand::Settings => {
                            let _ = AnyTlsFrame::server_settings(&[("v", "2")])
                                .write_to(&mut tls)
                                .await;
                            let _ = tls.flush().await;
                        }
                        AnyTlsCommand::Syn => {
                            syn_seen += 1;
                            if idx == 0 && syn_seen == 2 {
                                // Drop stale pooled TLS connection right as stream #2 SYN arrives!
                                let _ = tls.shutdown().await;
                                break;
                            }
                            let sid = frame.stream_id;
                            let Ok(psh) = AnyTlsFrame::read_from(&mut tls).await else {
                                break;
                            };
                            let mut cur = std::io::Cursor::new(psh.data);
                            let _ = read_socks5_addr(&mut cur).await;
                            let _ = AnyTlsFrame::syn_ack(sid, None).write_to(&mut tls).await;
                            let _ = tls.flush().await;
                        }
                        AnyTlsCommand::Psh => {
                            let _ = AnyTlsFrame::psh(frame.stream_id, frame.data)
                                .write_to(&mut tls)
                                .await;
                            let _ = tls.flush().await;
                        }
                        AnyTlsCommand::Fin | AnyTlsCommand::Waste => {}
                        _ => {}
                    }
                }
            });
        }
    });

    let node = make_prod_anytls_node(
        "SG-StalePool",
        listen_addr.port(),
        "stale-pool-pw",
        "ixigua.com",
        "h2",
        Some(&fp),
    );
    let out = AnyTlsOutbound::from_node(&node);

    // 1. First request establishes pooled TLS conn #1.
    assert_echo(
        out.connect(&TargetAddr::Socket(echo)).await.unwrap(),
        b"req-1",
    )
    .await;
    assert_eq!(out.pooled_session_count().await, 1);

    // 2. Second request hits stale conn #1 (which drops mid-SYNACK) -> MUST auto-redial conn #2
    //    and succeed on the VERY FIRST attempt!
    let s2 = out
        .connect(&TargetAddr::Socket(echo))
        .await
        .expect("stale peer-closed pooled session must redial immediately on first request");
    assert_echo(s2, b"req-2").await;
    assert_eq!(conn_count.load(Ordering::SeqCst), 2);

    srv_task.abort();
}
