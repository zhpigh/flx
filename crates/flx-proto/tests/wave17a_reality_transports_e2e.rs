//! Wave 17A Zero-Mock E2E & Negative-Control Suite (`flx-proto`):
//! 1. Pluggable transport matrix: WebSocket (custom headers + Early Data `ed`), HTTPUpgrade,
//!    gRPC (`serviceName` Hunk framing), XHTTP (SplitHTTP) carrying VLESS / VMess AEAD / Trojan / SS.
//! 2. VLESS-REALITY X25519 + HKDF + AES-256-GCM SessionID handshake + TLS ClientHello fingerprint
//!    profiles (`chrome`/`safari`/`firefox`/`ios`/`random`), `vless://` URI & Clash YAML `reality-opts`
//!    parsing, plus strict fail-closed negative controls on invalid/mismatched `pbk`/`sid`/`fp`.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use flx_core::config::import::import_with_report;
use flx_core::config::uri::parse_share_uri;
use flx_core::{Outbound, OutboundDialer, OutboundNode, OutboundProtocol, TargetAddr, Transport};
use flx_proto::transport::{
    DEFAULT_WS_EARLY_DATA_HEADER, GrpcTransport, HttpUpgradeTransport, RealityParams,
    RealityServerConfig, RealityServerStats, RealityTransport, TlsFingerprint,
    ValidatedRealityConfig, WebSocketTransport, XhttpTransport, accept_grpc_server,
    accept_http_upgrade_with_headers, accept_reality_server, accept_ws_server_with_headers,
    accept_xhttp_server, build_reality_session_id, generate_reality_keypair,
    open_reality_session_id,
};
use flx_proto::vless::read_vless_request;
use flx_proto::{
    TrojanOutbound, VlessDialer, VlessOutbound, VmessDialer, VmessOutbound, VmessSecurity,
    build_proto_outbound, handle_vmess_stream, parse_uuid, trojan_password_hash,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};

async fn spawn_echo() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                while let Ok(n) = s.read(&mut buf).await {
                    if n == 0 || s.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    addr
}

#[tokio::test]
async fn e2e_1_ws_early_data_headers_httpupgrade_grpc_xhttp_matrix_and_negative_controls() {
    let echo = spawn_echo().await;
    let uuid_str = "550e8400-e29b-41d4-a716-446655440000";
    let uuid = parse_uuid(uuid_str).unwrap();

    // 1A. WebSocket with custom headers + Early Data (`?ed=2048`) carrying VMess AEAD
    let ws_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ws_addr = ws_listener.local_addr().unwrap();
    let ws_srv = tokio::spawn(async move {
        let (sock, _) = ws_listener.accept().await.unwrap();
        let (ws_stream, path, hdrs) =
            accept_ws_server_with_headers(sock, Some(DEFAULT_WS_EARLY_DATA_HEADER))
                .await
                .unwrap();
        assert_eq!(path, "/vmess-ed");
        assert_eq!(
            hdrs.get("host").map(String::as_str),
            Some("cdn.example.com")
        );
        assert_eq!(
            hdrs.get("x-flx-edge").map(String::as_str),
            Some("wave17a-ok")
        );
        assert!(
            hdrs.contains_key("sec-websocket-protocol"),
            "Early Data header must be present"
        );
        handle_vmess_stream(ws_stream, uuid, Some(echo), None)
            .await
            .unwrap();
    });

    let ws_tr = Arc::new(
        WebSocketTransport::over_tcp("cdn.example.com", "/vmess-ed?ed=2048")
            .with_header("X-Flx-Edge", "wave17a-ok"),
    );
    let vmess_ws = VmessOutbound::with_transport(
        "vmess-ws-ed",
        TargetAddr::Socket(ws_addr),
        uuid,
        VmessSecurity::ChaCha20Poly1305,
        ws_tr,
    );
    let mut s = vmess_ws
        .connect(&TargetAddr::Domain("echo.ws.test".into(), 443))
        .await
        .unwrap();
    s.write_all(b"vmess-over-ws-early-data!").await.unwrap();
    let mut got = [0u8; 25];
    s.read_exact(&mut got).await.unwrap();
    assert_eq!(&got, b"vmess-over-ws-early-data!");
    drop(s);
    ws_srv.await.unwrap();

    // 1B. HTTPUpgrade with custom headers carrying Trojan
    let up_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let up_addr = up_listener.local_addr().unwrap();
    let pw = "trojan-httpup-pw";
    let expected_hash = trojan_password_hash(pw);
    let up_srv = tokio::spawn(async move {
        let (sock, _) = up_listener.accept().await.unwrap();
        let (mut up_stream, path, hdrs) = accept_http_upgrade_with_headers(sock).await.unwrap();
        assert_eq!(path, "/upgrade-path");
        assert_eq!(hdrs.get("x-up-token").map(String::as_str), Some("tok-17a"));
        let mut head = [0u8; 58];
        up_stream.read_exact(&mut head).await.unwrap();
        assert_eq!(&head[..56], expected_hash.as_bytes());
        // Read cmd(1)+atyp(1)+ip(4)+port(2)+crlf(2)
        let mut req = [0u8; 10];
        up_stream.read_exact(&mut req).await.unwrap();
        let mut upstream = TcpStream::connect(echo).await.unwrap();
        let _ = copy_bidirectional(&mut up_stream, &mut upstream).await;
    });
    let up_tr = Arc::new(
        HttpUpgradeTransport::over_tcp("up.example.com", "/upgrade-path")
            .with_header("X-Up-Token", "tok-17a"),
    );
    let trojan_up =
        TrojanOutbound::with_transport("trojan-httpup", TargetAddr::Socket(up_addr), pw, up_tr);
    let mut s = trojan_up.connect(&TargetAddr::Socket(echo)).await.unwrap();
    s.write_all(b"trojan-over-httpupgrade!").await.unwrap();
    let mut got = [0u8; 24];
    s.read_exact(&mut got).await.unwrap();
    assert_eq!(&got, b"trojan-over-httpupgrade!");
    drop(s);
    up_srv.await.unwrap();

    // 1C. gRPC (`serviceName = "flxGun"`) carrying VLESS
    let grpc_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let grpc_addr = grpc_listener.local_addr().unwrap();
    let grpc_srv = tokio::spawn(async move {
        let (sock, _) = grpc_listener.accept().await.unwrap();
        let (mut gs, svc, _) = accept_grpc_server(sock).await.unwrap();
        assert_eq!(svc, "flxGun");
        let (got_uuid, _, _, _) = read_vless_request(&mut gs).await.unwrap();
        assert_eq!(got_uuid, uuid);
        gs.write_all(&[0x00, 0x00]).await.unwrap();
        gs.flush().await.unwrap();
        let mut upstream = TcpStream::connect(echo).await.unwrap();
        let _ = copy_bidirectional(&mut gs, &mut upstream).await;
    });
    let grpc_tr = Arc::new(GrpcTransport::over_tcp("grpc.example.com", "flxGun"));
    let vless_grpc = VlessOutbound::with_transport(
        "vless-grpc",
        TargetAddr::Socket(grpc_addr),
        uuid,
        None,
        grpc_tr,
    );
    let mut s = vless_grpc.connect(&TargetAddr::Socket(echo)).await.unwrap();
    s.write_all(b"vless-over-grpc-hunk-stream!").await.unwrap();
    let mut got = [0u8; 28];
    s.read_exact(&mut got).await.unwrap();
    assert_eq!(&got, b"vless-over-grpc-hunk-stream!");
    drop(s);
    grpc_srv.await.unwrap();

    // 1D. XHTTP (SplitHTTP framed bidirectional stream) carrying VMess AEAD
    let xh_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let xh_addr = xh_listener.local_addr().unwrap();
    let xh_srv = tokio::spawn(async move {
        let (sock, _) = xh_listener.accept().await.unwrap();
        let (xh_stream, path, mode, _) = accept_xhttp_server(sock).await.unwrap();
        assert_eq!(path, "/split-path");
        assert_eq!(mode, "packet-up");
        handle_vmess_stream(xh_stream, uuid, Some(echo), None)
            .await
            .unwrap();
    });
    let xh_tr = Arc::new(XhttpTransport::over_tcp(
        "xhttp.example.com",
        "/split-path",
        "packet-up",
    ));
    let vmess_xh = VmessOutbound::with_transport(
        "vmess-xhttp",
        TargetAddr::Socket(xh_addr),
        uuid,
        VmessSecurity::Aes128Gcm,
        xh_tr,
    );
    let mut s = vmess_xh
        .connect(&TargetAddr::Domain("echo.xhttp.test".into(), 443))
        .await
        .unwrap();
    s.write_all(b"vmess-over-xhttp-split!").await.unwrap();
    let mut got = [0u8; 23];
    s.read_exact(&mut got).await.unwrap();
    assert_eq!(&got, b"vmess-over-xhttp-split!");
    drop(s);
    xh_srv.await.unwrap();

    // 1E. Negative control: CR/LF header injection rejected fail-closed across transports
    let bad_ws = WebSocketTransport::over_tcp("evil.com", "/ok\r\nX-Injected: 1");
    assert!(bad_ws.dial(&TargetAddr::Socket(echo)).await.is_err());
    let bad_grpc = GrpcTransport::over_tcp("evil.com", "../escape");
    assert!(bad_grpc.dial(&TargetAddr::Socket(echo)).await.is_err());

    // 1F. VMessDialer registered in DialerRegistry & rejects missing/bad UUID fail-closed
    let bad_vmess = OutboundNode::new(
        "bad-vmess",
        OutboundProtocol::Vmess,
        "127.0.0.1",
        443,
        Some("not-a-uuid".into()),
        Default::default(),
    );
    assert!(VmessDialer.build(&bad_vmess).is_err());
}

#[tokio::test]
async fn e2e_2_vless_reality_uri_clash_yaml_handshake_and_fail_closed_negative_controls() {
    let echo = spawn_echo().await;
    let uuid_str = "11111111-2222-3333-4444-555555555555";
    let uuid = parse_uuid(uuid_str).unwrap();
    let (srv_priv, srv_pub, pbk_b64) = generate_reality_keypair().unwrap();
    let (_other_priv, _other_pub, wrong_pbk_b64) = generate_reality_keypair().unwrap();
    let valid_sid = "0123456789abcdef";

    // Unit check: REALITY SessionID AEAD roundtrip + fingerprint profiles
    for fp_name in ["chrome", "safari", "firefox", "ios", "random"] {
        let fp = TlsFingerprint::parse(fp_name).unwrap();
        assert_eq!(fp.as_str(), fp_name);
        assert!(!fp.profile().cipher_suites.is_empty());
    }
    assert!(TlsFingerprint::parse("unknown_browser").is_err());

    let sid_bytes = [0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef];
    let sess_id =
        build_reality_session_id(&srv_pub, &[0x42u8; 32], 1_765_000_000, &sid_bytes, b"aad")
            .unwrap();
    let (ver, ts, opened_sid) =
        open_reality_session_id(&srv_pub, &[0x42u8; 32], &sess_id, b"aad").unwrap();
    assert_eq!((ver, ts, opened_sid), ([1, 8, 0], 1_765_000_000, sid_bytes));
    // Tampered AAD or wrong shared secret must fail closed
    assert!(open_reality_session_id(&srv_pub, &[0x42u8; 32], &sess_id, b"tampered").is_err());
    assert!(open_reality_session_id(&[0x99u8; 32], &[0x42u8; 32], &sess_id, b"aad").is_err());

    // Start real loopback VLESS-REALITY server
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let srv_addr = listener.local_addr().unwrap();
    let srv_cfg = RealityServerConfig::new(
        srv_priv,
        &[valid_sid],
        vec![
            "www.apple.com".to_string(),
            "www.cloudflare.com".to_string(),
        ],
    )
    .unwrap();
    let stats = Arc::new(RealityServerStats::default());
    let stats_bg = Arc::clone(&stats);
    let srv_task = tokio::spawn(async move {
        while let Ok((sock, _)) = listener.accept().await {
            let cfg = srv_cfg.clone();
            let st = Arc::clone(&stats_bg);
            tokio::spawn(async move {
                let Ok((mut enc, _meta)) = accept_reality_server(sock, &cfg, Some(&st)).await
                else {
                    return;
                };
                let Ok((got_uuid, _, _, _)) = read_vless_request(&mut enc).await else {
                    return;
                };
                if got_uuid != uuid {
                    return;
                }
                let _ = enc.write_all(&[0x00, 0x00]).await;
                let _ = enc.flush().await;
                if let Ok(mut up) = TcpStream::connect(echo).await {
                    let _ = copy_bidirectional(&mut enc, &mut up).await;
                }
            });
        }
    });

    // 2A. Parse standard `vless://...security=reality&pbk=...&sid=...&fp=chrome` URI -> real E2E dial!
    let uri = format!(
        "vless://{uuid_str}@127.0.0.1:{}?security=reality&pbk={pbk_b64}&sid={valid_sid}&sni=www.apple.com&fp=chrome#Reality-URI",
        srv_addr.port()
    );
    let uri_node = parse_share_uri(&uri).unwrap();
    let out_uri = build_proto_outbound(&uri_node);
    let mut s = out_uri.connect(&TargetAddr::Socket(echo)).await.unwrap();
    s.write_all(b"vless-reality-uri-ok!").await.unwrap();
    let mut got = [0u8; 21];
    s.read_exact(&mut got).await.unwrap();
    assert_eq!(&got, b"vless-reality-uri-ok!");
    drop(s);

    // 2B. Parse Clash YAML `reality-opts:` (block map + `client-fingerprint: firefox`) -> real E2E dial!
    let clash_yaml = format!(
        "proxies:\n  - name: \"Reality-Clash\"\n    type: vless\n    server: 127.0.0.1\n    port: {}\n    uuid: \"{uuid_str}\"\n    tls: true\n    servername: www.cloudflare.com\n    client-fingerprint: firefox\n    reality-opts:\n      public-key: \"{pbk_b64}\"\n      short-id: \"{valid_sid}\"\n",
        srv_addr.port()
    );
    let report = import_with_report(&clash_yaml).unwrap();
    assert_eq!(report.nodes.len(), 1);
    let out_clash = build_proto_outbound(&report.nodes[0]);
    let mut s2 = out_clash.connect(&TargetAddr::Socket(echo)).await.unwrap();
    s2.write_all(b"vless-reality-clash-ok!").await.unwrap();
    let mut got2 = [0u8; 23];
    s2.read_exact(&mut got2).await.unwrap();
    assert_eq!(&got2, b"vless-reality-clash-ok!");
    drop(s2);
    assert_eq!(stats.auth_ok.load(Ordering::Relaxed), 2);

    // 2C. Negative controls: invalid `pbk` / invalid `sid` / wrong `pbk` / wrong `sid` MUST fail closed!
    for bad_params in [
        RealityParams {
            public_key: "not_valid_base64!!!".into(),
            short_id: valid_sid.into(),
            server_name: "www.apple.com".into(),
            fingerprint: "chrome".into(),
        },
        RealityParams {
            public_key: "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".into(), // all-zero key
            short_id: valid_sid.into(),
            server_name: "www.apple.com".into(),
            fingerprint: "chrome".into(),
        },
        RealityParams {
            public_key: pbk_b64.clone(),
            short_id: "abc".into(), // odd hex
            server_name: "www.apple.com".into(),
            fingerprint: "chrome".into(),
        },
        RealityParams {
            public_key: pbk_b64.clone(),
            short_id: "0123456789abcdef00".into(), // > 8 bytes
            server_name: "www.apple.com".into(),
            fingerprint: "chrome".into(),
        },
        RealityParams {
            public_key: pbk_b64.clone(),
            short_id: valid_sid.into(),
            server_name: "www.apple.com".into(),
            fingerprint: "invalid_fp".into(),
        },
    ] {
        assert!(ValidatedRealityConfig::from_params(&bad_params).is_err());
        let tr = RealityTransport::over_tcp(bad_params);
        assert!(tr.dial(&TargetAddr::Socket(srv_addr)).await.is_err());
    }

    // Wrong `pbk` (valid X25519 key of another server) -> server rejects fail-closed!
    let wrong_pbk_uri = format!(
        "vless://{uuid_str}@127.0.0.1:{}?security=reality&pbk={wrong_pbk_b64}&sid={valid_sid}&sni=www.apple.com&fp=safari#BadPbk",
        srv_addr.port()
    );
    let bad_pbk_node = parse_share_uri(&wrong_pbk_uri).unwrap();
    let bad_pbk_out = VlessDialer.build(&bad_pbk_node).unwrap();
    assert!(
        bad_pbk_out
            .connect(&TargetAddr::Socket(echo))
            .await
            .is_err()
    );

    // Wrong `sid` (not in server allowlist) -> server rejects fail-closed!
    let wrong_sid_uri = format!(
        "vless://{uuid_str}@127.0.0.1:{}?security=reality&pbk={pbk_b64}&sid=deadbeef&sni=www.apple.com&fp=ios#BadSid",
        srv_addr.port()
    );
    let bad_sid_node = parse_share_uri(&wrong_sid_uri).unwrap();
    let bad_sid_out = VlessDialer.build(&bad_sid_node).unwrap();
    assert!(
        bad_sid_out
            .connect(&TargetAddr::Socket(echo))
            .await
            .is_err()
    );

    // Invalid syntax `pbk` in URI fails closed at VlessDialer::build() itself!
    let bad_syntax_uri = format!(
        "vless://{uuid_str}@127.0.0.1:{}?security=reality&pbk=short&sid={valid_sid}&sni=www.apple.com#BadSyntax",
        srv_addr.port()
    );
    assert!(
        VlessDialer
            .build(&parse_share_uri(&bad_syntax_uri).unwrap())
            .is_err()
    );
    assert!(stats.auth_failed.load(Ordering::Relaxed) >= 2);

    srv_task.abort();
}
