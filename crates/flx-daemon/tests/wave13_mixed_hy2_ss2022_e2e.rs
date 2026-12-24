//! Wave 13A Zero-Mock Daemon MixedInbound E2E Suite (`flx-daemon`):
//! Real `MixedInbound` HTTP CONNECT forwarding over Hysteria2 QUIC (`PinnedCertVerifier` +
//! HTTP/3 `/auth` 233) and Shadowsocks-2022 (`2022-blake3-chacha20-poly1305` auto-routed from
//! Clash YAML `type: ss`), plus fail-closed wrong-credential rejection (never silent `direct`).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use flx_i18n::ResponseCode;
use flx_proto::{
    BrutalConfig, Hysteria2Server, Ss2022Cipher, Ss2022Server, sha256_cert_fingerprint_hex,
};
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

async fn spawn_daemon(dir: PathBuf) -> (DaemonHandle, DaemonClient) {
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
    (handle, client)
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
async fn e2e_1_mixed_inbound_hy2_quic_and_ss2022_forwarding_plus_wrong_cred_reject() {
    let echo = spawn_echo().await;
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let cert_der = cert.cert.der().to_vec();
    let cert_pin = sha256_cert_fingerprint_hex(&cert_der);
    let hy2_srv = Hysteria2Server::bind_with_upstream_override(
        ([127, 0, 0, 1], 0).into(),
        "hy2-mixed-secret",
        BrutalConfig::default(),
        cert_der,
        cert.signing_key.serialize_der(),
        Some(echo),
    )
    .await
    .unwrap();

    let ss_psk = vec![0x5Au8; 32];
    let ss_psk_b64 = STANDARD.encode(&ss_psk);
    let bad_psk_b64 = STANDARD.encode(vec![0x99u8; 32]);
    let ss22_srv = Ss2022Server::bind_with_upstream_override(
        ([127, 0, 0, 1], 0).into(),
        Ss2022Cipher::Blake3ChaCha20Poly1305,
        ss_psk,
        Some(echo),
    )
    .await
    .unwrap();

    let dir = std::env::temp_dir().join(format!("flx-w13-hy2ss-{}", std::process::id()));
    let (handle, client) = spawn_daemon(dir.clone()).await;
    let mixed = handle.mixed_listen_addr.unwrap();

    let yaml = format!(
        concat!(
            "proxies:\n",
            "  - name: \"US-Hy2-OK\"\n",
            "    type: hysteria2\n",
            "    server: 127.0.0.1\n",
            "    port: {hy2_port}\n",
            "    password: \"hy2-mixed-secret\"\n",
            "    sni: localhost\n",
            "    pin-sha256: \"{cert_pin}\"\n",
            "  - name: \"US-Hy2-BadPw\"\n",
            "    type: hysteria2\n",
            "    server: 127.0.0.1\n",
            "    port: {hy2_port}\n",
            "    password: \"wrong-hy2-secret\"\n",
            "    sni: localhost\n",
            "    pin-sha256: \"{cert_pin}\"\n",
            "  - name: \"JP-SS22-OK\"\n",
            "    type: ss\n",
            "    server: 127.0.0.1\n",
            "    port: {ss_port}\n",
            "    cipher: 2022-blake3-chacha20-poly1305\n",
            "    password: \"{ss_psk_b64}\"\n",
            "  - name: \"JP-SS22-BadPsk\"\n",
            "    type: ss\n",
            "    server: 127.0.0.1\n",
            "    port: {ss_port}\n",
            "    cipher: 2022-blake3-chacha20-poly1305\n",
            "    password: \"{bad_psk_b64}\"\n",
        ),
        hy2_port = hy2_srv.listen_addr.port(),
        ss_port = ss22_srv.listen_addr.port(),
        cert_pin = cert_pin,
        ss_psk_b64 = ss_psk_b64,
        bad_psk_b64 = bad_psk_b64,
    );
    assert_eq!(
        client
            .call(
                "nodes.import",
                json!({ "payload": yaml, "actor_kind": "human" }),
            )
            .await
            .code,
        ResponseCode::Ok
    );

    // 1. Positive Hysteria2 HTTP CONNECT through MixedInbound
    client
        .call(
            "node.select",
            json!({ "outbound": "US-Hy2-OK", "actor_kind": "human" }),
        )
        .await;
    let (hdr, mut s) = http_connect(mixed, "echo.hy2.test", 443).await;
    assert!(hdr.contains("200"), "expected 200 via Hy2, got {hdr}");
    s.write_all(b"mixed-hy2-quic!").await.unwrap();
    let mut got = [0u8; 15];
    s.read_exact(&mut got).await.unwrap();
    assert_eq!(&got, b"mixed-hy2-quic!");
    drop(s);
    assert_eq!(hy2_srv.stats.streams_opened.load(Ordering::Relaxed), 1);

    // 2. Negative Hysteria2 wrong password -> MUST 502 fail-closed (never silent direct!)
    client
        .call(
            "node.select",
            json!({ "outbound": "US-Hy2-BadPw", "actor_kind": "human" }),
        )
        .await;
    let (bad_hdr, _) = http_connect(mixed, "echo.hy2.badpw.test", 443).await;
    assert!(
        bad_hdr.contains("502"),
        "wrong Hy2 password must return 502 fail-closed, got {bad_hdr}"
    );
    assert!(hy2_srv.stats.auth_failed.load(Ordering::Relaxed) >= 1);

    // 3. Positive SS-2022 ChaCha20 HTTP CONNECT through MixedInbound
    client
        .call(
            "node.select",
            json!({ "outbound": "JP-SS22-OK", "actor_kind": "human" }),
        )
        .await;
    let (hdr2, mut s2) = http_connect(mixed, "echo.ss22.test", 443).await;
    assert!(hdr2.contains("200"), "expected 200 via SS2022, got {hdr2}");
    s2.write_all(b"mixed-ss2022-ok").await.unwrap();
    let mut got2 = [0u8; 15];
    s2.read_exact(&mut got2).await.unwrap();
    assert_eq!(&got2, b"mixed-ss2022-ok");
    drop(s2);
    assert_eq!(ss22_srv.stats.streams_opened.load(Ordering::Relaxed), 1);

    // 4. Negative SS-2022 wrong PSK -> MUST 502 fail-closed
    client
        .call(
            "node.select",
            json!({ "outbound": "JP-SS22-BadPsk", "actor_kind": "human" }),
        )
        .await;
    let (bad_hdr2, _) = http_connect(mixed, "echo.ss22.badpsk.test", 443).await;
    assert!(
        bad_hdr2.contains("502"),
        "wrong SS2022 PSK must return 502 fail-closed, got {bad_hdr2}"
    );
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(ss22_srv.stats.auth_failed.load(Ordering::Relaxed) >= 1);

    hy2_srv.shutdown().await;
    ss22_srv.shutdown().await;
    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
