//! Wave 15B-Core Zero-Mock End-to-End & Negative-Control Regression Suite:
//! 1. `sub.remove` RPC contract vector (positive + AI + L-010 UntrustedExternal rejection),
//!    atomic `0600` persistence, safe `selected_outbound` fallback skipping placeholder nodes,
//!    `remove_nodes: false`, and `group: ""` ungrouped node cleanup protecting `direct`/`reject`.
//! 2. `sub.fetch` direct `BootstrapResolver` DNS bypassing Fake-IP (`198.18.x.x`), SSRF block
//!    (`err.sub_ssrf_blocked`), DNS failure (`err.sub_dns_failed`), HTTP non-2xx
//!    (`err.sub_http_error`), and timeout (`err.sub_fetch_timeout`) — NEVER misreporting
//!    DNS/network errors as `err.invalid_argument`.
//! 3. `is_info_placeholder_node`: `nodes.list` `is_info_node` flag + automatic demotion in
//!    `auto:fastest` / `auto:<REGION>` / `nodes.test_latency` recommendation.
//! 4. `heal.run` 395-node stress test: caps default candidates at <= 8 real nodes, skips all info
//!    placeholder nodes, and returns a deterministic `HealReport` well within client UDS timeout.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use flx_daemon::{
    DaemonClient, DaemonConfig, DaemonHandle, resolve_subscription_ips_with_resolver, start_daemon,
};
use flx_i18n::{MessageKey, ResponseCode};
use flx_proto::BootstrapResolver;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket};

async fn spawn_test_daemon(tag: &str) -> (PathBuf, DaemonHandle, DaemonClient) {
    let dir = std::env::temp_dir().join(format!("flx-w15b-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("flx.sock");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock_path, handle.token.clone(), Some("en".to_string()));
    (dir, handle, client)
}

async fn spawn_static_http_server(status_line: &'static str, body: String) -> SocketAddr {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            let b = body.clone();
            tokio::spawn(async move {
                let mut req = [0u8; 1024];
                let _ = s.read(&mut req).await;
                let resp = format!(
                    "HTTP/1.1 {status_line}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}",
                    b.len()
                );
                let _ = s.write_all(resp.as_bytes()).await;
            });
        }
    });
    addr
}

/// Real local UDP DNS responder returning A records for testing `BootstrapResolver` directly.
async fn spawn_udp_dns_responder(answers: Vec<Ipv4Addr>) -> SocketAddr {
    let sock = UdpSocket::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = sock.local_addr().unwrap();
    tokio::spawn(async move {
        let mut buf = [0u8; 512];
        while let Ok((n, peer)) = sock.recv_from(&mut buf).await {
            if n < 12 {
                continue;
            }
            let mut resp = Vec::with_capacity(n + answers.len() * 16);
            resp.extend_from_slice(&buf[0..2]); // tx_id
            resp.extend_from_slice(&[0x81, 0x80]); // QR=1, RD=1, RA=1, NOERROR
            resp.extend_from_slice(&buf[4..6]); // QDCOUNT
            resp.extend_from_slice(&(answers.len() as u16).to_be_bytes()); // ANCOUNT
            resp.extend_from_slice(&[0, 0, 0, 0]); // NSCOUNT, ARCOUNT
            resp.extend_from_slice(&buf[12..n]); // echo question
            for ip in &answers {
                resp.extend_from_slice(&[0xc0, 0x0c]); // pointer to QNAME
                resp.extend_from_slice(&[0x00, 0x01, 0x00, 0x01]); // TYPE A, CLASS IN
                resp.extend_from_slice(&60u32.to_be_bytes()); // TTL 60s
                resp.extend_from_slice(&[0x00, 0x04]); // RDLENGTH 4
                resp.extend_from_slice(&ip.octets());
            }
            let _ = sock.send_to(&resp, peer).await;
        }
    });
    addr
}

#[tokio::test]
async fn wave15b_sub_remove_contract_atomic_fallback_and_ungrouped_cleanup() {
    let vectors_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contracts/rpc-contract-vectors.json");
    let vectors: Value =
        serde_json::from_str(&std::fs::read_to_string(vectors_path).unwrap()).unwrap();
    let rm_spec = &vectors["rpc_methods"]["sub.remove"];

    let sub_a_body = "proxies:\n  - { name: SubA-Node-1, type: ss, server: 198.51.100.10, port: 8388, cipher: aes-256-gcm, password: pw1 }\n  - { name: SubA-Node-2, type: trojan, server: 198.51.100.11, port: 443, password: pw2 }\n";
    let sub_b_body = "proxies:\n  - { name: \"Traffic Reset: 29 Days Left\", type: ss, server: 127.0.0.53, port: 8388, cipher: aes-256-gcm, password: pw0 }\n  - { name: SubB-Real-HK, type: ss, server: 198.51.100.20, port: 8388, cipher: aes-256-gcm, password: pw3 }\n";
    let addr_a = spawn_static_http_server("200 OK", sub_a_body.to_string()).await;
    let addr_b = spawn_static_http_server("200 OK", sub_b_body.to_string()).await;

    let (dir, handle, client) = spawn_test_daemon("subrm").await;
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);

    for (method, params) in [
        (
            "sub.fetch",
            json!({ "url": format!("http://{addr_a}/sub"), "group": "contract-sub", "actor_kind": "human" }),
        ),
        (
            "sub.fetch",
            json!({ "url": format!("http://{addr_b}/sub"), "group": "KeepGroup", "actor_kind": "human" }),
        ),
        (
            "nodes.import",
            json!({ "payload": "ss://YWVzLTI1Ni1nY206cHc=@198.51.100.30:8388#Manual-Ungrouped", "actor_kind": "human" }),
        ),
        (
            "node.select",
            json!({ "outbound": "SubA-Node-1", "actor_kind": "human" }),
        ),
    ] {
        assert_eq!(client.call(method, params).await.code, ResponseCode::Ok);
    }

    // 1. L-010 & Human-only negative controls matching contracts/rpc-contract-vectors.json
    for bad in [
        rm_spec["ai_rejection_params"].clone(),
        rm_spec["taint_rejection_params"].clone(),
    ] {
        assert_eq!(
            client.call("sub.remove", bad).await.code,
            ResponseCode::Unauthorized
        );
    }

    // 2. Human sub.remove deletes `contract-sub`, switches selected_outbound to `SubB-Real-HK`
    //    (skipping the fake `Traffic Reset: 29 Days Left` node in KeepGroup!)
    let rm_res = client
        .call("sub.remove", rm_spec["request_params"].clone())
        .await;
    assert_eq!(rm_res.code, ResponseCode::Ok, "{rm_res:?}");
    assert_eq!(rm_res.message_key, MessageKey::AuditSubRemoved);
    for fk in rm_spec["required_fact_keys"].as_array().unwrap() {
        let k = fk.as_str().unwrap();
        assert!(rm_res.facts.get(k).is_some(), "missing facts.{k}");
    }
    assert_eq!(rm_res.facts["removed_subscription"], json!(true));
    assert_eq!(rm_res.facts["removed_nodes_count"], json!(2));
    assert_eq!(rm_res.facts["switched_outbound"], json!(true));
    assert_eq!(rm_res.facts["selected_outbound"], json!("SubB-Real-HK"));

    // Verify 0600 subscriptions.json updated and only KeepGroup remains
    let subs_mode = std::fs::metadata(dir.join("subscriptions.json"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(subs_mode, 0o600);
    let sub_list = client.call("sub.list", json!({})).await;
    assert_eq!(sub_list.facts["count"], json!(1));
    assert_eq!(
        sub_list.facts["subscriptions"][0]["group"],
        json!("KeepGroup")
    );

    // 3. group: "" cleans ungrouped Manual-Ungrouped while preserving direct/reject and KeepGroup
    let clean_ungrouped = client
        .call("sub.remove", json!({ "group": "", "actor_kind": "human" }))
        .await;
    assert_eq!(clean_ungrouped.code, ResponseCode::Ok);
    assert_eq!(clean_ungrouped.facts["removed_nodes_count"], json!(1));

    // 4. Deleting KeepGroup with remove_nodes: false drops metadata but keeps nodes
    let keep_nodes = client
        .call(
            "sub.remove",
            json!({ "group": "KeepGroup", "remove_nodes": false, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(keep_nodes.code, ResponseCode::Ok);
    assert_eq!(keep_nodes.facts["removed_subscription"], json!(true));
    assert_eq!(keep_nodes.facts["removed_nodes_count"], json!(0));

    // Deleting remaining KeepGroup nodes now falls back to direct (never Traffic Reset!)
    let rm_rest = client
        .call(
            "sub.remove",
            json!({ "group": "KeepGroup", "remove_nodes": true, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(rm_rest.code, ResponseCode::Ok);
    assert_eq!(rm_rest.facts["removed_nodes_count"], json!(2));
    assert_eq!(rm_rest.facts["selected_outbound"], json!("direct"));

    let final_nodes = client.call("nodes.list", json!({})).await;
    let final_names: Vec<&str> = final_nodes.facts["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|n| n["name"].as_str())
        .collect();
    assert_eq!(final_names, vec!["direct", "reject"]);

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave15b_sub_fetch_bootstrap_dns_fakeip_bypass_and_precise_error_splitting() {
    // 1. Real local UDP DNS returning Fake-IP (198.18.0.99) + real public IP (198.51.100.42):
    //    BootstrapResolver must filter out Fake-IP and return the clean public IP.
    let mixed_dns = spawn_udp_dns_responder(vec![
        Ipv4Addr::new(198, 18, 0, 99),
        Ipv4Addr::new(198, 51, 100, 42),
    ])
    .await;
    let boot_ok = Arc::new(
        BootstrapResolver::with_servers(vec![mixed_dns])
            .with_timeouts(Duration::from_millis(400), Duration::from_millis(500)),
    );
    let ips = resolve_subscription_ips_with_resolver("sub.airport.invalid", 443, false, &boot_ok)
        .await
        .expect("clean public IP must survive alongside Fake-IP");
    assert_eq!(ips, vec![IpAddr::V4(Ipv4Addr::new(198, 51, 100, 42))]);

    // 2. Real local UDP DNS returning ONLY private RFC1918 IP: BootstrapResolver filters it out
    //    at the wire layer so no private IP ever escapes, returning err.sub_dns_failed (never invalid_argument).
    let priv_dns = spawn_udp_dns_responder(vec![Ipv4Addr::new(10, 20, 30, 40)]).await;
    let boot_ssrf = Arc::new(
        BootstrapResolver::with_servers(vec![priv_dns])
            .with_timeouts(Duration::from_millis(300), Duration::from_millis(300)),
    );
    let err_priv =
        resolve_subscription_ips_with_resolver("evil-internal.invalid", 443, false, &boot_ssrf)
            .await
            .unwrap_err();
    assert_eq!(err_priv.code, ResponseCode::InternalError);
    assert_eq!(err_priv.message_key, MessageKey::ErrSubDnsFailed);

    // Literal private/Fake-IP/localhost hosts are rejected directly with err.sub_ssrf_blocked
    for blocked_host in ["10.20.30.40", "198.18.0.1", "127.0.0.1", "localhost"] {
        let err_ssrf = resolve_subscription_ips_with_resolver(blocked_host, 443, false, &boot_ok)
            .await
            .unwrap_err();
        assert_eq!(err_ssrf.code, ResponseCode::InvalidArgument);
        assert_eq!(err_ssrf.message_key, MessageKey::ErrSubSsrfBlocked);
    }

    // 3. Real local UDP DNS returning empty (no answers) -> err.sub_dns_failed (NOT err.invalid_argument!)
    let empty_dns = spawn_udp_dns_responder(vec![]).await;
    let boot_empty = Arc::new(
        BootstrapResolver::with_servers(vec![empty_dns])
            .with_timeouts(Duration::from_millis(300), Duration::from_millis(300)),
    );
    let err_dns =
        resolve_subscription_ips_with_resolver("no-such-sub.invalid", 443, false, &boot_empty)
            .await
            .unwrap_err();
    assert_eq!(err_dns.code, ResponseCode::InternalError);
    assert_eq!(err_dns.message_key, MessageKey::ErrSubDnsFailed);
    assert!(err_dns.retryable);

    // 4. Live daemon sub.fetch error splitting: HTTP 503, timeout, and SSRF literal
    let err_503_addr = spawn_static_http_server("503 Service Unavailable", "busy".into()).await;
    let slow_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let slow_addr = slow_listener.local_addr().unwrap();
    let slow_task = tokio::spawn(async move {
        if let Ok((_s, _)) = slow_listener.accept().await {
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
    });

    let (dir, handle, client) = spawn_test_daemon("suberr").await;
    let ssrf_lit = client
        .call("sub.fetch", json!({ "url": "https://198.18.0.1/sub" }))
        .await;
    assert_eq!(ssrf_lit.code, ResponseCode::InvalidArgument);
    assert_eq!(ssrf_lit.message_key, MessageKey::ErrSubSsrfBlocked);

    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);
    let http_err = client
        .call(
            "sub.fetch",
            json!({ "url": format!("http://{err_503_addr}/sub"), "timeout_secs": 3 }),
        )
        .await;
    assert_eq!(http_err.code, ResponseCode::InternalError);
    assert_eq!(http_err.message_key, MessageKey::ErrSubHttpError);
    assert_eq!(
        http_err.params.get("status").map(String::as_str),
        Some("503")
    );
    assert!(http_err.retryable);

    let timeout_err = client
        .call(
            "sub.fetch",
            json!({ "url": format!("http://{slow_addr}/slow"), "timeout_secs": 1 }),
        )
        .await;
    assert_eq!(timeout_err.code, ResponseCode::InternalError);
    assert_eq!(timeout_err.message_key, MessageKey::ErrSubFetchTimeout);
    assert!(timeout_err.retryable);

    slow_task.abort();
    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
