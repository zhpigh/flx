//! Wave 11A `flx-proto` E2E & unit tests (Zero Mocks!):
//! 1. Extensible `DialerRegistry` with PQ-hybrid/DTN evolution slots and custom plugin hot-registration.
//! 2. Complete 7-byte `AnyTlsFrame` wire roundtrip across all 11 commands + L-007 bounds checks.
//! 3. Real local TLS `AnyTlsServer` <-> `AnyTlsOutbound` multiplexed session pooling, heartbeat,
//!    wrong-password rejection, strict TLS verification by default, and Clash YAML `anytls` parsing.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_core::config::import::import_nodes;
use flx_core::outbound::{BoxedStream, DirectOutbound};
use flx_core::{
    CarrierKind, CryptoSuiteId, DialContext, Outbound, OutboundDialer, OutboundError, OutboundNode,
    OutboundProtocol, TargetAddr, TransportPolymorph,
};
use flx_proto::{
    ANYTLS_FRAME_HEADER_LEN, AnyTlsCommand, AnyTlsConfig, AnyTlsFrame, AnyTlsOutbound,
    AnyTlsServer, build_proto_outbound, default_dialer_registry,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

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

fn self_signed_localhost() -> (Vec<u8>, Vec<u8>) {
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    (cert.cert.der().to_vec(), cert.signing_key.serialize_der())
}

#[derive(Debug)]
struct FutureDtnPluginDialer;

impl OutboundDialer for FutureDtnPluginDialer {
    fn protocol_id(&self) -> &str {
        "dtn_bundle_v9"
    }

    fn descriptor(&self) -> TransportPolymorph {
        TransportPolymorph {
            protocol_id: "dtn_bundle_v9".to_string(),
            carrier: CarrierKind::DelayTolerantBundle,
            crypto_suite: CryptoSuiteId::X25519MlKem1024Hybrid,
            evolution_crypto_slot: CryptoSuiteId::X25519MlKem1024Hybrid,
            supports_multiplex: true,
            supports_padding: true,
            supports_udp: true,
            tags: vec!["interplanetary_dtn".into()],
        }
    }

    fn build(&self, node: &OutboundNode) -> Result<Arc<dyn Outbound>, OutboundError> {
        Ok(Arc::new(DirectOutbound::new(node.name.clone())))
    }
}

#[tokio::test]
async fn extensible_dialer_registry_supports_contemporary_and_future_plugins() {
    let mut reg = default_dialer_registry();
    for proto in [
        "direct",
        "reject",
        "socks5",
        "http_connect",
        "anytls",
        "vless",
        "trojan",
        "shadowsocks",
        "shadowsocks_2022",
        "hysteria2",
        "tuic",
        "wireguard",
    ] {
        let dialer = reg
            .get(proto)
            .unwrap_or_else(|| panic!("missing built-in dialer for '{proto}'"));
        assert_eq!(
            dialer.descriptor().evolution_crypto_slot,
            CryptoSuiteId::X25519MlKem1024Hybrid
        );
    }

    // Hot-register a brand-new DTN + ML-KEM-1024 protocol plugin without changing any core enum!
    reg.register(Arc::new(FutureDtnPluginDialer));
    let plugin = reg.get("dtn_bundle_v9").expect("custom plugin registered");
    assert_eq!(
        plugin.descriptor().carrier,
        CarrierKind::DelayTolerantBundle
    );
    assert!(plugin.descriptor().crypto_suite.is_post_quantum_hybrid());

    let echo = spawn_echo_server().await;
    let mut opts = BTreeMap::new();
    opts.insert("protocol_plugin".to_string(), "dtn_bundle_v9".to_string());
    let custom_node = OutboundNode::new(
        "Mars-Link-01",
        OutboundProtocol::Masque,
        "127.0.0.1",
        443,
        None,
        opts,
    );
    let resolved = reg.resolve_for_node(&custom_node).unwrap();
    let mut stream: BoxedStream = resolved
        .dial_node(&custom_node, &DialContext::new(TargetAddr::Socket(echo)))
        .await
        .unwrap();
    stream.write_all(b"dtn-pq-ok").await.unwrap();
    let mut reply = [0u8; 9];
    stream.read_exact(&mut reply).await.unwrap();
    assert_eq!(&reply, b"dtn-pq-ok");
    let _: fn(&OutboundNode) -> Arc<dyn Outbound> = build_proto_outbound;
}

#[test]
fn anytls_7byte_wire_frame_all_11_commands_and_l007_bounds_guards() {
    let cases = [
        (AnyTlsCommand::Waste, 0u32, vec![0xAA; 12]),
        (AnyTlsCommand::Syn, 1, vec![]),
        (AnyTlsCommand::Psh, 1, b"hello-anytls".to_vec()),
        (AnyTlsCommand::Fin, 1, vec![]),
        (AnyTlsCommand::Settings, 0, b"v=2\nclient=flx\n".to_vec()),
        (AnyTlsCommand::Alert, 0, b"auth failed".to_vec()),
        (AnyTlsCommand::UpdatePaddingScheme, 0, b"stop=4\n".to_vec()),
        (AnyTlsCommand::SynAck, 1, vec![]),
        (AnyTlsCommand::HeartRequest, 0, vec![]),
        (AnyTlsCommand::HeartResponse, 0, vec![]),
        (AnyTlsCommand::ServerSettings, 0, b"v=2\n".to_vec()),
    ];
    for (cmd, sid, data) in cases {
        let frame = AnyTlsFrame::new(cmd, sid, data.clone());
        let wire = frame.encode().unwrap();
        assert_eq!(wire.len(), ANYTLS_FRAME_HEADER_LEN + data.len());
        assert_eq!(wire[0], cmd as u8);
        assert_eq!(
            u32::from_be_bytes([wire[1], wire[2], wire[3], wire[4]]),
            sid
        );
        assert_eq!(u16::from_be_bytes([wire[5], wire[6]]) as usize, data.len());
        let (decoded, consumed) = AnyTlsFrame::decode(&wire).unwrap();
        assert_eq!(consumed, wire.len());
        assert_eq!(decoded, frame);
    }

    // L-007 negative controls: truncated header, unknown command, truncated payload
    assert!(AnyTlsFrame::decode(&[0u8; 6]).is_err());
    assert!(AnyTlsFrame::decode(&[0xFF, 0, 0, 0, 1, 0, 0]).is_err());
    assert!(AnyTlsFrame::decode(&[2, 0, 0, 0, 1, 0, 10, 1, 2]).is_err());
}

#[tokio::test]
async fn anytls_real_tls_mux_pool_wrong_password_strict_cert_and_clash_yaml_e2e() {
    let echo_addr = spawn_echo_server().await;
    let (cert_der, key_der) = self_signed_localhost();
    let srv = AnyTlsServer::bind(
        ([127, 0, 0, 1], 0).into(),
        "wave11-top-secret-pw",
        cert_der.clone(),
        key_der,
        vec![b"h2".to_vec(), b"http/1.1".to_vec()],
    )
    .await
    .unwrap();

    // 1. Clash YAML full field extraction (server, port, password, sni, skip-cert-verify, alpn, idle params, fingerprint)
    let cert_b64 = STANDARD.encode(&cert_der);
    let yaml = format!(
        concat!(
            "proxies:\n",
            "  - name: \"HK-AnyTLS-01\"\n",
            "    type: anytls\n",
            "    server: 127.0.0.1\n",
            "    port: {}\n",
            "    password: \"wave11-top-secret-pw\"\n",
            "    sni: localhost\n",
            "    skip-cert-verify: false\n",
            "    alpn:\n",
            "      - h2\n",
            "      - http/1.1\n",
            "    idle-session-check-interval: 25\n",
            "    idle-session-timeout: 45\n",
            "    min-idle-session: 1\n",
            "    client-fingerprint: chrome\n",
        ),
        srv.listen_addr.port()
    );
    let mut nodes = import_nodes(&yaml).unwrap();
    assert_eq!(nodes.len(), 1);
    let mut node = nodes.remove(0);
    assert_eq!(node.protocol, OutboundProtocol::AnyTls);
    assert!(!node.transport_options.contains_key("password"));
    let cfg_strict = AnyTlsConfig::from_node(&node);
    assert_eq!(cfg_strict.tls.sni, "localhost");
    assert!(!cfg_strict.tls.insecure_skip_verify);
    assert_eq!(
        cfg_strict.tls.alpn,
        vec![b"h2".to_vec(), b"http/1.1".to_vec()]
    );
    assert_eq!(
        cfg_strict.idle_session_check_interval,
        Duration::from_secs(25)
    );
    assert_eq!(cfg_strict.idle_session_timeout, Duration::from_secs(45));
    assert_eq!(cfg_strict.min_idle_session, 1);
    assert_eq!(cfg_strict.client_fingerprint.as_deref(), Some("chrome"));

    // 2. Strict TLS verification default: self-signed cert MUST fail when untrusted & skip-cert-verify=false
    let strict_out = AnyTlsOutbound::from_node(&node);
    assert!(
        strict_out
            .connect(&TargetAddr::Socket(echo_addr))
            .await
            .is_err(),
        "strict TLS verification must reject untrusted self-signed certificate"
    );

    // 3. Trust self-signed root cert -> real multiplexed TLS session pool across 3 streams
    node.transport_options
        .insert("root_cert_der_b64".to_string(), cert_b64.clone());
    let pooled_out = AnyTlsOutbound::from_node(&node);
    for idx in 0..3u8 {
        let mut s = pooled_out
            .connect(&TargetAddr::Socket(echo_addr))
            .await
            .expect("AnyTLS stream open");
        let msg = format!("anytls-mux-stream-{idx}");
        s.write_all(msg.as_bytes()).await.unwrap();
        s.flush().await.unwrap();
        let mut got = vec![0u8; msg.len()];
        s.read_exact(&mut got).await.unwrap();
        assert_eq!(got, msg.as_bytes());
    }
    assert_eq!(pooled_out.pooled_session_count().await, 1);
    assert_eq!(pooled_out.send_heartbeat().await.unwrap(), 1);
    tokio::time::sleep(Duration::from_millis(50)).await;

    assert_eq!(srv.stats.tls_accepts.load(Ordering::Relaxed), 1);
    assert_eq!(srv.stats.auth_ok.load(Ordering::Relaxed), 1);
    assert_eq!(srv.stats.streams_opened.load(Ordering::Relaxed), 3);
    assert!(srv.stats.waste_frames.load(Ordering::Relaxed) >= 1);
    assert!(srv.stats.heartbeats.load(Ordering::Relaxed) >= 1);

    // 4. Wrong password MUST be rejected fail-closed by AnyTLS server
    let mut wrong_node = node.clone();
    wrong_node.credential_ref = Some("wrong-password".to_string());
    let bad_out = AnyTlsOutbound::from_node(&wrong_node);
    assert!(
        bad_out
            .connect(&TargetAddr::Socket(echo_addr))
            .await
            .is_err(),
        "wrong AnyTLS password must fail closed"
    );
    assert!(srv.stats.auth_failed.load(Ordering::Relaxed) >= 1);

    srv.shutdown().await;
}
