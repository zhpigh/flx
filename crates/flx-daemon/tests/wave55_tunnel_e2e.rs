//! Wave 55 zero-mock real TCP E2E tests for `flx-link-core` transparent forwarding pipe:
//! 1. Real local TCP echo server -> `tunnel.open` (via `link_core`) -> bidirectional binary echo
//!    -> live `bytes_tx`/`bytes_rx` growth -> `tunnel.list` -> `tunnel.close` -> refused & empty.
//! 2. Negative SSRF & security matrix (loopback off by default, metadata, NAT64, 6to4, Teredo,
//!    SIIT, `%zone`, control chars, port 0, `untrusted_external`, `deny_unknown`, `via_circle`,
//!    and `StrictHold` fail-closed boundary).
//! 3. Real TTL expiration (`ttl_secs = 1`), `MAX_TUNNELS = 64` cap, and daemon shutdown release.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use flx_core::{
    Actor, OutagePolicy, OutboundGroupSpec, OutboundGroupStrategy, OutboundNode, OutboundProtocol,
};
use flx_daemon::link_core::{LinkCoreClient, close_tunnel, list_tunnels, open_tunnel};
use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, MAX_TUNNELS, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

fn unique_tmp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "flx-w55-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn spawn_daemon(tag: &str) -> (DaemonHandle, DaemonClient, LinkCoreClient, PathBuf) {
    let dir = unique_tmp_dir(tag);
    let sock = dir.join("flx.sock");
    let tok_file = dir.join("flx.token");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok_file.clone(),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(10),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let token = std::fs::read_to_string(&tok_file)
        .unwrap()
        .trim()
        .to_string();
    let client = DaemonClient::new(&sock, token.clone(), Some("en".into()));
    let link = LinkCoreClient::new(&sock, token, Some("en".into()));
    (handle, client, link, dir)
}

async fn spawn_real_echo_server() -> (SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                while let Ok(n) = stream.read(&mut buf).await {
                    if n == 0 || stream.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    (addr, task)
}

#[tokio::test]
async fn wave55_real_tcp_echo_counters_list_and_close() {
    let (echo_addr, echo_task) = spawn_real_echo_server().await;
    let (handle, _client, link, dir) = spawn_daemon("echo").await;
    handle.runtime.tunnels.set_allow_loopback_for_test(true);

    // 1. Open transparent TCP tunnel via flx_daemon::link_core facade.
    let opened = open_tunnel(
        &link,
        "127.0.0.1",
        echo_addr.port(),
        Some("direct"),
        Some(60),
        Some("mgo"),
    )
    .await;
    assert!(opened.ok, "{opened:?}");
    assert_eq!(opened.code, ResponseCode::Ok);
    let tunnel_id = opened.facts["tunnel_id"].as_str().unwrap().to_string();
    let listen_addr = opened.facts["listen_addr"].as_str().unwrap().to_string();
    let expires_at = opened.facts["expires_at"].as_u64().unwrap();
    assert!(listen_addr.starts_with("127.0.0.1:"), "{listen_addr}");
    assert!(expires_at > 0);

    // 2. Connect real TCP stream, push binary + UTF-8 bytes, verify exact echo.
    let mut stream = TcpStream::connect(&listen_addr).await.unwrap();
    let mut payload = Vec::with_capacity(4096);
    for i in 0..4096usize {
        payload.push((i % 251) as u8);
    }
    stream.write_all(&payload).await.unwrap();
    let mut echoed = vec![0u8; payload.len()];
    stream.read_exact(&mut echoed).await.unwrap();
    assert_eq!(echoed, payload);

    // 3. Verify live tunnel.list visibility & real-time active_conns / bytes_tx / bytes_rx.
    let listed = list_tunnels(&link).await;
    assert_eq!(listed.code, ResponseCode::Ok);
    assert_eq!(listed.facts["count"], 1);
    let item = &listed.facts["tunnels"][0];
    assert_eq!(item["tunnel_id"], tunnel_id);
    assert_eq!(item["target_host"], "127.0.0.1");
    assert_eq!(item["target_port"], echo_addr.port());
    assert_eq!(item["listen_addr"], listen_addr);
    assert_eq!(item["owner_app"], "mgo");
    assert_eq!(item["via"], "direct");
    assert_eq!(item["expires_at"], expires_at);
    assert_eq!(item["active_conns"], 1);
    assert!(item["bytes_tx"].as_u64().unwrap() >= payload.len() as u64);
    assert!(item["bytes_rx"].as_u64().unwrap() >= payload.len() as u64);

    // 4. Close tunnel -> active stream terminates, new connects refused, list empty.
    let closed = close_tunnel(&link, &tunnel_id).await;
    assert_eq!(closed.code, ResponseCode::Ok);
    assert_eq!(closed.facts["closed"], true);

    let mut eof_buf = [0u8; 16];
    let read_res = tokio::time::timeout(Duration::from_secs(1), stream.read(&mut eof_buf)).await;
    assert!(matches!(read_res, Ok(Ok(0)) | Ok(Err(_))));
    drop(stream);

    assert!(TcpStream::connect(&listen_addr).await.is_err());

    let after = list_tunnels(&link).await;
    assert_eq!(after.code, ResponseCode::Ok);
    assert_eq!(after.facts["count"], 0);
    assert_eq!(after.facts["tunnels"].as_array().unwrap().len(), 0);

    // Closing again returns NotFound.
    let missing = close_tunnel(&link, &tunnel_id).await;
    assert_eq!(missing.code, ResponseCode::NotFound);

    handle.shutdown().await;
    echo_task.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave55_ssrf_taint_strict_hold_and_circle_guards() {
    let (handle, client, _link, dir) = spawn_daemon("guards").await;
    // Default: allow_loopback is FALSE.
    assert!(!handle.runtime.tunnels.allow_loopback());

    // 1. SSRF & malformed targets MUST be hard-rejected.
    let bad_targets = [
        json!({ "target": "127.0.0.1:8080" }),
        json!({ "target_host": "127.0.0.1", "target_port": 8080 }),
        json!({ "target_host": "::1", "target_port": 8080 }),
        json!({ "target_host": "localhost", "target_port": 8080 }),
        json!({ "target_host": "169.254.169.254", "target_port": 80 }),
        json!({ "target_host": "64:ff9b::127.0.0.1", "target_port": 80 }),
        json!({ "target": "[64:ff9b::127.0.0.1]:80" }),
        json!({ "target_host": "2002:7f00:0001::", "target_port": 80 }),
        json!({ "target_host": "2001:0000::1", "target_port": 80 }),
        json!({ "target_host": "::ffff:0:127.0.0.1", "target_port": 80 }),
        json!({ "target": "[fe80::1%eth0]:80" }),
        json!({ "target_host": "[fe80::1%eth0]", "target_port": 80 }),
        json!({ "target_host": "example.com\r\n", "target_port": 443 }),
        json!({ "target": "example.com:0" }),
        json!({ "target_host": "example.com", "target_port": 0 }),
        json!({ "target_host": "100.64.0.5", "target_port": 22 }),
        json!({ "target_host": "1.1.1.1", "target_port": 443, "ttl_secs": 0 }),
        json!({ "target_host": "1.1.1.1", "target_port": 443, "ttl_secs": 86401 }),
        // RPC must never allow self-enabling allow_loopback or unknown keys.
        json!({ "target_host": "127.0.0.1", "target_port": 80, "allow_loopback": true }),
        json!({ "target_host": "1.1.1.1", "target_port": 443, "unknown_field": 1 }),
    ];
    for params in bad_targets {
        let env = client.call("tunnel.open", params.clone()).await;
        assert_eq!(
            env.code,
            ResponseCode::InvalidArgument,
            "expected InvalidArgument for {params}, got {env:?}"
        );
    }

    // 2. untrusted_external MUST be hard-rejected across open / list / close.
    for (method, params) in [
        (
            "tunnel.open",
            json!({ "target_host": "1.1.1.1", "target_port": 443, "trust": "untrusted_external" }),
        ),
        ("tunnel.list", json!({ "trust": "untrusted_external" })),
        (
            "tunnel.close",
            json!({ "tunnel_id": "tun-1-deadbeef", "trust": "untrusted_external" }),
        ),
    ] {
        let env = client.call(method, params).await;
        assert_eq!(env.code, ResponseCode::Unauthorized, "{method}: {env:?}");
    }

    // 3. via_circle allows paired 100.64.x.y ONLY in that circle; rejects unpaired 100.64.x.y.
    let human = Actor::Human("owner".into());
    let peer = handle
        .runtime
        .wave31
        .circles
        .write()
        .await
        .add_peer("personal", "peer-lab-1", "lab-box", &human)
        .unwrap();
    let unpaired = client
        .call(
            "tunnel.open",
            json!({ "target_host": "100.64.0.250", "target_port": 9000, "via_circle": "personal" }),
        )
        .await;
    assert_eq!(unpaired.code, ResponseCode::InvalidArgument, "{unpaired:?}");

    let paired = client
        .call(
            "tunnel.open",
            json!({
                "target_host": peer.virtual_ip.to_string(),
                "target_port": 9000,
                "via_circle": "personal",
                "owner_app": "sen"
            }),
        )
        .await;
    assert_eq!(paired.code, ResponseCode::Ok, "{paired:?}");
    assert_eq!(paired.facts["via"], "circle:personal");
    let pid = paired.facts["tunnel_id"].as_str().unwrap().to_string();
    let closed_p = client
        .call("tunnel.close", json!({ "tunnel_id": pid }))
        .await;
    assert_eq!(closed_p.code, ResponseCode::Ok);

    // 4. StrictHold outbound group with quarantined node MUST fail closed (never escape to direct).
    let node = OutboundNode::new(
        "strict-edge",
        OutboundProtocol::HttpConnect,
        "1.1.1.1",
        443,
        None,
        BTreeMap::new(),
    );
    let _ = handle
        .control_plane
        .import_nodes(&human, vec![node], "seed strict node")
        .await;
    handle
        .runtime
        .wave31
        .groups
        .write()
        .await
        .upsert_group(OutboundGroupSpec {
            group_id: "strict-only".into(),
            name: "Strict Only".into(),
            enabled: true,
            node_ids: vec!["strict-edge".into()],
            strategy: OutboundGroupStrategy::Failover,
            outage_policy: OutagePolicy::StrictHold,
            bindings: vec![],
        })
        .unwrap();
    for _ in 0..5 {
        handle.runtime.adaptive_scorer.record_failure("strict-edge");
    }
    let strict_denied = client
        .call(
            "tunnel.open",
            json!({ "target_host": "1.1.1.1", "target_port": 443, "via": "group:strict-only" }),
        )
        .await;
    assert_eq!(
        strict_denied.code,
        ResponseCode::Conflict,
        "{strict_denied:?}"
    );

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave55_ttl_expiry_max_tunnels_cap_and_daemon_shutdown() {
    let (handle, client, _link, dir) = spawn_daemon("limits").await;

    // 1. Real 1s TTL auto-expiry releases listener and removes entry from tunnel.list.
    let short = client
        .call(
            "tunnel.open",
            json!({ "target_host": "1.1.1.1", "target_port": 443, "ttl_secs": 1 }),
        )
        .await;
    assert_eq!(short.code, ResponseCode::Ok, "{short:?}");
    let short_addr = short.facts["listen_addr"].as_str().unwrap().to_string();
    tokio::time::sleep(Duration::from_millis(1250)).await;
    let list_after_ttl = client.call("tunnel.list", json!({})).await;
    assert_eq!(list_after_ttl.code, ResponseCode::Ok);
    assert_eq!(list_after_ttl.facts["count"], 0);
    assert!(TcpStream::connect(&short_addr).await.is_err());

    // 2. MAX_TUNNELS (64) hard limit enforcement.
    let mut ids = Vec::with_capacity(MAX_TUNNELS);
    let mut first_listen = String::new();
    for i in 0..MAX_TUNNELS {
        let env = client
            .call(
                "tunnel.open",
                json!({
                    "target_host": "1.1.1.1",
                    "target_port": 443,
                    "ttl_secs": 300,
                    "owner_app": "jvs"
                }),
            )
            .await;
        assert_eq!(env.code, ResponseCode::Ok, "slot {i}: {env:?}");
        if i == 0 {
            first_listen = env.facts["listen_addr"].as_str().unwrap().to_string();
        }
        ids.push(env.facts["tunnel_id"].as_str().unwrap().to_string());
    }
    let overflow = client
        .call(
            "tunnel.open",
            json!({ "target_host": "1.1.1.1", "target_port": 443, "ttl_secs": 300 }),
        )
        .await;
    assert_eq!(overflow.code, ResponseCode::Conflict, "{overflow:?}");

    // Closing one frees a slot.
    let closed_last = client
        .call("tunnel.close", json!({ "tunnel_id": ids.pop().unwrap() }))
        .await;
    assert_eq!(closed_last.code, ResponseCode::Ok);
    let reopen = client
        .call(
            "tunnel.open",
            json!({ "target_host": "1.1.1.1", "target_port": 443, "ttl_secs": 300 }),
        )
        .await;
    assert_eq!(reopen.code, ResponseCode::Ok, "{reopen:?}");

    // 3. Daemon shutdown immediately releases all remaining tunnel listeners with zero leaks.
    handle.shutdown().await;
    assert!(TcpStream::connect(&first_listen).await.is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
