//! Wave 12A Zero-Mock Multi-Protocol Data-Plane E2E Suite (`DialerRegistry`):
//! 1. Trojan over TLS (`PinnedCertVerifier` + ALPN + SNI): positive echo + wrong password + bad cert pin.
//! 2. VLESS v0 over TLS (`PinnedCertVerifier`) & TCP: positive echo + wrong UUID + malformed UUID fail-closed.
//! 3. Shadowsocks AEAD (`aes-256-gcm` & `chacha20-ietf-poly1305`): positive echo + wrong password +
//!    bit-flipped ciphertext AEAD auth failure + unsupported cipher fail-closed.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::time::Duration;

use flx_core::{OutboundDialer, OutboundNode, OutboundProtocol, TargetAddr};
use flx_proto::ss_aead::{AeadCipher, ShadowsocksAeadServer, parse_ss_aead_cipher};
use flx_proto::{
    ShadowsocksDialer, TrojanServer, VlessDialer, VlessServer, global_dialer_registry, parse_uuid,
    sha256_cert_fingerprint_hex,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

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
async fn e2e_1_trojan_tls_pinned_alpn_forwarding_and_negative_controls() {
    let echo = spawn_echo().await;
    let (cert_der, key_der, cert_pin) = self_signed_localhost();
    let srv = TrojanServer::bind_with_upstream_override(
        ([127, 0, 0, 1], 0).into(),
        "trojan-wave12-secret",
        cert_der,
        key_der,
        vec![b"h2".to_vec()],
        Some(echo),
    )
    .await
    .unwrap();

    let mut opts = BTreeMap::new();
    opts.insert("sni".into(), "localhost".into());
    opts.insert("alpn".into(), "h2".into());
    opts.insert("cert_sha256_pin".into(), cert_pin);
    let node = OutboundNode::new(
        "US-Trojan-01",
        OutboundProtocol::Trojan,
        "127.0.0.1",
        srv.listen_addr.port(),
        Some("trojan-wave12-secret".into()),
        opts.clone(),
    );

    // 1. Positive control through DialerRegistry (PinnedCertVerifier + ALPN h2)
    let target = TargetAddr::Domain("echo.trojan.test".into(), 443);
    let out = global_dialer_registry().build_outbound(&node);
    assert_eq!(out.protocol(), OutboundProtocol::Trojan);
    let mut stream = out.connect(&target).await.unwrap();
    let msg = b"wave12-trojan-tls-pinned-ok!";
    stream.write_all(msg).await.unwrap();
    stream.flush().await.unwrap();
    let mut got = vec![0u8; msg.len()];
    stream.read_exact(&mut got).await.unwrap();
    assert_eq!(&got, msg);
    drop(stream);
    assert_eq!(srv.stats.auth_ok.load(Ordering::Relaxed), 1);
    assert_eq!(srv.stats.streams_opened.load(Ordering::Relaxed), 1);

    // 2. Negative control: wrong password MUST be rejected by TrojanServer
    let bad_pw_node = OutboundNode::new(
        "US-Trojan-BadPw",
        OutboundProtocol::Trojan,
        "127.0.0.1",
        srv.listen_addr.port(),
        Some("wrong-trojan-pass".into()),
        opts.clone(),
    );
    let mut bad_s = global_dialer_registry()
        .build_outbound(&bad_pw_node)
        .connect(&target)
        .await
        .unwrap();
    let _ = bad_s.write_all(b"should-reject").await;
    let mut probe = [0u8; 13];
    let rd = tokio::time::timeout(Duration::from_secs(2), bad_s.read_exact(&mut probe)).await;
    assert!(
        matches!(rd, Ok(Err(_))),
        "wrong Trojan password must fail/EOF, got: {rd:?}"
    );
    assert!(srv.stats.auth_failed.load(Ordering::Relaxed) >= 1);
    assert_eq!(srv.stats.streams_opened.load(Ordering::Relaxed), 1);

    // 3. Negative control: mismatched SHA-256 cert pin MUST fail TLS handshake before auth
    let mut bad_pin_opts = opts;
    bad_pin_opts.insert("cert_sha256_pin".into(), "0".repeat(64));
    let bad_pin_node = OutboundNode::new(
        "US-Trojan-BadPin",
        OutboundProtocol::Trojan,
        "127.0.0.1",
        srv.listen_addr.port(),
        Some("trojan-wave12-secret".into()),
        bad_pin_opts,
    );
    assert!(
        global_dialer_registry()
            .build_outbound(&bad_pin_node)
            .connect(&target)
            .await
            .is_err(),
        "mismatched SHA-256 pin must fail closed in TLS handshake"
    );

    srv.shutdown().await;
}

#[tokio::test]
async fn e2e_2_vless_tls_pinned_and_tcp_forwarding_and_wrong_uuid_reject() {
    let echo = spawn_echo().await;
    let (cert_der, key_der, cert_pin) = self_signed_localhost();
    let uuid_str = "550e8400-e29b-41d4-a716-446655440000";
    let wrong_uuid = "11111111-2222-3333-4444-555555555555";
    let uuid = parse_uuid(uuid_str).unwrap();

    // 1. VLESS over TLS + PinnedCertVerifier
    let tls_srv = VlessServer::bind_tls(
        ([127, 0, 0, 1], 0).into(),
        uuid,
        cert_der,
        key_der,
        vec![],
        Some(echo),
    )
    .await
    .unwrap();
    let mut tls_opts = BTreeMap::new();
    tls_opts.insert("tls".into(), "true".into());
    tls_opts.insert("sni".into(), "localhost".into());
    tls_opts.insert("cert_sha256_pin".into(), cert_pin);
    let node = OutboundNode::new(
        "JP-VLESS-TLS",
        OutboundProtocol::Vless,
        "127.0.0.1",
        tls_srv.listen_addr.port(),
        Some(uuid_str.into()),
        tls_opts.clone(),
    );
    let target = TargetAddr::Domain("echo.vless.test".into(), 443);
    let mut stream = global_dialer_registry()
        .build_outbound(&node)
        .connect(&target)
        .await
        .unwrap();
    let msg = b"wave12-vless-tls-pinned-ok!";
    stream.write_all(msg).await.unwrap();
    stream.flush().await.unwrap();
    let mut got = vec![0u8; msg.len()];
    stream.read_exact(&mut got).await.unwrap();
    assert_eq!(&got, msg);
    drop(stream);
    assert_eq!(tls_srv.stats.auth_ok.load(Ordering::Relaxed), 1);
    assert_eq!(tls_srv.stats.streams_opened.load(Ordering::Relaxed), 1);

    // 2. Negative control: wrong UUID MUST be rejected
    let bad_node = OutboundNode::new(
        "JP-VLESS-BadUuid",
        OutboundProtocol::Vless,
        "127.0.0.1",
        tls_srv.listen_addr.port(),
        Some(wrong_uuid.into()),
        tls_opts,
    );
    let mut bad_s = global_dialer_registry()
        .build_outbound(&bad_node)
        .connect(&target)
        .await
        .unwrap();
    let _ = bad_s.write_all(b"reject-me").await;
    let mut buf = [0u8; 9];
    let rd = tokio::time::timeout(Duration::from_secs(2), bad_s.read_exact(&mut buf)).await;
    assert!(matches!(rd, Ok(Err(_))), "wrong UUID must fail: {rd:?}");
    assert!(tls_srv.stats.auth_failed.load(Ordering::Relaxed) >= 1);
    assert_eq!(tls_srv.stats.streams_opened.load(Ordering::Relaxed), 1);

    // 3. Negative control: malformed UUID fails closed in VlessDialer::build
    let malformed = OutboundNode::new(
        "JP-VLESS-Malformed",
        OutboundProtocol::Vless,
        "127.0.0.1",
        tls_srv.listen_addr.port(),
        Some("not-a-valid-uuid".into()),
        BTreeMap::new(),
    );
    assert!(VlessDialer.build(&malformed).is_err());

    // 4. Plain TCP VLESS positive control
    let tcp_srv = VlessServer::bind_with_upstream_override(
        ([127, 0, 0, 1], 0).into(),
        uuid,
        false,
        Some(echo),
    )
    .await
    .unwrap();
    let tcp_node = OutboundNode::new(
        "JP-VLESS-TCP",
        OutboundProtocol::Vless,
        "127.0.0.1",
        tcp_srv.listen_addr.port(),
        Some(uuid_str.into()),
        BTreeMap::new(),
    );
    let mut tcp_s = global_dialer_registry()
        .build_outbound(&tcp_node)
        .connect(&target)
        .await
        .unwrap();
    tcp_s.write_all(b"vless-tcp-ok").await.unwrap();
    let mut got_tcp = [0u8; 12];
    tcp_s.read_exact(&mut got_tcp).await.unwrap();
    assert_eq!(&got_tcp, b"vless-tcp-ok");

    tls_srv.shutdown().await;
    tcp_srv.shutdown().await;
}

#[tokio::test]
async fn e2e_3_ss_aead_aes256_chacha20_forwarding_and_tamper_wrong_pw_reject() {
    let echo = spawn_echo().await;
    let target = TargetAddr::Domain("echo.ss.test".into(), 443);

    for (cipher_name, cipher) in [
        ("aes-256-gcm", AeadCipher::Aes256Gcm),
        ("chacha20-ietf-poly1305", AeadCipher::ChaCha20Poly1305),
    ] {
        assert_eq!(parse_ss_aead_cipher(cipher_name), Some(cipher));
        let srv = ShadowsocksAeadServer::bind_with_upstream_override(
            ([127, 0, 0, 1], 0).into(),
            cipher,
            "ss-aead-wave12-pw",
            true,
            Some(echo),
        )
        .await
        .unwrap();

        let mut opts = BTreeMap::new();
        opts.insert("cipher".into(), cipher_name.into());
        let node = OutboundNode::new(
            format!("SG-SS-{cipher_name}"),
            OutboundProtocol::Shadowsocks,
            "127.0.0.1",
            srv.listen_addr.port(),
            Some("ss-aead-wave12-pw".into()),
            opts.clone(),
        );

        // 1. Positive control via DialerRegistry
        let mut s = global_dialer_registry()
            .build_outbound(&node)
            .connect(&target)
            .await
            .unwrap();
        let payload = format!("wave12-ss-aead-{cipher_name}-ok!");
        s.write_all(payload.as_bytes()).await.unwrap();
        s.flush().await.unwrap();
        let mut got = vec![0u8; payload.len()];
        s.read_exact(&mut got).await.unwrap();
        assert_eq!(got, payload.as_bytes());
        drop(s);
        assert_eq!(srv.stats.streams_opened.load(Ordering::Relaxed), 1);

        // 2. Negative control A: wrong password fails AEAD tag check
        let bad_pw = OutboundNode::new(
            "SG-SS-BadPw",
            OutboundProtocol::Shadowsocks,
            "127.0.0.1",
            srv.listen_addr.port(),
            Some("wrong-ss-password".into()),
            opts,
        );
        let mut bad_s = global_dialer_registry()
            .build_outbound(&bad_pw)
            .connect(&target)
            .await
            .unwrap();
        let _ = bad_s.write_all(b"bad-pw-payload").await;
        let mut probe = [0u8; 8];
        let rd = tokio::time::timeout(Duration::from_secs(2), bad_s.read_exact(&mut probe)).await;
        assert!(matches!(rd, Ok(Err(_))), "wrong SS password must fail");
        tokio::time::sleep(Duration::from_millis(40)).await;
        assert!(srv.stats.auth_failed.load(Ordering::Relaxed) >= 1);
        assert_eq!(srv.stats.streams_opened.load(Ordering::Relaxed), 1);

        // 3. Negative control B: tampered raw ciphertext fails AEAD authentication
        let before_fail = srv.stats.auth_failed.load(Ordering::Relaxed);
        let mut raw = TcpStream::connect(srv.listen_addr).await.unwrap();
        let forged = vec![0xA5u8; cipher.salt_len() + 2 + 16 + 16];
        raw.write_all(&forged).await.unwrap();
        let _ = raw.shutdown().await;
        let mut sink = [0u8; 16];
        let _ = tokio::time::timeout(Duration::from_secs(2), raw.read(&mut sink)).await;
        tokio::time::sleep(Duration::from_millis(40)).await;
        assert!(
            srv.stats.auth_failed.load(Ordering::Relaxed) > before_fail,
            "tampered ciphertext must trigger AEAD auth failure for {cipher_name}"
        );
        assert_eq!(srv.stats.streams_opened.load(Ordering::Relaxed), 1);

        srv.shutdown().await;
    }

    // 4. Negative control C: weak non-AEAD cipher fails closed in ShadowsocksDialer::build
    let mut bad_cipher_opts = BTreeMap::new();
    bad_cipher_opts.insert("cipher".into(), "rc4-md5".into());
    let weak_node = OutboundNode::new(
        "SG-SS-Weak",
        OutboundProtocol::Shadowsocks,
        "127.0.0.1",
        8388,
        Some("pw".into()),
        bad_cipher_opts,
    );
    assert!(ShadowsocksDialer.build(&weak_node).is_err());
}
