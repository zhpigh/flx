use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_core::{OutboundNode, OutboundProtocol, TargetAddr};
use flx_proto::transport::{accept_http_upgrade, build_tls_server_config};
use flx_proto::vless::read_vless_request;
use flx_proto::{
    BrutalConfig, Hysteria2Server, TuicServer, VlessServer, WireGuardOutbound,
    build_proto_outbound, generate_wg_keypair, parse_uuid,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional};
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
async fn build_proto_outbound_dns_resolution_and_vless_full_transport_pipeline() {
    let echo_addr = spawn_echo_server().await;
    let target = TargetAddr::Socket(echo_addr);
    let (cert_der, key_der) = generate_self_signed_localhost();
    let cert_b64 = STANDARD.encode(&cert_der);

    // 1. Hysteria2 with domain "localhost" resolved asynchronously via lookup_host
    let hy2_srv = Hysteria2Server::bind(
        ([127, 0, 0, 1], 0).into(),
        "hy2-domain-pass",
        BrutalConfig::default(),
        cert_der.clone(),
        key_der.clone(),
    )
    .await
    .unwrap();
    let mut hy2_opts = BTreeMap::new();
    hy2_opts.insert("sni".into(), "localhost".into());
    hy2_opts.insert("root_cert_der_b64".into(), cert_b64.clone());
    let hy2_node = OutboundNode {
        name: "hy2-dns".into(),
        protocol: OutboundProtocol::Hysteria2,
        server: "localhost".into(),
        port: hy2_srv.listen_addr.port(),
        credential_ref: Some("hy2-domain-pass".into()),
        transport_options: hy2_opts,
    };
    let hy2_out = build_proto_outbound(&hy2_node);
    assert_eq!(hy2_out.protocol(), OutboundProtocol::Hysteria2);
    let mut hy2_stream = hy2_out.connect(&target).await.unwrap();
    hy2_stream.write_all(b"hy2-domain-ok").await.unwrap();
    hy2_stream.flush().await.unwrap();
    let mut got_hy2 = [0u8; 13];
    hy2_stream.read_exact(&mut got_hy2).await.unwrap();
    assert_eq!(&got_hy2, b"hy2-domain-ok");
    drop(hy2_stream);
    hy2_srv.shutdown().await;

    // 2. TUIC v5 with domain "localhost" resolved asynchronously via lookup_host
    let uuid_str = "550e8400-e29b-41d4-a716-446655440000";
    let uuid = parse_uuid(uuid_str).unwrap();
    let tuic_srv = TuicServer::bind(
        ([127, 0, 0, 1], 0).into(),
        uuid,
        "tuic-domain-pass",
        cert_der.clone(),
        key_der.clone(),
    )
    .await
    .unwrap();
    let mut tuic_opts = BTreeMap::new();
    tuic_opts.insert("sni".into(), "localhost".into());
    tuic_opts.insert("uuid".into(), uuid_str.into());
    tuic_opts.insert("root_cert_der_b64".into(), cert_b64.clone());
    let tuic_node = OutboundNode {
        name: "tuic-dns".into(),
        protocol: OutboundProtocol::Tuic,
        server: "localhost".into(),
        port: tuic_srv.listen_addr.port(),
        credential_ref: Some("tuic-domain-pass".into()),
        transport_options: tuic_opts,
    };
    let tuic_out = build_proto_outbound(&tuic_node);
    assert_eq!(tuic_out.protocol(), OutboundProtocol::Tuic);
    let mut tuic_stream = tuic_out.connect(&target).await.unwrap();
    tuic_stream.write_all(b"tuic-domain-ok").await.unwrap();
    tuic_stream.flush().await.unwrap();
    let mut got_tuic = [0u8; 14];
    tuic_stream.read_exact(&mut got_tuic).await.unwrap();
    assert_eq!(&got_tuic, b"tuic-domain-ok");
    drop(tuic_stream);
    tuic_srv.shutdown().await;

    // 3. WireGuard with domain "localhost" builds real WireGuardOutbound and resolves via lookup_host
    let (priv_k, pub_k) = generate_wg_keypair().unwrap();
    let mut wg_opts = BTreeMap::new();
    wg_opts.insert("private_key".into(), STANDARD.encode(priv_k));
    wg_opts.insert("peer_public_key".into(), STANDARD.encode(pub_k));
    let wg_node = OutboundNode {
        name: "wg-dns".into(),
        protocol: OutboundProtocol::WireGuard,
        server: "localhost".into(),
        port: 51820,
        credential_ref: None,
        transport_options: wg_opts,
    };
    let wg_out = build_proto_outbound(&wg_node);
    assert_eq!(wg_out.protocol(), OutboundProtocol::WireGuard);
    let wg_direct = WireGuardOutbound::new(
        "wg-dns",
        TargetAddr::Domain("localhost".into(), 51820),
        priv_k,
        pub_k,
        None,
        None,
    );
    let resolved_wg = wg_direct.resolve_peer_addr().await.unwrap();
    assert!(resolved_wg.ip().is_loopback());
    assert_eq!(resolved_wg.port(), 51820);

    // 4. VLESS over WebSocket + flow=xtls-rprx-vision via build_proto_outbound
    let ws_srv = VlessServer::bind(([127, 0, 0, 1], 0).into(), uuid, true)
        .await
        .unwrap();
    let mut vless_ws_opts = BTreeMap::new();
    vless_ws_opts.insert("ws".into(), "true".into());
    vless_ws_opts.insert("ws_path".into(), "/vless-wave6".into());
    vless_ws_opts.insert("flow".into(), "xtls-rprx-vision".into());
    let vless_ws_node = OutboundNode {
        name: "vless-ws".into(),
        protocol: OutboundProtocol::Vless,
        server: "127.0.0.1".into(),
        port: ws_srv.listen_addr.port(),
        credential_ref: Some(uuid_str.into()),
        transport_options: vless_ws_opts,
    };
    let mut vless_ws_stream = build_proto_outbound(&vless_ws_node)
        .connect(&target)
        .await
        .unwrap();
    vless_ws_stream
        .write_all(b"vless-ws-builder!")
        .await
        .unwrap();
    let mut got_vws = [0u8; 17];
    vless_ws_stream.read_exact(&mut got_vws).await.unwrap();
    assert_eq!(&got_vws, b"vless-ws-builder!");
    drop(vless_ws_stream);
    ws_srv.shutdown().await;

    // 5. VLESS over TLS + ALPN + tls_fragment via build_proto_outbound
    let tls_cfg =
        build_tls_server_config(vec![cert_der.clone()], key_der, vec![b"http/1.1".to_vec()])
            .unwrap();
    let acceptor = TlsAcceptor::from(Arc::new(tls_cfg));
    let vless_tls_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let vless_tls_addr = vless_tls_listener.local_addr().unwrap();
    let vless_tls_srv = tokio::spawn(async move {
        let (tcp, _) = vless_tls_listener.accept().await.unwrap();
        let mut tls = acceptor.accept(tcp).await.unwrap();
        let (got_uuid, addons, _cmd, dst) = read_vless_request(&mut tls).await.unwrap();
        assert_eq!(got_uuid, uuid);
        assert_eq!(addons, b"xtls-rprx-vision");
        tls.write_all(&[0x00, 0x00]).await.unwrap();
        tls.flush().await.unwrap();
        let mut up = match dst {
            TargetAddr::Socket(sa) => TcpStream::connect(sa).await.unwrap(),
            TargetAddr::Domain(h, p) => TcpStream::connect((h.as_str(), p)).await.unwrap(),
        };
        let _ = copy_bidirectional(&mut tls, &mut up).await;
    });
    let mut vless_tls_opts = BTreeMap::new();
    vless_tls_opts.insert("tls".into(), "true".into());
    vless_tls_opts.insert("sni".into(), "localhost".into());
    vless_tls_opts.insert("alpn".into(), "http/1.1".into());
    vless_tls_opts.insert("tls_fragment".into(), "16-40,2".into());
    vless_tls_opts.insert("flow".into(), "xtls-rprx-vision".into());
    vless_tls_opts.insert("root_cert_der_b64".into(), cert_b64);
    let vless_tls_node = OutboundNode {
        name: "vless-tls-frag".into(),
        protocol: OutboundProtocol::Vless,
        server: "127.0.0.1".into(),
        port: vless_tls_addr.port(),
        credential_ref: Some(uuid_str.into()),
        transport_options: vless_tls_opts,
    };
    let mut vless_tls_stream = build_proto_outbound(&vless_tls_node)
        .connect(&target)
        .await
        .unwrap();
    vless_tls_stream
        .write_all(b"vless-tls-frag-ok")
        .await
        .unwrap();
    vless_tls_stream.flush().await.unwrap();
    let mut got_vtls = [0u8; 17];
    vless_tls_stream.read_exact(&mut got_vtls).await.unwrap();
    assert_eq!(&got_vtls, b"vless-tls-frag-ok");
    drop(vless_tls_stream);
    let _ = vless_tls_srv.await;

    // 6. VLESS over HTTPUpgrade via build_proto_outbound
    let hu_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let hu_addr = hu_listener.local_addr().unwrap();
    let hu_srv = tokio::spawn(async move {
        let (tcp, _) = hu_listener.accept().await.unwrap();
        let (mut upg, path) = accept_http_upgrade(tcp).await.unwrap();
        assert_eq!(path, "/hu-vless");
        let (got_uuid, _, _, dst) = read_vless_request(&mut upg).await.unwrap();
        assert_eq!(got_uuid, uuid);
        upg.write_all(&[0x00, 0x00]).await.unwrap();
        let mut up = match dst {
            TargetAddr::Socket(sa) => TcpStream::connect(sa).await.unwrap(),
            TargetAddr::Domain(h, p) => TcpStream::connect((h.as_str(), p)).await.unwrap(),
        };
        let _ = copy_bidirectional(&mut upg, &mut up).await;
    });
    let mut hu_opts = BTreeMap::new();
    hu_opts.insert("http_upgrade".into(), "true".into());
    hu_opts.insert("http_upgrade_path".into(), "/hu-vless".into());
    let hu_node = OutboundNode {
        name: "vless-hu".into(),
        protocol: OutboundProtocol::Vless,
        server: "127.0.0.1".into(),
        port: hu_addr.port(),
        credential_ref: Some(uuid_str.into()),
        transport_options: hu_opts,
    };
    let mut hu_stream = build_proto_outbound(&hu_node)
        .connect(&target)
        .await
        .unwrap();
    hu_stream.write_all(b"vless-hu-ok").await.unwrap();
    let mut got_hu = [0u8; 11];
    hu_stream.read_exact(&mut got_hu).await.unwrap();
    assert_eq!(&got_hu, b"vless-hu-ok");
    drop(hu_stream);
    let _ = hu_srv.await;
}
