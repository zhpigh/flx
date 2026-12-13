use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_core::{Outbound, TargetAddr, Transport};
use flx_proto::transport::{
    ECH_VERSION_DRAFT13_RFC, EchCipherSuite, EchConfig, TlsConfig, TlsFragmentConfig,
    TlsFragmentStream, TlsFragmentTransport, TlsTransport, build_tls_server_config,
    encode_ech_config_list, parse_ech_config_list, parse_ech_config_list_base64,
};
use flx_proto::{AeadCipher, ShadowsocksOutbound, ShadowsocksServer};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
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

fn generate_self_signed_localhost() -> (Vec<u8>, Vec<u8>) {
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    (cert.cert.der().to_vec(), cert.signing_key.serialize_der())
}

#[tokio::test]
async fn shadowsocks_aead_dual_mode_eager_and_lazy_resp_salt_no_deadlock() {
    let echo_addr = spawn_echo_server().await;
    let target = TargetAddr::Socket(echo_addr);

    for cipher in [
        AeadCipher::Aes128Gcm,
        AeadCipher::Aes256Gcm,
        AeadCipher::ChaCha20Poly1305,
    ] {
        for lazy in [false, true] {
            let srv = ShadowsocksServer::bind_with_mode(
                ([127, 0, 0, 1], 0).into(),
                cipher,
                "wave6-interop-pw",
                lazy,
            )
            .await
            .unwrap();
            let out = ShadowsocksOutbound::new(
                "ss-dual",
                TargetAddr::Socket(srv.listen_addr),
                cipher,
                "wave6-interop-pw",
            );
            // connect() MUST return promptly without blocking for resp_salt even in lazy mode
            let mut stream = tokio::time::timeout(Duration::from_secs(2), out.connect(&target))
                .await
                .expect("connect must not deadlock waiting for resp_salt")
                .unwrap();

            for round in 0..3 {
                let msg = format!("ss-interop-cipher-{cipher:?}-lazy-{lazy}-round-{round}");
                stream.write_all(msg.as_bytes()).await.unwrap();
                stream.flush().await.unwrap();
                let mut got = vec![0u8; msg.len()];
                tokio::time::timeout(Duration::from_secs(2), stream.read_exact(&mut got))
                    .await
                    .expect("echo read timed out")
                    .unwrap();
                assert_eq!(got, msg.as_bytes());
            }
            drop(stream);
            srv.shutdown().await;
        }
    }
}

#[tokio::test]
async fn tls_clienthello_fragment_real_loopback_and_non_tls_passthrough() {
    // 1. Verify synthetic TLS ClientHello (0x16 0x03 0x01 ...) arrives in multiple small fragments
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();

    let mut client_hello = vec![0x16, 0x03, 0x01, 0x00, 0xC8, 0x01];
    client_hello.extend((0u8..199).map(|i| i.wrapping_mul(7).wrapping_add(3)));
    let expected = client_hello.clone();

    let recv_task = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut chunk_sizes = Vec::new();
        let mut reassembled = Vec::new();
        let mut buf = [0u8; 512];
        while reassembled.len() < expected.len() {
            let n = sock.read(&mut buf).await.unwrap();
            if n == 0 {
                break;
            }
            chunk_sizes.push(n);
            reassembled.extend_from_slice(&buf[..n]);
        }
        (chunk_sizes, reassembled)
    });

    let tcp = TcpStream::connect(addr).await.unwrap();
    let _ = tcp.set_nodelay(true);
    let mut frag_stream = TlsFragmentStream::new(tcp, TlsFragmentConfig::new(16, 32, 12));
    frag_stream.write_all(&client_hello).await.unwrap();
    frag_stream.flush().await.unwrap();

    let (chunk_sizes, reassembled) = recv_task.await.unwrap();
    assert_eq!(reassembled, client_hello);
    assert!(
        chunk_sizes.len() >= 3,
        "expected ClientHello to arrive in >= 3 fragments, got {chunk_sizes:?}"
    );
    assert!(
        chunk_sizes[0] <= 32,
        "first fragment should be <= 32 bytes, got {}",
        chunk_sizes[0]
    );

    // 2. Verify non-TLS traffic passes through with zero fragmentation delay
    let listener2 = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr2 = listener2.local_addr().unwrap();
    let plain_payload = b"GET /plain-http-no-tls HTTP/1.1\r\nHost: localhost\r\n\r\n";
    let srv2 = tokio::spawn(async move {
        let (mut sock, _) = listener2.accept().await.unwrap();
        let mut got = vec![0u8; plain_payload.len()];
        sock.read_exact(&mut got).await.unwrap();
        got
    });
    let tcp2 = TcpStream::connect(addr2).await.unwrap();
    let mut non_tls_stream = TlsFragmentStream::new(tcp2, TlsFragmentConfig::new(8, 12, 200));
    let t0 = Instant::now();
    non_tls_stream.write_all(plain_payload).await.unwrap();
    non_tls_stream.flush().await.unwrap();
    let elapsed = t0.elapsed();
    let got2 = srv2.await.unwrap();
    assert_eq!(&got2, plain_payload);
    assert!(
        elapsed < Duration::from_millis(150),
        "non-TLS write must not incur fragment delay, took {elapsed:?}"
    );

    // 3. Verify REAL tokio-rustls TLS handshake works transparently over TlsFragmentTransport
    let (cert_der, key_der) = generate_self_signed_localhost();
    let tls_srv_cfg = build_tls_server_config(vec![cert_der.clone()], key_der, vec![]).unwrap();
    let acceptor = TlsAcceptor::from(Arc::new(tls_srv_cfg));
    let tls_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let tls_addr = tls_listener.local_addr().unwrap();
    let tls_srv = tokio::spawn(async move {
        let (sock, _) = tls_listener.accept().await.unwrap();
        let mut tls = acceptor.accept(sock).await.unwrap();
        let mut buf = [0u8; 16];
        tls.read_exact(&mut buf).await.unwrap();
        tls.write_all(&buf).await.unwrap();
        tls.flush().await.unwrap();
    });
    let frag_t = Arc::new(TlsFragmentTransport::over_tcp(TlsFragmentConfig::new(
        16, 40, 2,
    )));
    let tls_t = TlsTransport::new(
        frag_t,
        TlsConfig::new("localhost").with_root_cert_der(cert_der),
    );
    let mut stream = tls_t.dial(&TargetAddr::Socket(tls_addr)).await.unwrap();
    stream.write_all(b"frag-tls-1234567").await.unwrap();
    stream.flush().await.unwrap();
    let mut echoed = [0u8; 16];
    stream.read_exact(&mut echoed).await.unwrap();
    assert_eq!(&echoed, b"frag-tls-1234567");
    tls_srv.await.unwrap();
}

#[test]
fn rfc9460_ech_config_list_roundtrip_and_malformed_negative_controls() {
    let cfg = EchConfig {
        version: ECH_VERSION_DRAFT13_RFC,
        config_id: 7,
        kem_id: 0x0020, // DHKEM(X25519, HKDF-SHA256)
        public_key: vec![0xAA; 32],
        cipher_suites: vec![
            EchCipherSuite {
                kdf_id: 0x0001,
                aead_id: 0x0001,
            },
            EchCipherSuite {
                kdf_id: 0x0001,
                aead_id: 0x0003,
            },
        ],
        maximum_name_length: 64,
        public_name: "cloudflare-ech.com".to_string(),
        extensions: vec![0x00, 0x01],
    };
    let wire = encode_ech_config_list(std::slice::from_ref(&cfg)).unwrap();
    let decoded = parse_ech_config_list(&wire).unwrap();
    assert_eq!(decoded, vec![cfg.clone()]);

    let b64 = STANDARD.encode(&wire);
    let decoded_b64 = parse_ech_config_list_base64(&b64).unwrap();
    assert_eq!(decoded_b64, vec![cfg]);

    // Negative controls: truncated, length mismatch, oversized, bad cipher_suites mod 4, invalid UTF-8
    for bad in [
        vec![],
        vec![0x00],
        vec![0x00, 0x00],
        vec![0xFF, 0xFF, 0x01, 0x02],
        vec![0x00, 0x04, 0xfe, 0x0d, 0x00, 0x20],
        vec![0x00, 0x08, 0xfe, 0x0d, 0x00, 0x04, 0x01, 0x00, 0x20, 0x00],
    ] {
        assert!(parse_ech_config_list(&bad).is_err());
    }
    assert!(parse_ech_config_list_base64("!!!not-base64!!!").is_err());
}
