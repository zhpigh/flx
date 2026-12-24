//! Wave 11A Daemon E2E Negative-Control Test: Production AnyTLS Leaf-Cert SHA-256 Pinning
//! through Clash YAML import + `MixedInbound` HTTP CONNECT (zero mocks, loopback only).

use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::time::Duration;

use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use flx_i18n::ResponseCode;
use flx_proto::{AnyTlsServer, sha256_cert_fingerprint_hex};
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
async fn e2e_production_anytls_leaf_cert_pin_and_negative_controls_via_mixed_inbound() {
    let echo = spawn_echo().await;
    // Self-signed cert with unrelated SAN; production client uses camouflaged SNI `ixigua.com` + `fingerprint` + `alpn: h2`.
    let cert = rcgen::generate_simple_self_signed(vec!["cdn-origin.invalid".to_string()]).unwrap();
    let cert_der = cert.cert.der().to_vec();
    let key_der = cert.signing_key.serialize_der();
    let valid_fp = sha256_cert_fingerprint_hex(&cert_der);
    let mut tampered_fp = valid_fp.clone();
    tampered_fp.replace_range(
        0..2,
        if valid_fp.starts_with("aa") {
            "bb"
        } else {
            "aa"
        },
    );

    let srv = AnyTlsServer::bind_with_upstream_override(
        ([127, 0, 0, 1], 0).into(),
        "prod-anytls-secret",
        cert_der,
        key_der,
        vec![b"h2".to_vec()],
        Some(echo),
    )
    .await
    .unwrap();

    let dir = std::env::temp_dir().join(format!("flx-w11-pin-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("flx.sock");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: Some("127.0.0.1:0".parse().unwrap()),
    })
    .await
    .unwrap();
    let mixed = handle.mixed_listen_addr.unwrap();
    let client = DaemonClient::new(&sock_path, handle.token.clone(), Some("en".to_string()));

    let yaml = format!(
        concat!(
            "proxies:\n",
            "  - name: \"HK-Prod-Pinned\"\n",
            "    type: anytls\n",
            "    server: 127.0.0.1\n",
            "    port: {}\n",
            "    password: \"prod-anytls-secret\"\n",
            "    sni: \"ixigua.com\"\n",
            "    alpn: \"h2\"\n",
            "    client-fingerprint: \"chrome\"\n",
            "    fingerprint: \"{}\"\n",
            "    idle-session-check-interval: 30\n",
            "    idle-session-timeout: 30\n",
            "    min-idle-session: 0\n",
            "  - name: \"HK-Prod-TamperedPin\"\n",
            "    type: anytls\n",
            "    server: 127.0.0.1\n",
            "    port: {}\n",
            "    password: \"prod-anytls-secret\"\n",
            "    sni: \"ixigua.com\"\n",
            "    alpn: \"h2\"\n",
            "    fingerprint: \"{}\"\n",
            "  - name: \"HK-Prod-MalformedPin\"\n",
            "    type: anytls\n",
            "    server: 127.0.0.1\n",
            "    port: {}\n",
            "    password: \"prod-anytls-secret\"\n",
            "    sni: \"ixigua.com\"\n",
            "    alpn: \"h2\"\n",
            "    fingerprint: \"not-valid-sha256\"\n",
        ),
        srv.listen_addr.port(),
        valid_fp,
        srv.listen_addr.port(),
        tampered_fp,
        srv.listen_addr.port(),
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

    // 1. Valid SHA-256 leaf pin + camouflaged SNI + ALPN h2 MUST tunnel 100% cleanly!
    assert_eq!(
        client
            .call(
                "node.select",
                json!({ "outbound": "HK-Prod-Pinned", "actor_kind": "human" })
            )
            .await
            .code,
        ResponseCode::Ok
    );
    let (hdr_ok, mut s_ok) = http_connect(mixed, "api.example.test", 443).await;
    assert!(hdr_ok.contains("200"), "expected 200, got: {hdr_ok}");
    s_ok.write_all(b"pinned-tunnel-alive").await.unwrap();
    let mut got = [0u8; 19];
    s_ok.read_exact(&mut got).await.unwrap();
    assert_eq!(&got, b"pinned-tunnel-alive");
    drop(s_ok);
    assert_eq!(srv.stats.auth_ok.load(Ordering::Relaxed), 1);

    // Verify connections.list recorded HK-Prod-Pinned (never direct).
    let conns = client.call("connections.list", json!({})).await;
    assert!(
        conns.facts["connections"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["outbound"] == "HK-Prod-Pinned"),
        "connections.list must record HK-Prod-Pinned"
    );

    // 2. 1-byte tampered fingerprint MUST fail closed (502) and NEVER leak direct!
    assert_eq!(
        client
            .call(
                "node.select",
                json!({ "outbound": "HK-Prod-TamperedPin", "actor_kind": "human" })
            )
            .await
            .code,
        ResponseCode::Ok
    );
    let (hdr_tampered, _s_t) = http_connect(mixed, "api.example.test", 443).await;
    assert!(
        hdr_tampered.contains("502"),
        "1-byte tampered fingerprint MUST fail closed with 502, got: {hdr_tampered}"
    );
    assert_eq!(srv.stats.auth_ok.load(Ordering::Relaxed), 1);

    // 3. Malformed fingerprint MUST fail closed (502) and NEVER skip verification or leak direct!
    assert_eq!(
        client
            .call(
                "node.select",
                json!({ "outbound": "HK-Prod-MalformedPin", "actor_kind": "human" })
            )
            .await
            .code,
        ResponseCode::Ok
    );
    let (hdr_bad, _s_b) = http_connect(mixed, "api.example.test", 443).await;
    assert!(
        hdr_bad.contains("502"),
        "malformed fingerprint MUST fail closed with 502, got: {hdr_bad}"
    );
    assert_eq!(srv.stats.auth_ok.load(Ordering::Relaxed), 1);

    srv.shutdown().await;
    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
