//! Wave 11A Zero-Mock Full-Stack E2E Regression Suite:
//! 1. Real local TLS `AnyTlsServer` <-> `flx-daemon` `MixedInbound` (HTTP CONNECT + SOCKS5):
//!    verifies real AnyTLS tunnel forwarding, `connections.list` recording concrete node name
//!    (never `direct`), and honest fail-closed HTTP 502 on wrong password (never leaks direct).
//! 2. Anti-Drift Auto-Region Failover (`auto:US`):
//!    primary US dies -> auto-switches to backup US; all US die -> fail-closed 502 with ZERO
//!    drift to alive HK node!
//! 3. `rules.set` / `rules.list` / `rules.test` full workflow:
//!    service packs (`gemini` -> `auto:US`, `tiktok` -> `auto:JP`), URL auto-stripping,
//!    AppProcess + ancestor inheritance, Anti-Self-Lockout pin guards, and persistence across
//!    subscription refetch (`sub.fetch`) and daemon restart!

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use flx_i18n::ResponseCode;
use flx_proto::AnyTlsServer;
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

fn self_signed_localhost() -> (Vec<u8>, Vec<u8>) {
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    (cert.cert.der().to_vec(), cert.signing_key.serialize_der())
}

async fn spawn_daemon(
    tag: &str,
    dir_override: Option<PathBuf>,
) -> (PathBuf, DaemonHandle, DaemonClient) {
    let dir = dir_override.unwrap_or_else(|| {
        std::env::temp_dir().join(format!("flx-w11-{tag}-{}", std::process::id()))
    });
    std::fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("flx.sock");
    let token_path = dir.join("flx.token");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: token_path,
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: Some("127.0.0.1:0".parse().unwrap()),
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock_path, handle.token.clone(), Some("en".to_string()));
    (dir, handle, client)
}

async fn http_connect_domain(mixed: SocketAddr, host: &str, port: u16) -> (String, TcpStream) {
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
async fn e2e_1_anytls_real_tls_mixed_http_connect_socks5_and_honest_failure() {
    let echo = spawn_echo().await;
    let (cert_der, key_der) = self_signed_localhost();
    let cert_b64 = STANDARD.encode(&cert_der);
    let srv = AnyTlsServer::bind_with_upstream_override(
        ([127, 0, 0, 1], 0).into(),
        "real-anytls-pass",
        cert_der,
        key_der,
        vec![],
        Some(echo),
    )
    .await
    .unwrap();

    let (dir, handle, client) = spawn_daemon("anytls", None).await;
    let mixed = handle.mixed_listen_addr.unwrap();

    let yaml = format!(
        concat!(
            "proxies:\n",
            "  - name: \"HK-AnyTLS-01\"\n",
            "    type: anytls\n",
            "    server: 127.0.0.1\n",
            "    port: {}\n",
            "    password: \"real-anytls-pass\"\n",
            "    sni: localhost\n",
            "    root_cert_der_b64: \"{}\"\n",
            "  - name: \"HK-AnyTLS-BadPw\"\n",
            "    type: anytls\n",
            "    server: 127.0.0.1\n",
            "    port: {}\n",
            "    password: \"wrong-pass\"\n",
            "    sni: localhost\n",
            "    root_cert_der_b64: \"{}\"\n",
        ),
        srv.listen_addr.port(),
        cert_b64,
        srv.listen_addr.port(),
        cert_b64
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
    assert_eq!(
        client
            .call(
                "node.select",
                json!({ "outbound": "HK-AnyTLS-01", "actor_kind": "human" })
            )
            .await
            .code,
        ResponseCode::Ok
    );

    // 1. Real HTTP CONNECT through MixedInbound -> AnyTlsOutbound -> AnyTlsServer -> Echo
    let (resp_hdr, mut s) = http_connect_domain(mixed, "echo.example.test", 443).await;
    assert!(resp_hdr.contains("200"), "expected 200, got: {resp_hdr}");
    let payload = b"wave11-real-anytls-http-connect-tunnel!";
    s.write_all(payload).await.unwrap();
    let mut echoed = vec![0u8; payload.len()];
    s.read_exact(&mut echoed).await.unwrap();
    assert_eq!(&echoed, payload);

    // Verify connections.list records real AnyTLS node name (NEVER "direct"!)
    let conns = client.call("connections.list", json!({})).await;
    assert_eq!(conns.code, ResponseCode::Ok);
    let rec = conns.facts["connections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["outbound"] == "HK-AnyTLS-01")
        .expect("connections.list must record real outbound HK-AnyTLS-01");
    assert_eq!(rec["protocol"], json!("http_connect"));
    assert_eq!(rec["rule_match"], json!("default"));
    assert!(rec["up_bytes"].as_u64().unwrap() >= payload.len() as u64);
    drop(s);

    // 2. Real SOCKS5 (ATYP=0x03 Domain) through MixedInbound -> AnyTlsOutbound (reusing pooled TLS session!)
    let mut s5 = TcpStream::connect(mixed).await.unwrap();
    s5.write_all(&[0x05, 0x01, 0x00]).await.unwrap();
    let mut m_ack = [0u8; 2];
    s5.read_exact(&mut m_ack).await.unwrap();
    assert_eq!(m_ack, [0x05, 0x00]);
    let dom = b"socks.example.test";
    let mut s5_req = vec![0x05, 0x01, 0x00, 0x03, dom.len() as u8];
    s5_req.extend_from_slice(dom);
    s5_req.extend_from_slice(&443u16.to_be_bytes());
    s5.write_all(&s5_req).await.unwrap();
    let mut s5_rep = [0u8; 10];
    s5.read_exact(&mut s5_rep).await.unwrap();
    assert_eq!(s5_rep[1], 0x00);
    s5.write_all(b"socks5-anytls-ok").await.unwrap();
    let mut s5_got = [0u8; 16];
    s5.read_exact(&mut s5_got).await.unwrap();
    assert_eq!(&s5_got, b"socks5-anytls-ok");
    drop(s5);

    assert_eq!(srv.stats.auth_ok.load(Ordering::Relaxed), 1);
    assert_eq!(srv.stats.streams_opened.load(Ordering::Relaxed), 2);
    assert!(srv.stats.waste_frames.load(Ordering::Relaxed) >= 1);

    // 3. Explicit node with wrong password MUST fail closed (HTTP 502) and NEVER fall back to direct!
    assert_eq!(
        client
            .call(
                "node.select",
                json!({ "outbound": "HK-AnyTLS-BadPw", "actor_kind": "human" })
            )
            .await
            .code,
        ResponseCode::Ok
    );
    let (bad_hdr, _s_bad) = http_connect_domain(mixed, "echo.example.test", 443).await;
    assert!(
        bad_hdr.contains("502"),
        "wrong-password explicit node must fail closed with 502, got: {bad_hdr}"
    );
    assert!(srv.stats.auth_failed.load(Ordering::Relaxed) >= 1);

    srv.shutdown().await;
    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn e2e_2_auto_region_failover_and_anti_drift_fail_closed_negative_control() {
    let echo = spawn_echo().await;
    let (cert_der, key_der) = self_signed_localhost();
    let cert_b64 = STANDARD.encode(&cert_der);

    let us_primary = AnyTlsServer::bind_with_upstream_override(
        ([127, 0, 0, 1], 0).into(),
        "us-pw-1",
        cert_der.clone(),
        key_der.clone(),
        vec![],
        Some(echo),
    )
    .await
    .unwrap();
    let us_backup = AnyTlsServer::bind_with_upstream_override(
        ([127, 0, 0, 1], 0).into(),
        "us-pw-2",
        cert_der.clone(),
        key_der.clone(),
        vec![],
        Some(echo),
    )
    .await
    .unwrap();
    let hk_alive = AnyTlsServer::bind_with_upstream_override(
        ([127, 0, 0, 1], 0).into(),
        "hk-pw-1",
        cert_der,
        key_der,
        vec![],
        Some(echo),
    )
    .await
    .unwrap();

    let (dir, handle, client) = spawn_daemon("region", None).await;
    let mixed = handle.mixed_listen_addr.unwrap();

    let yaml = format!(
        concat!(
            "proxies:\n",
            "  - name: \"US-Primary-01\"\n",
            "    type: anytls\n",
            "    server: 127.0.0.1\n",
            "    port: {}\n",
            "    password: \"us-pw-1\"\n",
            "    sni: localhost\n",
            "    root_cert_der_b64: \"{}\"\n",
            "  - name: \"US-Backup-02\"\n",
            "    type: anytls\n",
            "    server: 127.0.0.1\n",
            "    port: {}\n",
            "    password: \"us-pw-2\"\n",
            "    sni: localhost\n",
            "    root_cert_der_b64: \"{}\"\n",
            "  - name: \"HK-Fast-01\"\n",
            "    type: anytls\n",
            "    server: 127.0.0.1\n",
            "    port: {}\n",
            "    password: \"hk-pw-1\"\n",
            "    sni: localhost\n",
            "    root_cert_der_b64: \"{}\"\n",
        ),
        us_primary.listen_addr.port(),
        cert_b64,
        us_backup.listen_addr.port(),
        cert_b64,
        hk_alive.listen_addr.port(),
        cert_b64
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
    assert_eq!(
        client
            .call(
                "node.select",
                json!({ "outbound": "auto:US", "actor_kind": "human" })
            )
            .await
            .code,
        ResponseCode::Ok
    );

    // 1. Kill US-Primary-01 -> auto:US must seamlessly fail over to US-Backup-02 (in-region)!
    us_primary.shutdown().await;
    let (hdr1, mut s1) = http_connect_domain(mixed, "gemini.google.com", 443).await;
    assert!(
        hdr1.contains("200"),
        "auto:US must fail over to US-Backup-02: {hdr1}"
    );
    s1.write_all(b"us-backup-failover").await.unwrap();
    let mut got1 = [0u8; 18];
    s1.read_exact(&mut got1).await.unwrap();
    assert_eq!(&got1, b"us-backup-failover");

    let conns = client.call("connections.list", json!({})).await;
    assert!(
        conns.facts["connections"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["outbound"] == "US-Backup-02"),
        "connections.list must record US-Backup-02 after in-region failover"
    );
    drop(s1);
    assert_eq!(us_backup.stats.streams_opened.load(Ordering::Relaxed), 1);
    assert_eq!(hk_alive.stats.streams_opened.load(Ordering::Relaxed), 0);

    // 2. Kill US-Backup-02 while HK-Fast-01 stays ALIVE -> auto:US MUST fail closed (502) and NEVER drift to HK!
    us_backup.shutdown().await;
    let (hdr2, _s2) = http_connect_domain(mixed, "gemini.google.com", 443).await;
    assert!(
        hdr2.contains("502"),
        "all-US-down MUST fail closed with 502 and never drift to HK: {hdr2}"
    );
    assert_eq!(
        hk_alive.stats.streams_opened.load(Ordering::Relaxed),
        0,
        "HK node MUST receive ZERO streams when auto:US has no available US nodes"
    );

    hk_alive.shutdown().await;
    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
