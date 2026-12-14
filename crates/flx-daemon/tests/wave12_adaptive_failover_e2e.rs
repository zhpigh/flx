//! Wave 12A Zero-Mock End-to-End Verification (Part 1):
//! 1. Trojan / VLESS / Shadowsocks AEAD real loopback servers <-> MixedInbound HTTP CONNECT
//!    (`connections.list` records exact node name & `outbound_protocol`, never leaks `direct`).
//! 2. Self-evolving `AdaptiveNodeScorer` + `auto:US` circuit breaker seamless in-region failover
//!    (ZERO cross-region drift to alive HK; fail-closed 502 when all US nodes die).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;

use flx_core::CircuitStateKind;
use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use flx_i18n::ResponseCode;
use flx_proto::ss_aead::{AeadCipher, ShadowsocksAeadServer};
use flx_proto::{TrojanServer, VlessServer, parse_uuid, sha256_cert_fingerprint_hex};
use serde_json::json;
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

async fn spawn_daemon(tag: &str) -> (PathBuf, DaemonHandle, DaemonClient) {
    let dir = std::env::temp_dir().join(format!("flx-w12-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("flx.sock");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: Some("127.0.0.1:0".parse().unwrap()),
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock, handle.token.clone(), Some("en".to_string()));
    (dir, handle, client)
}

async fn http_connect(mixed: SocketAddr, host: &str, port: u16) -> (String, TcpStream) {
    let mut s = TcpStream::connect(mixed).await.unwrap();
    let req = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let mut hdr = Vec::new();
    let mut b = [0u8; 1];
    while !hdr.ends_with(b"\r\n\r\n") {
        if s.read_exact(&mut b).await.is_err() {
            break;
        }
        hdr.push(b[0]);
    }
    (String::from_utf8_lossy(&hdr).into_owned(), s)
}

#[tokio::test]
async fn e2e_1_mixed_inbound_trojan_vless_ss_aead_and_fail_closed_controls() {
    let echo = spawn_echo().await;
    let (cert_der, key_der, cert_pin) = self_signed_localhost();
    let uuid_str = "550e8400-e29b-41d4-a716-446655440000";
    let uuid = parse_uuid(uuid_str).unwrap();

    let trojan_srv = TrojanServer::bind_with_upstream_override(
        ([127, 0, 0, 1], 0).into(),
        "trojan-pw",
        cert_der.clone(),
        key_der.clone(),
        vec![],
        Some(echo),
    )
    .await
    .unwrap();
    let vless_srv = VlessServer::bind_tls(
        ([127, 0, 0, 1], 0).into(),
        uuid,
        cert_der,
        key_der,
        vec![],
        Some(echo),
    )
    .await
    .unwrap();
    let ss_srv = ShadowsocksAeadServer::bind_with_upstream_override(
        ([127, 0, 0, 1], 0).into(),
        AeadCipher::ChaCha20Poly1305,
        "ss-chacha-pw",
        true,
        Some(echo),
    )
    .await
    .unwrap();

    let (dir, handle, client) = spawn_daemon("proto3").await;
    let mixed = handle.mixed_listen_addr.unwrap();

    let yaml = format!(
        concat!(
            "proxies:\n",
            "  - name: \"US-Trojan-01\"\n",
            "    type: trojan\n",
            "    server: 127.0.0.1\n",
            "    port: {}\n",
            "    password: \"trojan-pw\"\n",
            "    sni: localhost\n",
            "    cert_sha256_pin: \"{}\"\n",
            "  - name: \"JP-VLESS-01\"\n",
            "    type: vless\n",
            "    server: 127.0.0.1\n",
            "    port: {}\n",
            "    uuid: \"{}\"\n",
            "    tls: true\n",
            "    sni: localhost\n",
            "    cert_sha256_pin: \"{}\"\n",
            "  - name: \"SG-SS-01\"\n",
            "    type: ss\n",
            "    server: 127.0.0.1\n",
            "    port: {}\n",
            "    cipher: chacha20-ietf-poly1305\n",
            "    password: \"ss-chacha-pw\"\n",
            "  - name: \"US-Trojan-BadPin\"\n",
            "    type: trojan\n",
            "    server: 127.0.0.1\n",
            "    port: {}\n",
            "    password: \"trojan-pw\"\n",
            "    sni: localhost\n",
            "    cert_sha256_pin: \"{}\"\n",
        ),
        trojan_srv.listen_addr.port(),
        cert_pin,
        vless_srv.listen_addr.port(),
        uuid_str,
        cert_pin,
        ss_srv.listen_addr.port(),
        trojan_srv.listen_addr.port(),
        "0".repeat(64)
    );
    assert_eq!(
        client
            .call(
                "nodes.import",
                json!({ "payload": yaml, "actor_kind": "human" })
            )
            .await
            .code,
        ResponseCode::Ok
    );

    for (node_name, expected_proto, host) in [
        ("US-Trojan-01", "trojan", "trojan.example.test"),
        ("JP-VLESS-01", "vless", "vless.example.test"),
        ("SG-SS-01", "shadowsocks", "ss.example.test"),
    ] {
        assert_eq!(
            client
                .call(
                    "node.select",
                    json!({ "outbound": node_name, "actor_kind": "human" })
                )
                .await
                .code,
            ResponseCode::Ok
        );
        let (hdr, mut s) = http_connect(mixed, host, 443).await;
        assert!(hdr.contains("200"), "{node_name}: expected 200, got {hdr}");
        let msg = format!("wave12-mixed-{expected_proto}-ok!");
        s.write_all(msg.as_bytes()).await.unwrap();
        let mut got = vec![0u8; msg.len()];
        s.read_exact(&mut got).await.unwrap();
        assert_eq!(got, msg.as_bytes());
        drop(s);

        let conns = client.call("connections.list", json!({})).await;
        let rec = conns.facts["connections"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["outbound"] == node_name)
            .unwrap_or_else(|| panic!("connections.list missing {node_name}: {conns:?}"));
        assert_eq!(rec["outbound_protocol"], json!(expected_proto));
    }

    // Fail-closed negative control: bad TLS cert pin MUST return HTTP 502 (NEVER fallback to direct)
    assert_eq!(
        client
            .call(
                "node.select",
                json!({ "outbound": "US-Trojan-BadPin", "actor_kind": "human" })
            )
            .await
            .code,
        ResponseCode::Ok
    );
    let (bad_hdr, _) = http_connect(mixed, "blocked.example.test", 443).await;
    assert!(
        bad_hdr.contains("502"),
        "expected 502 fail-closed, got {bad_hdr}"
    );

    trojan_srv.shutdown().await;
    vless_srv.shutdown().await;
    ss_srv.shutdown().await;
    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn e2e_2_adaptive_auto_us_circuit_failover_and_anti_drift() {
    let echo = spawn_echo().await;
    let (cert_der, key_der, cert_pin) = self_signed_localhost();

    let us1 = TrojanServer::bind_with_upstream_override(
        ([127, 0, 0, 1], 0).into(),
        "us1-pw",
        cert_der.clone(),
        key_der.clone(),
        vec![],
        Some(echo),
    )
    .await
    .unwrap();
    let us2 = TrojanServer::bind_with_upstream_override(
        ([127, 0, 0, 1], 0).into(),
        "us2-pw",
        cert_der.clone(),
        key_der.clone(),
        vec![],
        Some(echo),
    )
    .await
    .unwrap();
    let hk1 = TrojanServer::bind_with_upstream_override(
        ([127, 0, 0, 1], 0).into(),
        "hk1-pw",
        cert_der,
        key_der,
        vec![],
        Some(echo),
    )
    .await
    .unwrap();

    let (dir, handle, client) = spawn_daemon("adapt").await;
    let mixed = handle.mixed_listen_addr.unwrap();

    let yaml = format!(
        concat!(
            "proxies:\n",
            "  - name: \"US-Primary-01\"\n",
            "    type: trojan\n",
            "    server: 127.0.0.1\n",
            "    port: {}\n",
            "    password: \"us1-pw\"\n",
            "    sni: localhost\n",
            "    cert_sha256_pin: \"{}\"\n",
            "  - name: \"US-Backup-02\"\n",
            "    type: trojan\n",
            "    server: 127.0.0.1\n",
            "    port: {}\n",
            "    password: \"us2-pw\"\n",
            "    sni: localhost\n",
            "    cert_sha256_pin: \"{}\"\n",
            "  - name: \"HK-Alive-01\"\n",
            "    type: trojan\n",
            "    server: 127.0.0.1\n",
            "    port: {}\n",
            "    password: \"hk1-pw\"\n",
            "    sni: localhost\n",
            "    cert_sha256_pin: \"{}\"\n",
        ),
        us1.listen_addr.port(),
        cert_pin,
        us2.listen_addr.port(),
        cert_pin,
        hk1.listen_addr.port(),
        cert_pin,
    );
    client
        .call(
            "nodes.import",
            json!({ "payload": yaml, "actor_kind": "human" }),
        )
        .await;
    client
        .call(
            "node.select",
            json!({ "outbound": "auto:US", "actor_kind": "human" }),
        )
        .await;

    // Seed US-Primary-01 faster, kill it -> MixedInbound trips circuit & fails over to US-Backup-02
    handle
        .runtime
        .adaptive_scorer
        .record_success("US-Primary-01", 10);
    handle
        .runtime
        .adaptive_scorer
        .record_success("US-Backup-02", 60);
    us1.shutdown().await;

    let (hdr1, mut s1) = http_connect(mixed, "gemini.google.com", 443).await;
    assert!(
        hdr1.contains("200"),
        "auto:US must fail over to US-Backup-02: {hdr1}"
    );
    s1.write_all(b"adaptive-failover-ok").await.unwrap();
    let mut got1 = [0u8; 20];
    s1.read_exact(&mut got1).await.unwrap();
    assert_eq!(&got1, b"adaptive-failover-ok");
    drop(s1);

    assert_eq!(
        handle
            .runtime
            .adaptive_scorer
            .circuit_state("US-Primary-01"),
        CircuitStateKind::Open
    );
    assert_eq!(
        handle.runtime.adaptive_scorer.circuit_state("US-Backup-02"),
        CircuitStateKind::Closed
    );
    assert_eq!(us2.stats.streams_opened.load(Ordering::Relaxed), 1);
    assert_eq!(hk1.stats.streams_opened.load(Ordering::Relaxed), 0);

    // Kill US-Backup-02 while HK-Alive-01 stays alive -> MUST fail closed (502), ZERO HK drift
    us2.shutdown().await;
    let (hdr2, _) = http_connect(mixed, "gemini.google.com", 443).await;
    assert!(
        hdr2.contains("502"),
        "all-US-down must fail closed with 502: {hdr2}"
    );
    assert_eq!(hk1.stats.streams_opened.load(Ordering::Relaxed), 0);

    hk1.shutdown().await;
    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
