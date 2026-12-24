use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::{Outbound, TargetAddr, Transport};
use flx_proto::addr::encode_socks5_addr;
use flx_proto::aead::increment_nonce_le;
use flx_proto::ss2022::derive_ss2022_subkey;
use flx_proto::transport::{
    HttpUpgradeTransport, RealityParams, TlsConfig, WebSocketTransport, XhttpFrame,
    accept_http_upgrade,
};
use flx_proto::{
    AeadCipher, ShadowsocksOutbound, ShadowsocksServer, Ss2022Cipher, Ss2022Outbound, Ss2022Server,
    TrojanOutbound, TrojanServer, VisionCommand, VisionFrame, VlessOutbound, VlessServer,
    parse_uuid,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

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
async fn shadowsocks_legacy_aead_and_ss2022_loopback_with_replay_rejection() {
    let echo_addr = spawn_echo_server().await;
    let target = TargetAddr::Socket(echo_addr);

    // 1. Legacy Shadowsocks AEAD (aes-256-gcm + chacha20-poly1305)
    for cipher in [AeadCipher::Aes256Gcm, AeadCipher::ChaCha20Poly1305] {
        let srv = ShadowsocksServer::bind(([127, 0, 0, 1], 0).into(), cipher, "flx-ss-pass")
            .await
            .unwrap();
        let out = ShadowsocksOutbound::new(
            "ss-test",
            TargetAddr::Socket(srv.listen_addr),
            cipher,
            "flx-ss-pass",
        );
        let mut stream = out.connect(&target).await.unwrap();
        let msg = b"hello legacy shadowsocks aead!";
        stream.write_all(msg).await.unwrap();
        stream.flush().await.unwrap();
        let mut got = vec![0u8; msg.len()];
        stream.read_exact(&mut got).await.unwrap();
        assert_eq!(&got, msg);
        srv.shutdown().await;
    }

    // 2. SS2022 (2022-blake3-aes-128-gcm and 2022-blake3-aes-256-gcm) + Replay Attack Rejection
    for cipher in [Ss2022Cipher::Blake3Aes128Gcm, Ss2022Cipher::Blake3Aes256Gcm] {
        let psk = vec![0xABu8; cipher.key_len()];
        let srv = Ss2022Server::bind(([127, 0, 0, 1], 0).into(), cipher, psk.clone())
            .await
            .unwrap();
        let out = Ss2022Outbound::new(
            "ss2022-test",
            TargetAddr::Socket(srv.listen_addr),
            cipher,
            psk.clone(),
        )
        .unwrap();
        let mut stream = out.connect(&target).await.unwrap();
        let msg = b"hello ss2022 blake3 real loopback!";
        stream.write_all(msg).await.unwrap();
        stream.flush().await.unwrap();
        let mut got = vec![0u8; msg.len()];
        stream.read_exact(&mut got).await.unwrap();
        assert_eq!(&got, msg);
        drop(stream);

        // Craft a raw SS2022 handshake packet with a fixed salt and send it TWICE -> 2nd MUST be rejected!
        let fixed_salt = vec![0x42u8; cipher.key_len()];
        let subkey = derive_ss2022_subkey(&psk, &fixed_salt, cipher.key_len());
        let aead = cipher.as_aead();
        let mut var_hdr = Vec::new();
        encode_socks5_addr(&target, &mut var_hdr).unwrap();
        var_hdr.extend_from_slice(&0u16.to_be_bytes());
        let now_secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let mut fixed_hdr = Vec::new();
        fixed_hdr.push(0x00);
        fixed_hdr.extend_from_slice(&now_secs.to_be_bytes());
        fixed_hdr.extend_from_slice(&(var_hdr.len() as u16).to_be_bytes());
        let mut nonce = [0u8; 12];
        aead.seal_in_place(&subkey, nonce, &mut fixed_hdr).unwrap();
        increment_nonce_le(&mut nonce).unwrap();
        aead.seal_in_place(&subkey, nonce, &mut var_hdr).unwrap();

        let mut raw_handshake = Vec::new();
        raw_handshake.extend_from_slice(&fixed_salt);
        raw_handshake.extend_from_slice(&fixed_hdr);
        raw_handshake.extend_from_slice(&var_hdr);

        // First delivery succeeds (server sends back response salt)
        let mut s1 = TcpStream::connect(srv.listen_addr).await.unwrap();
        s1.write_all(&raw_handshake).await.unwrap();
        let mut resp_salt = vec![0u8; cipher.key_len()];
        s1.read_exact(&mut resp_salt).await.unwrap();
        drop(s1);

        // Replayed identical salt MUST be rejected by server (connection closes with EOF, counter increments)
        let mut s2 = TcpStream::connect(srv.listen_addr).await.unwrap();
        s2.write_all(&raw_handshake).await.unwrap();
        let mut eof_probe = [0u8; 4];
        let read_res = s2.read(&mut eof_probe).await;
        assert!(matches!(read_res, Ok(0) | Err(_)));
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(srv.replay_rejection_count() >= 1);

        srv.shutdown().await;
    }
}

#[tokio::test]
async fn trojan_over_real_tls_loopback_e2e() {
    let echo_addr = spawn_echo_server().await;
    let (cert_der, key_der) = generate_self_signed_localhost();

    let srv = TrojanServer::bind(
        ([127, 0, 0, 1], 0).into(),
        "super-secret-trojan-pw",
        cert_der.clone(),
        key_der,
    )
    .await
    .unwrap();

    let tls = TlsConfig::new("localhost").with_root_cert_der(cert_der);
    let out = TrojanOutbound::over_tls(
        "trojan-tls",
        TargetAddr::Socket(srv.listen_addr),
        "super-secret-trojan-pw",
        tls,
    );

    let mut stream = out.connect(&TargetAddr::Socket(echo_addr)).await.unwrap();
    let payload = b"trojan over real tokio-rustls TLS loopback!";
    stream.write_all(payload).await.unwrap();
    stream.flush().await.unwrap();
    let mut got = vec![0u8; payload.len()];
    stream.read_exact(&mut got).await.unwrap();
    assert_eq!(&got, payload);

    srv.shutdown().await;
}

#[tokio::test]
async fn vless_over_tcp_and_websocket_loopback_plus_vision_httpupgrade_xhttp() {
    let echo_addr = spawn_echo_server().await;
    let uuid = parse_uuid("550e8400-e29b-41d4-a716-446655440000").unwrap();

    // 1. VLESS over raw TCP
    let tcp_srv = VlessServer::bind(([127, 0, 0, 1], 0).into(), uuid, false)
        .await
        .unwrap();
    let tcp_out =
        VlessOutbound::over_tcp("vless-tcp", TargetAddr::Socket(tcp_srv.listen_addr), uuid);
    let mut s1 = tcp_out
        .connect(&TargetAddr::Socket(echo_addr))
        .await
        .unwrap();
    let m1 = b"vless-tcp-e2e-payload";
    s1.write_all(m1).await.unwrap();
    let mut g1 = vec![0u8; m1.len()];
    s1.read_exact(&mut g1).await.unwrap();
    assert_eq!(&g1, m1);
    tcp_srv.shutdown().await;

    // 2. VLESS over real RFC 6455 WebSocket transport
    let ws_srv = VlessServer::bind(([127, 0, 0, 1], 0).into(), uuid, true)
        .await
        .unwrap();
    let ws_transport = Arc::new(WebSocketTransport::over_tcp("localhost", "/vless-ws"));
    let ws_out = VlessOutbound::with_transport(
        "vless-ws",
        TargetAddr::Socket(ws_srv.listen_addr),
        uuid,
        Some("xtls-rprx-vision".to_string()),
        ws_transport,
    );
    let mut s2 = ws_out
        .connect(&TargetAddr::Socket(echo_addr))
        .await
        .unwrap();
    let m2 = b"vless-over-websocket-bidirectional-e2e-data!";
    s2.write_all(m2).await.unwrap();
    let mut g2 = vec![0u8; m2.len()];
    s2.read_exact(&mut g2).await.unwrap();
    assert_eq!(&g2, m2);
    ws_srv.shutdown().await;

    // 3. XTLS-Vision frame codec roundtrip
    let vf = VisionFrame {
        command: VisionCommand::Continue,
        content: b"inner-tls-client-hello".to_vec(),
        padding_len: 37,
    };
    let encoded_vf = vf.encode().unwrap();
    let (decoded_vf, consumed) = VisionFrame::decode(&encoded_vf).unwrap();
    assert_eq!(consumed, encoded_vf.len());
    assert_eq!(decoded_vf, vf);

    // 4. Orthogonal HTTPUpgrade real loopback handshake
    let hu_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let hu_addr = hu_listener.local_addr().unwrap();
    let hu_task = tokio::spawn(async move {
        let (tcp, _) = hu_listener.accept().await.unwrap();
        let (mut upgraded, path) = accept_http_upgrade(tcp).await.unwrap();
        assert_eq!(path, "/upgrade-path");
        let mut buf = [0u8; 9];
        upgraded.read_exact(&mut buf).await.unwrap();
        upgraded.write_all(&buf).await.unwrap();
    });
    let hu_transport = HttpUpgradeTransport::over_tcp("localhost", "/upgrade-path");
    let mut hu_stream = hu_transport
        .dial(&TargetAddr::Socket(hu_addr))
        .await
        .unwrap();
    hu_stream.write_all(b"httpupgrd").await.unwrap();
    let mut hu_resp = [0u8; 9];
    hu_stream.read_exact(&mut hu_resp).await.unwrap();
    assert_eq!(&hu_resp, b"httpupgrd");
    hu_task.await.unwrap();

    // 5. XHTTP split-stream framing + Reality TLS config parameters
    let xf = XhttpFrame {
        session_id: [7u8; 16],
        seq: 42,
        flags: XhttpFrame::FLAG_DATA,
        payload: b"xhttp-split-chunk".to_vec(),
    };
    let xbytes = xf.encode();
    let (xdec, xlen) = XhttpFrame::decode(&xbytes).unwrap();
    assert_eq!(xlen, xbytes.len());
    assert_eq!(xdec, xf);

    let reality_tls = TlsConfig::new("fallback.example").with_reality(RealityParams {
        public_key: "pub_key_b64".into(),
        short_id: "01020304".into(),
        server_name: "www.example.com".into(),
        fingerprint: "chrome".into(),
    });
    assert_eq!(
        reality_tls.reality.as_ref().unwrap().server_name,
        "www.example.com"
    );
}
