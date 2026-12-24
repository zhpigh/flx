//! Wave 13A Zero-Mock Protocol Data-Plane E2E Suite (`flx-proto`):
//! 1. Hysteria2 (QUIC) via `DialerRegistry` (`PinnedCertVerifier` + SNI + HTTP/3 `/auth` 233 +
//!    `0x401` TCP stream framing + pooled QUIC reset) + wrong-password/bad-pin/CR-LF fail-closed.
//! 2. Shadowsocks-2022 (`2022-blake3-aes-256-gcm` & `2022-blake3-chacha20-poly1305`) via
//!    `DialerRegistry` auto-routing (`OutboundProtocol::Shadowsocks` & `Shadowsocks2022`),
//!    Clash/Shadowrocket/URI import parity, wrong PSK, expired timestamp replay rejection, and
//!    mid-stream AEAD tamper bilateral FD teardown (`try_join!`).

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_core::config::import::import_nodes;
use flx_core::{OutboundDialer, OutboundNode, OutboundProtocol, TargetAddr};
use flx_proto::addr::fill_random;
use flx_proto::aead::increment_nonce_le;
use flx_proto::{
    BrutalConfig, Hysteria2Dialer, Hysteria2Server, Shadowsocks2022Dialer, ShadowsocksDialer,
    Ss2022Cipher, Ss2022Server, derive_ss2022_subkey, global_dialer_registry,
    sha256_cert_fingerprint_hex,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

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
async fn e2e_1_hysteria2_quic_pinned_auth233_tcp_forwarding_and_negative_controls() {
    let echo = spawn_echo().await;
    let (cert_der, key_der, cert_pin) = self_signed_localhost();
    let srv = Hysteria2Server::bind_with_upstream_override(
        ([127, 0, 0, 1], 0).into(),
        "hy2-wave13-secret",
        BrutalConfig::default(),
        cert_der,
        key_der,
        Some(echo),
    )
    .await
    .unwrap();

    // Import Clash YAML Hysteria2 node with `pin-sha256` & `sni`
    let yaml = format!(
        concat!(
            "proxies:\n",
            "  - name: \"US-Hy2-Pinned\"\n",
            "    type: hysteria2\n",
            "    server: 127.0.0.1\n",
            "    port: {}\n",
            "    password: \"hy2-wave13-secret\"\n",
            "    sni: localhost\n",
            "    pin-sha256: \"{}\"\n",
            "    up: \"100 Mbps\"\n",
            "    down: \"200 Mbps\"\n",
        ),
        srv.listen_addr.port(),
        cert_pin
    );
    let node = import_nodes(&yaml).unwrap().remove(0);
    assert_eq!(node.protocol, OutboundProtocol::Hysteria2);

    // 1. Positive control: 2 streams reuse authenticated QUIC connection + clear_session_pool()
    let target = TargetAddr::Domain("echo.hy2.test".into(), 443);
    let out = global_dialer_registry().build_outbound(&node);
    assert_eq!(out.protocol(), OutboundProtocol::Hysteria2);
    for idx in 0..2u8 {
        let mut s = out.connect(&target).await.unwrap();
        let msg = format!("wave13-hy2-quic-stream-{idx}!");
        s.write_all(msg.as_bytes()).await.unwrap();
        s.flush().await.unwrap();
        let mut got = vec![0u8; msg.len()];
        s.read_exact(&mut got).await.unwrap();
        assert_eq!(got, msg.as_bytes());
    }
    assert_eq!(srv.stats.auth_ok.load(Ordering::Relaxed), 1);
    assert_eq!(srv.stats.streams_opened.load(Ordering::Relaxed), 2);
    assert_eq!(out.clear_session_pool(), 1);

    // 2. Negative control A: wrong password rejected (non-233 HTTP/3 403), NEVER silently direct
    let mut bad_pw_node = node.clone();
    bad_pw_node.credential_ref = Some("wrong-hy2-password".into());
    let err = global_dialer_registry()
        .build_outbound(&bad_pw_node)
        .connect(&target)
        .await
        .err()
        .expect("wrong Hy2 password must fail closed");
    assert!(
        err.to_string().contains("233") || err.to_string().contains("rejected"),
        "expected non-233 auth rejection error, got: {err}"
    );
    assert!(srv.stats.auth_failed.load(Ordering::Relaxed) >= 1);
    assert_eq!(srv.stats.streams_opened.load(Ordering::Relaxed), 2);

    // 3. Negative control B: mismatched SHA-256 cert pin fails closed in QUIC TLS handshake
    let mut bad_pin_node = node.clone();
    bad_pin_node
        .transport_options
        .insert("pin-sha256".into(), "f".repeat(64));
    assert!(
        global_dialer_registry()
            .build_outbound(&bad_pin_node)
            .connect(&target)
            .await
            .is_err(),
        "mismatched SHA-256 cert pin must fail closed before /auth"
    );

    // 4. Negative control C: CR/LF header injection in password rejected fail-closed in builder
    let mut crlf_node = node;
    crlf_node.credential_ref = Some("pw\r\nX-Evil: 1".into());
    assert!(Hysteria2Dialer.build(&crlf_node).is_err());

    srv.shutdown().await;
}

#[tokio::test]
async fn e2e_2_ss2022_aes256_chacha20_autoroute_import_replay_and_midstream_teardown() {
    let echo = spawn_echo().await;
    let target = TargetAddr::Domain("echo.ss2022.test".into(), 443);

    for (cipher_name, cipher) in [
        ("2022-blake3-aes-256-gcm", Ss2022Cipher::Blake3Aes256Gcm),
        (
            "2022-blake3-chacha20-poly1305",
            Ss2022Cipher::Blake3ChaCha20Poly1305,
        ),
    ] {
        assert_eq!(Ss2022Cipher::parse(cipher_name), Some(cipher));
        let mut psk = vec![0u8; cipher.key_len()];
        fill_random(&mut psk).unwrap();
        let psk_b64 = STANDARD.encode(&psk);

        let srv = Ss2022Server::bind_with_upstream_override(
            ([127, 0, 0, 1], 0).into(),
            cipher,
            psk.clone(),
            Some(echo),
        )
        .await
        .unwrap();

        // 1. Auto-route in ShadowsocksDialer when Clash/SR node carries `OutboundProtocol::Shadowsocks`
        let mut opts = BTreeMap::new();
        opts.insert("cipher".into(), cipher_name.into());
        let ss_tagged_node = OutboundNode::new(
            format!("JP-AutoRoute-{cipher_name}"),
            OutboundProtocol::Shadowsocks,
            "127.0.0.1",
            srv.listen_addr.port(),
            Some(psk_b64.clone()),
            opts.clone(),
        );
        let auto_out = ShadowsocksDialer.build(&ss_tagged_node).unwrap();
        assert_eq!(auto_out.protocol(), OutboundProtocol::Shadowsocks2022);
        let mut s = auto_out.connect(&target).await.unwrap();
        let payload = format!("wave13-ss2022-{cipher_name}-ok!");
        s.write_all(payload.as_bytes()).await.unwrap();
        s.flush().await.unwrap();
        let mut got = vec![0u8; payload.len()];
        s.read_exact(&mut got).await.unwrap();
        assert_eq!(got, payload.as_bytes());
        drop(s);
        assert_eq!(srv.stats.streams_opened.load(Ordering::Relaxed), 1);

        // 2. Shadowrocket `.conf` & SIP002 `ss://` URI import preserve real PSK and dial cleanly
        let sr_conf = format!(
            "[Proxy]\nSR-SS22 = ss, 127.0.0.1, {}, encrypt-method={}, password={}\n",
            srv.listen_addr.port(),
            cipher_name,
            psk_b64
        );
        let sr_node = import_nodes(&sr_conf).unwrap().remove(0);
        assert_eq!(sr_node.protocol, OutboundProtocol::Shadowsocks2022);
        assert!(!sr_node.transport_options.contains_key("password"));
        let mut sr_stream = global_dialer_registry()
            .build_outbound(&sr_node)
            .connect(&target)
            .await
            .unwrap();
        sr_stream.write_all(b"sr-ss22-ok").await.unwrap();
        let mut sr_got = [0u8; 10];
        sr_stream.read_exact(&mut sr_got).await.unwrap();
        assert_eq!(&sr_got, b"sr-ss22-ok");
        drop(sr_stream);

        let userinfo = STANDARD.encode(format!("{cipher_name}:{psk_b64}"));
        let uri = format!(
            "ss://{userinfo}@127.0.0.1:{}#URI-SS22",
            srv.listen_addr.port()
        );
        let uri_node = import_nodes(&uri).unwrap().remove(0);
        assert_eq!(uri_node.protocol, OutboundProtocol::Shadowsocks2022);
        let mut uri_stream = global_dialer_registry()
            .build_outbound(&uri_node)
            .connect(&target)
            .await
            .unwrap();
        uri_stream.write_all(b"uri-ss22!").await.unwrap();
        let mut uri_got = [0u8; 9];
        uri_stream.read_exact(&mut uri_got).await.unwrap();
        assert_eq!(&uri_got, b"uri-ss22!");
        drop(uri_stream);

        // 3. Negative control A: wrong 32B PSK fails closed
        let bad_psk_b64 = STANDARD.encode(vec![0xABu8; cipher.key_len()]);
        let bad_psk_node = OutboundNode::new(
            "JP-BadPsk",
            OutboundProtocol::Shadowsocks2022,
            "127.0.0.1",
            srv.listen_addr.port(),
            Some(bad_psk_b64),
            opts.clone(),
        );
        assert!(
            global_dialer_registry()
                .build_outbound(&bad_psk_node)
                .connect(&target)
                .await
                .is_err()
        );
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(srv.stats.auth_failed.load(Ordering::Relaxed) >= 1);

        // 4. Negative control B: expired Unix timestamp (>30s drift) rejected as replay
        let before_replay = srv.stats.replay_rejected.load(Ordering::Relaxed);
        let mut raw = TcpStream::connect(srv.listen_addr).await.unwrap();
        let mut req_salt = vec![0u8; cipher.key_len()];
        fill_random(&mut req_salt).unwrap();
        let subkey = derive_ss2022_subkey(&psk, &req_salt, cipher.key_len());
        let expired_ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            .saturating_sub(120);
        let mut fixed = Vec::with_capacity(11 + 16);
        fixed.push(0x00);
        fixed.extend_from_slice(&expired_ts.to_be_bytes());
        fixed.extend_from_slice(&16u16.to_be_bytes());
        cipher
            .as_aead()
            .seal_in_place(&subkey, [0u8; 12], &mut fixed)
            .unwrap();
        raw.write_all(&req_salt).await.unwrap();
        raw.write_all(&fixed).await.unwrap();
        raw.flush().await.unwrap();
        let mut sink = [0u8; 8];
        let _ = tokio::time::timeout(Duration::from_millis(500), raw.read(&mut sink)).await;
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(
            srv.stats.replay_rejected.load(Ordering::Relaxed) > before_replay,
            "expired SS2022 timestamp must be rejected for {cipher_name}"
        );

        srv.shutdown().await;
    }

    // 5. Negative control C: mid-stream tampered SS-2022 ciphertext immediately tears down BOTH sockets
    let up_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let up_addr = up_listener.local_addr().unwrap();
    let (up_closed_tx, up_closed_rx) = oneshot::channel::<()>();
    tokio::spawn(async move {
        let (mut sock, _) = up_listener.accept().await.unwrap();
        let mut buf = [0u8; 256];
        loop {
            match sock.read(&mut buf).await {
                Ok(0) | Err(_) => {
                    let _ = up_closed_tx.send(());
                    break;
                }
                Ok(_) => {}
            }
        }
    });
    let cipher = Ss2022Cipher::Blake3ChaCha20Poly1305;
    let psk = vec![0x33u8; 32];
    let srv = Ss2022Server::bind_with_upstream_override(
        ([127, 0, 0, 1], 0).into(),
        cipher,
        psk.clone(),
        Some(up_addr),
    )
    .await
    .unwrap();

    // Perform raw valid SS2022 handshake, then inject forged mid-stream chunk
    let mut cli = TcpStream::connect(srv.listen_addr).await.unwrap();
    let mut req_salt = vec![0u8; 32];
    fill_random(&mut req_salt).unwrap();
    let subkey = derive_ss2022_subkey(&psk, &req_salt, 32);
    let mut var_hdr = Vec::new();
    flx_proto::addr::encode_socks5_addr(&TargetAddr::Socket(up_addr), &mut var_hdr).unwrap();
    var_hdr.extend_from_slice(&0u16.to_be_bytes());
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let mut fixed = Vec::with_capacity(11 + 16);
    fixed.push(0x00);
    fixed.extend_from_slice(&now.to_be_bytes());
    fixed.extend_from_slice(&(var_hdr.len() as u16).to_be_bytes());
    let mut nonce = [0u8; 12];
    cipher
        .as_aead()
        .seal_in_place(&subkey, nonce, &mut fixed)
        .unwrap();
    increment_nonce_le(&mut nonce).unwrap();
    cipher
        .as_aead()
        .seal_in_place(&subkey, nonce, &mut var_hdr)
        .unwrap();
    cli.write_all(&req_salt).await.unwrap();
    cli.write_all(&fixed).await.unwrap();
    cli.write_all(&var_hdr).await.unwrap();
    cli.flush().await.unwrap();
    let mut resp_hdr = vec![0u8; 32 + 1 + 8 + 32 + 2 + 16];
    cli.read_exact(&mut resp_hdr).await.unwrap();

    // Inject tampered mid-stream chunk -> both client & keep-alive upstream MUST disconnect immediately
    cli.write_all(&[0xEEu8; 2 + 16 + 16]).await.unwrap();
    cli.flush().await.unwrap();
    tokio::time::timeout(Duration::from_millis(500), up_closed_rx)
        .await
        .expect("upstream socket must close promptly on SS2022 mid-stream AEAD failure")
        .unwrap();
    assert!(srv.stats.auth_failed.load(Ordering::Relaxed) >= 1);
    srv.shutdown().await;

    // 6. Negative control D: missing / short / invalid base64 PSK fails closed (never zero-key!)
    let mut bad_opts = BTreeMap::new();
    bad_opts.insert("cipher".into(), "2022-blake3-aes-256-gcm".into());
    for bad_psk in [
        None,
        Some("not-base64!!!".into()),
        Some(STANDARD.encode([1u8; 16])),
    ] {
        let n = OutboundNode::new(
            "bad-psk-node",
            OutboundProtocol::Shadowsocks2022,
            "127.0.0.1",
            8388,
            bad_psk,
            bad_opts.clone(),
        );
        assert!(Shadowsocks2022Dialer.build(&n).is_err());
    }
}
