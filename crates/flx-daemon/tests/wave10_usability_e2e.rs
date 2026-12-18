//! Wave 10A Real Usability Backend E2E Tests (Zero Mocks!):
//! 1. Real loopback HTTP subscription server -> `sub.fetch` (Base64 multi-protocol URIs + group +
//!    zero audit URL/token leak + SSRF/scheme/control-char/taint guards) & `nodes.remove`.
//! 2. Real loopback TCP listener -> `nodes.test_latency` (real RTT < 200ms, closed port, cache).
//! 3. `sysproxy.apply` (Human-only rejecting AI & UntrustedExternal; dry-run 0600 snapshot never
//!    overwritten on double-enable; clean restore removes snapshot; 0 host OS mutation).
//! 4. Real Mixed inbound HTTP CONNECT forwarding -> `traffic.stats` (> 0 bytes) & `connections.list`.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn spawn_test_daemon(
    tag: &str,
    with_profile: bool,
    with_mixed: bool,
) -> (PathBuf, DaemonHandle, DaemonClient) {
    let dir = std::env::temp_dir().join(format!("flx-w10-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("flx.sock");
    let token_path = dir.join("flx.token");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: token_path,
        profile_path: with_profile.then(|| dir.join("profile.json")),
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: with_mixed.then(|| "127.0.0.1:0".parse().unwrap()),
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock_path, handle.token.clone(), Some("en".to_string()));
    (dir, handle, client)
}

async fn spawn_http_sub_server(body: String) -> SocketAddr {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let payload = body.clone();
            tokio::spawn(async move {
                let mut req = [0u8; 2048];
                let _ = sock.read(&mut req).await;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    payload.len(),
                    payload
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });
    addr
}

async fn spawn_tcp_echo() -> SocketAddr {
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

#[tokio::test]
async fn wave10a_sub_fetch_ssrf_guard_redacted_audit_and_nodes_remove() {
    let vmess_json = json!({
        "v": "2", "ps": "Sub-VMess-JP", "add": "198.51.100.22", "port": "443",
        "id": "550e8400-e29b-41d4-a716-446655440000", "net": "ws", "tls": "tls"
    })
    .to_string();
    let raw_uris = format!(
        "vless://550e8400-e29b-41d4-a716-446655440000@198.51.100.11:443?security=tls&sni=edge.example#Sub-VLESS-HK\n\
         ss://{}@198.51.100.12:8388#Sub-SS-SG\n\
         trojan://secret-pass@198.51.100.13:443?sni=tj.example#Sub-Trojan-US\n\
         vmess://{}\n\
         hysteria2://hy2-pass@198.51.100.14:443?sni=hy2.example#Sub-Hy2-EU\n\
         unsupported-proto://bad-line-for-skip-test\n",
        STANDARD.encode("aes-256-gcm:ss-pass-123"),
        STANDARD.encode(vmess_json),
    );
    let sub_addr = spawn_http_sub_server(STANDARD.encode(&raw_uris)).await;
    let (dir, handle, client) = spawn_test_daemon("sub", true, false).await;
    let profile_path = dir.join("profile.json");

    // 1. Default SSRF, scheme & control-char negative controls (allow_loopback = false)
    for bad_url in [
        format!("http://{sub_addr}/feed?token=SECRET_SUB_TOK"),
        "http://localhost:8080/sub".to_string(),
        "http://[::1]:8080/sub".to_string(),
        "http://169.254.169.254/latest/meta-data/".to_string(),
        "file:///etc/passwd".to_string(),
        "https://sub.example.com/feed\r\nX-Inject: 1".to_string(),
    ] {
        let res = client.call("sub.fetch", json!({ "url": bad_url })).await;
        assert_eq!(res.code, ResponseCode::InvalidArgument, "url={bad_url:?}");
    }

    // 2. UntrustedExternal is rejected fail-closed
    let tainted = client
        .call(
            "sub.fetch",
            json!({ "url": "https://sub.example.com/feed", "actor_kind": "ai", "trust": "untrusted_external" }),
        )
        .await;
    assert_eq!(tainted.code, ResponseCode::Unauthorized);

    // 3. Test-only loopback fetch of real Base64 subscription with secret query token
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);
    let secret = "SUPER_SECRET_SUB_QUERY_TOKEN_987654";
    let fetch = client
        .call(
            "sub.fetch",
            json!({
                "url": format!("http://{sub_addr}/api/v1/subscribe?token={secret}&flag=sr"),
                "group": "Airport-Alpha",
                "timeout_secs": 5,
                "actor_kind": "human",
                "actor_id": "owner"
            }),
        )
        .await;
    assert_eq!(fetch.code, ResponseCode::Ok, "sub.fetch: {fetch:?}");
    assert_eq!(fetch.facts["group"], json!("Airport-Alpha"));
    assert_eq!(fetch.facts["imported_count"], json!(5));
    assert_eq!(fetch.facts["skipped_count"], json!(1));
    assert_eq!(fetch.facts["warnings"].as_array().unwrap().len(), 1);
    assert!(fetch.facts["total_nodes"].as_u64().unwrap() >= 7);

    let nodes = client.call("nodes.list", json!({})).await;
    let hk = nodes.facts["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["name"] == "Sub-VLESS-HK")
        .expect("Sub-VLESS-HK present");
    assert_eq!(hk["group"], json!("Airport-Alpha"));
    let disk_profile = std::fs::read_to_string(&profile_path).unwrap();
    assert!(disk_profile.contains("Airport-Alpha") && !disk_profile.contains(secret));

    // Audit log records host + counts and ZERO subscription URL/query credentials
    let audit = client.call("audit.list", json!({})).await;
    let audit_raw = serde_json::to_string(&audit.facts["entries"]).unwrap();
    assert!(audit_raw.contains("sub_fetch") && audit_raw.contains("host=127.0.0.1"));
    assert!(!audit_raw.contains(secret) && !audit_raw.contains("/api/v1/subscribe"));

    // 4. nodes.remove: forbid "direct", reject UntrustedExternal, remove active node -> fallback to "direct"
    assert_eq!(
        client
            .call("nodes.remove", json!({ "name": "direct" }))
            .await
            .code,
        ResponseCode::InvalidArgument
    );
    assert_eq!(
        client
            .call(
                "nodes.remove",
                json!({ "name": "Sub-VLESS-HK", "trust": "untrusted_external" })
            )
            .await
            .code,
        ResponseCode::Unauthorized
    );
    assert_eq!(
        client
            .call(
                "node.select",
                json!({ "outbound": "Sub-VLESS-HK", "actor_kind": "human" })
            )
            .await
            .code,
        ResponseCode::Ok
    );
    let rm = client
        .call(
            "nodes.remove",
            json!({ "name": "Sub-VLESS-HK", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(rm.code, ResponseCode::Ok);
    assert_eq!(rm.facts["removed"], json!(true));
    assert_eq!(rm.facts["fell_back_to_direct"], json!(true));
    assert_eq!(rm.facts["selected_outbound"], json!("direct"));

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave10a_nodes_test_latency_real_tcp_probe_and_cache() {
    let live_addr = spawn_tcp_echo().await;
    let tmp_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let closed_port = tmp_listener.local_addr().unwrap().port();
    drop(tmp_listener);

    let (dir, handle, client) = spawn_test_daemon("lat", false, false).await;
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);
    let payload = format!(
        "vless://550e8400-e29b-41d4-a716-446655440000@127.0.0.1:{}#Live-Node\n\
         vless://550e8400-e29b-41d4-a716-446655440000@127.0.0.1:{closed_port}#Dead-Node\n",
        live_addr.port()
    );
    assert_eq!(
        client
            .call("nodes.import", json!({ "payload": payload }))
            .await
            .code,
        ResponseCode::Ok
    );

    let lat = client
        .call(
            "nodes.test_latency",
            json!({ "names": ["direct", "Live-Node", "Dead-Node"], "timeout_ms": 1000 }),
        )
        .await;
    assert_eq!(lat.code, ResponseCode::Ok);
    assert_eq!(lat.facts["tested_count"], json!(3));
    assert_eq!(lat.facts["reachable_count"], json!(2));

    let results = lat.facts["results"].as_array().unwrap();
    let direct_r = results.iter().find(|r| r["name"] == "direct").unwrap();
    assert_eq!(direct_r["reachable"], json!(true));
    assert_eq!(direct_r["rtt_ms"], json!(0));

    let live_r = results.iter().find(|r| r["name"] == "Live-Node").unwrap();
    assert_eq!(live_r["reachable"], json!(true));
    assert!(live_r["rtt_ms"].as_u64().unwrap() < 200);

    let dead_r = results.iter().find(|r| r["name"] == "Dead-Node").unwrap();
    assert_eq!(dead_r["reachable"], json!(false));
    assert!(dead_r["error"].is_string());

    let list = client.call("nodes.list", json!({})).await;
    let live_node = list.facts["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["name"] == "Live-Node")
        .unwrap();
    assert!(live_node["last_rtt_ms"].as_u64().is_some());

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave10a_sysproxy_apply_human_only_and_dry_run_0600_snapshot() {
    let (dir, handle, client) = spawn_test_daemon("sp", false, true).await;
    // Test safety iron law: ALWAYS dry-run so host Mac networksetup is NEVER modified!
    handle.runtime.set_sysproxy_dry_run(true);
    let snap_path = handle.runtime.sysproxy_snapshot_path();

    // 1. AI actor and UntrustedExternal MUST be rejected with UNAUTHORIZED
    assert_eq!(
        client
            .call(
                "sysproxy.apply",
                json!({ "enable": true, "actor_kind": "ai", "actor_id": "bot" })
            )
            .await
            .code,
        ResponseCode::Unauthorized
    );
    assert_eq!(
        client
            .call(
                "sysproxy.apply",
                json!({ "enable": true, "actor_kind": "human", "trust": "untrusted_external" })
            )
            .await
            .code,
        ResponseCode::Unauthorized
    );

    // 2. Human enable writes 0600 snapshot file; second enable NEVER overwrites original snapshot
    let on1 = client
        .call(
            "sysproxy.apply",
            json!({ "enable": true, "actor_kind": "human", "actor_id": "owner" }),
        )
        .await;
    assert_eq!(on1.code, ResponseCode::Ok);
    assert_eq!(on1.facts["sysproxy_enabled"], json!(true));
    assert_eq!(on1.facts["snapshot_exists"], json!(true));
    assert_eq!(on1.facts["dry_run"], json!(true));
    assert!(snap_path.exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&snap_path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    let snap_bytes_first = std::fs::read(&snap_path).unwrap();

    let on2 = client
        .call(
            "sysproxy.apply",
            json!({ "enable": true, "actor_kind": "human", "actor_id": "owner" }),
        )
        .await;
    assert_eq!(on2.code, ResponseCode::Ok);
    assert_eq!(std::fs::read(&snap_path).unwrap(), snap_bytes_first);

    // 3. Human disable restores & deletes snapshot file
    let off = client
        .call(
            "sysproxy.apply",
            json!({ "enable": false, "actor_kind": "human", "actor_id": "owner" }),
        )
        .await;
    assert_eq!(off.code, ResponseCode::Ok);
    assert_eq!(off.facts["sysproxy_enabled"], json!(false));
    assert_eq!(off.facts["snapshot_exists"], json!(false));
    assert!(!snap_path.exists());

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave10a_traffic_stats_and_connections_list_over_real_mixed_proxy() {
    let echo_addr = spawn_tcp_echo().await;
    let (dir, handle, client) = spawn_test_daemon("traf", false, true).await;
    let mixed_addr = handle.mixed_listen_addr.expect("mixed listen addr");

    let mut stream = TcpStream::connect(mixed_addr).await.unwrap();
    let connect_req = format!(
        "CONNECT 127.0.0.1:{} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n",
        echo_addr.port(),
        echo_addr.port()
    );
    stream.write_all(connect_req.as_bytes()).await.unwrap();
    let mut hdr = Vec::new();
    let mut b = [0u8; 1];
    while !hdr.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut b).await.unwrap();
        hdr.push(b[0]);
    }
    assert!(String::from_utf8_lossy(&hdr).contains("200"));

    let payload = b"wave10a-real-mixed-traffic-accounting-payload-1234567890!";
    stream.write_all(payload).await.unwrap();
    let mut echoed = vec![0u8; payload.len()];
    stream.read_exact(&mut echoed).await.unwrap();
    assert_eq!(echoed, payload);

    let stats = client.call("traffic.stats", json!({})).await;
    assert_eq!(stats.code, ResponseCode::Ok);
    assert!(stats.facts["total_up_bytes"].as_u64().unwrap() >= payload.len() as u64);
    assert!(stats.facts["total_down_bytes"].as_u64().unwrap() >= payload.len() as u64);
    assert!(stats.facts["active_connections"].as_u64().unwrap() >= 1);

    let conns = client.call("connections.list", json!({})).await;
    assert_eq!(conns.code, ResponseCode::Ok);
    let expected_target = format!("127.0.0.1:{}", echo_addr.port());
    let conn = conns.facts["connections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["target"] == expected_target)
        .expect("real proxied connection must appear in connections.list");
    assert_eq!(conn["protocol"], json!("http_connect"));
    assert_eq!(conn["outbound"], json!("direct"));
    assert!(conn["up_bytes"].as_u64().unwrap() >= payload.len() as u64);
    assert!(conn["down_bytes"].as_u64().unwrap() >= payload.len() as u64);
    assert_eq!(conn["active"], json!(true));

    drop(stream);
    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
