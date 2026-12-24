//! Wave 17A Zero-Mock Daemon E2E Suite (`flx-daemon`):
//! 1. `MixedInbound` real data-plane forwarding for **VMess AEAD** and **TUIC v5** + wrong-credential fail-closed.
//! 2. Standard **WireGuard + AmneziaWG `.conf`** direct import -> directly dialable `WireGuardOutbound`
//!    with strict `PrivateKey` & `PresharedKey` redaction across Debug, JSON, `nodes.list`, and `audit.list`.
//! 3. Zero-config `pair.create` with NO user-supplied `relay_url` auto-selecting from built-in `RelayPool`.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_core::OutboundDialer;
use flx_core::config::import::import_with_report;
use flx_core::config::wg_quick::parse_wg_quick_conf;
use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use flx_i18n::ResponseCode;
use flx_proto::{
    TuicServer, VmessServer, WireGuardDialer, generate_wg_keypair, parse_uuid,
    sha256_cert_fingerprint_hex,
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

async fn spawn_daemon(tag: &str) -> (PathBuf, DaemonHandle, DaemonClient) {
    let dir = std::env::temp_dir().join(format!("flx-w17a-{tag}-{}", std::process::id()));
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
async fn e2e_1_mixed_inbound_vmess_aead_and_tuic_v5_forwarding_plus_wrong_cred_reject() {
    let echo = spawn_echo().await;
    let vmess_uuid_str = "550e8400-e29b-41d4-a716-446655440000";
    let wrong_uuid_str = "99999999-e29b-41d4-a716-446655440000";
    let vmess_uuid = parse_uuid(vmess_uuid_str).unwrap();
    let vmess_srv = VmessServer::bind_with_upstream_override(
        ([127, 0, 0, 1], 0).into(),
        vmess_uuid,
        Some(echo),
    )
    .await
    .unwrap();

    let tuic_uuid_str = "11111111-2222-3333-4444-555555555555";
    let tuic_uuid = parse_uuid(tuic_uuid_str).unwrap();
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    let cert_der = cert.cert.der().to_vec();
    let cert_pin = sha256_cert_fingerprint_hex(&cert_der);
    let tuic_srv = TuicServer::bind_with_upstream_override(
        ([127, 0, 0, 1], 0).into(),
        tuic_uuid,
        "tuic-secret-17a",
        cert_der,
        cert.signing_key.serialize_der(),
        Some(echo),
    )
    .await
    .unwrap();

    let (dir, handle, client) = spawn_daemon("vmess-tuic").await;
    let mixed = handle.mixed_listen_addr.unwrap();

    // Import VMess via standard vmess://<base64-json> URI and TUIC via tuic:// URI + Clash YAML
    let vmess_ok_uri = format!(
        "vmess://{}",
        STANDARD.encode(
            json!({
                "v": "2",
                "ps": "VMess-OK",
                "add": "127.0.0.1",
                "port": vmess_srv.listen_addr.port(),
                "id": vmess_uuid_str,
                "scy": "aes-128-gcm",
                "net": "tcp"
            })
            .to_string()
        )
    );
    let vmess_bad_uri = format!(
        "vmess://{}",
        STANDARD.encode(
            json!({
                "v": "2",
                "ps": "VMess-BadUUID",
                "add": "127.0.0.1",
                "port": vmess_srv.listen_addr.port(),
                "id": wrong_uuid_str,
                "net": "tcp"
            })
            .to_string()
        )
    );
    let tuic_ok_uri = format!(
        "tuic://{tuic_uuid_str}:tuic-secret-17a@127.0.0.1:{}?sni=localhost&pin_sha256={cert_pin}#TUIC-OK",
        tuic_srv.listen_addr.port()
    );
    let tuic_bad_uri = format!(
        "tuic://{tuic_uuid_str}:wrong-tuic-pass@127.0.0.1:{}?sni=localhost&pin_sha256={cert_pin}#TUIC-BadPw",
        tuic_srv.listen_addr.port()
    );
    let bundle = format!("{vmess_ok_uri}\n{vmess_bad_uri}\n{tuic_ok_uri}\n{tuic_bad_uri}\n");
    assert_eq!(
        client
            .call(
                "nodes.import",
                json!({ "payload": bundle, "actor_kind": "human" })
            )
            .await
            .code,
        ResponseCode::Ok
    );

    // 1. Positive VMess AEAD via MixedInbound HTTP CONNECT
    client
        .call(
            "node.select",
            json!({ "outbound": "VMess-OK", "actor_kind": "human" }),
        )
        .await;
    let (hdr, mut s) = http_connect(mixed, "echo.vmess.test", 443).await;
    assert!(hdr.contains("200"), "expected 200 via VMess, got {hdr}");
    s.write_all(b"mixed-vmess-aead-ok!").await.unwrap();
    let mut got = [0u8; 20];
    s.read_exact(&mut got).await.unwrap();
    assert_eq!(&got, b"mixed-vmess-aead-ok!");
    drop(s);
    assert_eq!(vmess_srv.stats.streams_opened.load(Ordering::Relaxed), 1);

    // 2. Negative VMess AEAD wrong UUID -> MUST 502 fail-closed
    client
        .call(
            "node.select",
            json!({ "outbound": "VMess-BadUUID", "actor_kind": "human" }),
        )
        .await;
    let (bad_hdr, _) = http_connect(mixed, "echo.vmess.bad.test", 443).await;
    assert!(
        bad_hdr.contains("502"),
        "wrong VMess UUID must 502, got {bad_hdr}"
    );
    assert!(vmess_srv.stats.auth_failed.load(Ordering::Relaxed) >= 1);

    // 3. Positive TUIC v5 via MixedInbound HTTP CONNECT
    client
        .call(
            "node.select",
            json!({ "outbound": "TUIC-OK", "actor_kind": "human" }),
        )
        .await;
    let (hdr2, mut s2) = http_connect(mixed, "echo.tuic.test", 443).await;
    assert!(hdr2.contains("200"), "expected 200 via TUIC, got {hdr2}");
    s2.write_all(b"mixed-tuic-v5-ok!").await.unwrap();
    let mut got2 = [0u8; 17];
    s2.read_exact(&mut got2).await.unwrap();
    assert_eq!(&got2, b"mixed-tuic-v5-ok!");
    drop(s2);
    assert_eq!(tuic_srv.stats.streams_opened.load(Ordering::Relaxed), 1);

    // 4. Negative TUIC v5 wrong password -> server rejects & tears down QUIC tunnel (no echo!)
    client
        .call(
            "node.select",
            json!({ "outbound": "TUIC-BadPw", "actor_kind": "human" }),
        )
        .await;
    let (_hdr3, mut s3) = http_connect(mixed, "echo.tuic.bad.test", 443).await;
    let _ = s3.write_all(b"should-fail").await;
    let mut sink = [0u8; 11];
    assert!(
        tokio::time::timeout(Duration::from_millis(500), s3.read_exact(&mut sink))
            .await
            .map_or(true, |r| r.is_err()),
        "wrong TUIC password must never echo data"
    );
    tokio::time::sleep(Duration::from_millis(30)).await;
    assert!(tuic_srv.stats.auth_failed.load(Ordering::Relaxed) >= 1);

    vmess_srv.shutdown().await;
    tuic_srv.shutdown().await;
    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn e2e_2_wireguard_amneziawg_conf_direct_import_dialable_and_strictly_redacted() {
    let (priv_bytes, _pub_a) = generate_wg_keypair().unwrap();
    let (_priv_b, peer_pub_bytes) = generate_wg_keypair().unwrap();
    let psk_bytes = [0x7Bu8; 32];
    let priv_b64 = STANDARD.encode(priv_bytes);
    let peer_pub_b64 = STANDARD.encode(peer_pub_bytes);
    let psk_b64 = STANDARD.encode(psk_bytes);

    let wg_conf = format!(
        "[Interface]\n\
         PrivateKey = {priv_b64}\n\
         Address = 10.77.0.2/32, fd77::2/128\n\
         DNS = 1.1.1.1\n\
         MTU = 1360\n\
         Jc = 4\n\
         Jmin = 40\n\
         Jmax = 70\n\
         S1 = 16\n\
         S2 = 24\n\
         H1 = 100001\n\
         H2 = 100002\n\
         H3 = 100003\n\
         H4 = 100004\n\n\
         [Peer]\n\
         ; AmneziaWG exit peer\n\
         PublicKey = {peer_pub_b64}\n\
         PresharedKey = {psk_b64}\n\
         AllowedIPs = 0.0.0.0/0, ::/0\n\
         Endpoint = 127.0.0.1:51820\n\
         PersistentKeepalive = 25\n"
    );

    // 1. Direct parse + zero-manual-conversion WireGuardDialer build (with AmneziaWG enabled!)
    let parsed = parse_wg_quick_conf(&wg_conf).unwrap();
    assert_eq!(parsed.interface.amnezia.jc, Some(4));
    assert_eq!(parsed.interface.amnezia.h4, Some(100004));
    let report = import_with_report(&wg_conf).unwrap();
    assert_eq!(report.format, "wg_quick_conf");
    assert_eq!(report.nodes.len(), 1);
    let wg_node = &report.nodes[0];
    let built = WireGuardDialer
        .build(wg_node)
        .expect("directly dialable WireGuardOutbound");
    assert_eq!(built.protocol(), flx_core::OutboundProtocol::WireGuard);

    // 2. Strict redaction across Debug, ImportReport JSON, daemon nodes.list, and audit.list!
    let dbg_cfg = format!("{parsed:?}");
    let dbg_node = format!("{wg_node:?}");
    let dbg_built = format!("{built:?}");
    let json_report = serde_json::to_string(&report).unwrap();
    for (label, text) in [
        ("WgQuickConfig Debug", dbg_cfg.as_str()),
        ("OutboundNode Debug", dbg_node.as_str()),
        ("WireGuardOutbound Debug", dbg_built.as_str()),
        ("ImportReport JSON", json_report.as_str()),
    ] {
        assert!(!text.contains(&priv_b64), "{label} leaked PrivateKey!");
        assert!(!text.contains(&psk_b64), "{label} leaked PresharedKey!");
    }

    let (dir, handle, client) = spawn_daemon("wg-redact").await;
    let imp = client
        .call(
            "nodes.import",
            json!({ "payload": wg_conf, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(imp.code, ResponseCode::Ok);
    let nodes_json = serde_json::to_string(&client.call("nodes.list", json!({})).await).unwrap();
    let audit_json = serde_json::to_string(&client.call("audit.list", json!({})).await).unwrap();
    assert!(
        !nodes_json.contains(&priv_b64),
        "nodes.list leaked PrivateKey"
    );
    assert!(
        !nodes_json.contains(&psk_b64),
        "nodes.list leaked PresharedKey"
    );
    assert!(
        !audit_json.contains(&priv_b64),
        "audit.list leaked PrivateKey"
    );
    assert!(
        !audit_json.contains(&psk_b64),
        "audit.list leaked PresharedKey"
    );

    // 3. Zero-config `pair.create` with NO relay_url -> auto-selects from built-in RelayPool!
    let pair = client
        .call(
            "pair.create",
            json!({ "actor_kind": "human", "ttl_secs": 120 }),
        )
        .await;
    assert_eq!(pair.code, ResponseCode::Ok);
    assert_eq!(pair.facts["relay_auto_selected"], json!(true));
    let uri = pair.facts["uri"].as_str().unwrap();
    let inspected = client.call("pair.inspect", json!({ "uri": uri })).await;
    assert_eq!(inspected.code, ResponseCode::Ok);
    assert_eq!(inspected.facts["valid"], json!(true));

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
