//! Wave 43 zero-mock live daemon E2E security remediation tests:
//! - P0-1: `sub.fetch` (with `filter_info_nodes: false` & omitted default), `sub.refresh`, and
//!   `fetch_and_cache_proxy_provider` unconditionally reject SSRF & forged info-node bypasses
//! - P0-2: Live daemon `sub.fetch` rejects Base64-decoded NUL bytes and anti-OOM node/rule floods.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_core::cjson as json;
use flx_core::config::clash_providers::{ClashProxyProvider, ProviderSourceType};
use flx_core::subscription::{MAX_SUBSCRIPTION_NODES, MAX_SUBSCRIPTION_RULES};
use flx_daemon::{
    DaemonClient, DaemonConfig, DaemonHandle, fetch_and_cache_proxy_provider, start_daemon,
};
use flx_i18n::ResponseCode;
use flx_proto::BootstrapResolver;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_mutable_http(initial: String) -> (SocketAddr, Arc<Mutex<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let body = Arc::new(Mutex::new(initial));
    let shared = Arc::clone(&body);
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            let b = shared.lock().unwrap().clone();
            tokio::spawn(async move {
                let mut req = [0u8; 2048];
                let _ = s.read(&mut req).await;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    b.len(),
                    b
                );
                let _ = s.write_all(resp.as_bytes()).await;
            });
        }
    });
    (addr, body)
}

async fn spawn_daemon(tag: &str) -> (PathBuf, DaemonHandle, DaemonClient) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let short: String = tag.chars().take(6).collect();
    let dir = std::env::temp_dir().join(format!(
        "f43-{short}-{:x}-{:x}",
        std::process::id(),
        nanos & 0xffff_ffff
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("flx.sock");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);
    let client = DaemonClient::new(&sock, handle.token.clone(), Some("en".to_string()));
    (dir, handle, client)
}

#[tokio::test]
async fn p0_1_sub_fetch_forged_info_nodes_and_ssrf_hard_rejected_with_filter_false() {
    let (addr, body) = spawn_mutable_http(String::new()).await;
    let (dir, handle, client) = spawn_daemon("p0-1-fetch").await;

    let evil_payloads = [
        // Forged info-node name carrying NAT64 IPv6 loopback
        "proxies:\n  - { name: \"官网-Node\", type: ss, server: \"64:ff9b::127.0.0.1\", port: 443, cipher: aes-256-gcm, password: pw }\n",
        // Forged info-node name carrying AWS/cloud metadata IPv4
        "proxies:\n  - { name: \"官网-Node\", type: ss, server: 169.254.169.254, port: 80, cipher: aes-256-gcm, password: pw }\n",
        // Forged info-node name carrying link-local IPv6 with zone id
        "proxies:\n  - { name: \"官网-Node\", type: ss, server: \"fe80::1%eth0\", port: 443, cipher: aes-256-gcm, password: pw }\n",
        // Forged info-node name carrying port 0
        "proxies:\n  - { name: \"官网-Node\", type: ss, server: 198.51.100.10, port: 0, cipher: aes-256-gcm, password: pw }\n",
        // Forged info-node name carrying RFC 1918 private IP
        "proxies:\n  - { name: \"Remaining-01\", type: ss, server: 10.0.0.1, port: 443, cipher: aes-256-gcm, password: pw }\n",
        // Forged info-node name carrying IPv6 ULA
        "proxies:\n  - { name: \"官网-ULA\", type: ss, server: \"fc00::1\", port: 443, cipher: aes-256-gcm, password: pw }\n",
        // Forged info-node name carrying localhost trailing dot
        "proxies:\n  - { name: \"官网-Localhost\", type: ss, server: \"localhost.\", port: 443, cipher: aes-256-gcm, password: pw }\n",
        // Default (non-info) node carrying cloud metadata when filter_info_nodes is omitted/false
        "proxies:\n  - { name: \"Normal-Node\", type: ss, server: 169.254.169.254, port: 80, cipher: aes-256-gcm, password: pw }\n",
    ];

    for (idx, payload) in evil_payloads.iter().enumerate() {
        *body.lock().unwrap() = (*payload).to_string();
        // Explicit filter_info_nodes: false
        let res = client
            .call(
                "sub.fetch",
                json!({
                    "url": format!("http://{addr}/evil-{idx}"),
                    "group": format!("evil-{idx}"),
                    "filter_info_nodes": false,
                    "actor_kind": "human"
                }),
            )
            .await;
        assert_eq!(
            res.code,
            ResponseCode::InvalidArgument,
            "evil payload #{idx} MUST be rejected when filter_info_nodes=false: {res:?}"
        );

        // Omitted filter_info_nodes (default false)
        let res_def = client
            .call(
                "sub.fetch",
                json!({
                    "url": format!("http://{addr}/evil-def-{idx}"),
                    "group": format!("evil-def-{idx}"),
                    "actor_kind": "human"
                }),
            )
            .await;
        assert_eq!(
            res_def.code,
            ResponseCode::InvalidArgument,
            "evil payload #{idx} MUST be rejected with default filter_info_nodes: {res_def:?}"
        );
    }

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn p0_1_sub_refresh_and_provider_fetch_reject_ssrf_nodes() {
    let clean_yaml = "proxies:\n  - { name: \"Clean-JP\", type: ss, server: 198.51.100.10, port: 443, cipher: aes-256-gcm, password: pw }\n";
    let (addr, body) = spawn_mutable_http(clean_yaml.to_string()).await;
    let (dir, handle, client) = spawn_daemon("p0-1-refresh").await;

    // 1. Initial clean sub.fetch succeeds
    let ok = client
        .call(
            "sub.fetch",
            json!({ "url": format!("http://{addr}/sub"), "group": "refresh-grp", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(ok.code, ResponseCode::Ok, "{ok:?}");

    // 2. Upstream mutates to SSRF payloads (including forged info-node name) -> sub.refresh MUST hard-reject
    for evil in [
        "proxies:\n  - { name: \"官网-Node\", type: ss, server: 169.254.169.254, port: 80, cipher: aes-256-gcm, password: pw }\n",
        "proxies:\n  - { name: \"Evil-NAT64\", type: ss, server: \"64:ff9b::127.0.0.1\", port: 443, cipher: aes-256-gcm, password: pw }\n",
        "proxies:\n  - { name: \"Evil-Private\", type: ss, server: 10.0.0.1, port: 443, cipher: aes-256-gcm, password: pw }\n",
    ] {
        *body.lock().unwrap() = evil.to_string();
        let ref_res = client
            .call(
                "sub.refresh",
                json!({ "group": "refresh-grp", "actor_kind": "human" }),
            )
            .await;
        assert_eq!(
            ref_res.code,
            ResponseCode::InvalidArgument,
            "sub.refresh MUST reject SSRF payload: {ref_res:?}"
        );
    }

    // 3. Proxy-provider fetch MUST reject SSRF nodes (including loopback 127.0.0.1 & forged info-node)
    let resolver = BootstrapResolver::global();
    let cache_dir = dir.join("providers");
    std::fs::create_dir_all(&cache_dir).unwrap();
    for evil_pp_body in [
        "proxies:\n  - { name: \"PP-Meta\", type: ss, server: 169.254.169.254, port: 80, cipher: aes-256-gcm, password: pw }\n",
        "proxies:\n  - { name: \"PP-Loopback\", type: ss, server: 127.0.0.1, port: 8388, cipher: aes-256-gcm, password: pw }\n",
        "proxies:\n  - { name: \"官网-Node\", type: ss, server: \"64:ff9b::127.0.0.1\", port: 443, cipher: aes-256-gcm, password: pw }\n",
        "proxies:\n  - { name: \"官网-LinkLocal\", type: ss, server: \"fe80::1%eth0\", port: 443, cipher: aes-256-gcm, password: pw }\n",
    ] {
        *body.lock().unwrap() = evil_pp_body.to_string();
        let pp = ClashProxyProvider {
            name: "evil-pp".into(),
            source_type: ProviderSourceType::Http,
            url: Some(format!("http://{addr}/pp.yaml")),
            path: None,
            interval_secs: 3600,
            health_check_url: None,
            health_check_interval_secs: None,
        };
        assert!(
            fetch_and_cache_proxy_provider(&pp, &cache_dir, 5, true, &resolver)
                .await
                .is_err(),
            "provider_fetch MUST reject SSRF node body: {evil_pp_body}"
        );
    }

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn p0_2_sub_fetch_rejects_oom_node_rule_floods_and_base64_nul() {
    let (addr, body) = spawn_mutable_http(String::new()).await;
    let (dir, handle, client) = spawn_daemon("p0-2-oom").await;

    // 1. Base64-decoded NUL byte rejected
    *body.lock().unwrap() = STANDARD.encode("trojan://pw@198.51.100.10:443#OK\n#bad\0line\n");
    let r_nul = client
        .call(
            "sub.fetch",
            json!({ "url": format!("http://{addr}/nul"), "group": "g-nul", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(r_nul.code, ResponseCode::InvalidArgument, "{r_nul:?}");

    // 2. > MAX_SUBSCRIPTION_NODES plaintext URI flood rejected fail-fast
    let mut uri_flood = String::new();
    for i in 0..=MAX_SUBSCRIPTION_NODES {
        uri_flood.push_str(&format!("ss://YTpi@198.51.100.1:443#n{i}\n"));
    }
    *body.lock().unwrap() = uri_flood;
    let r_uri_oom = client
        .call(
            "sub.fetch",
            json!({ "url": format!("http://{addr}/uri-oom"), "group": "g-uri-oom", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(
        r_uri_oom.code,
        ResponseCode::InvalidArgument,
        "{r_uri_oom:?}"
    );

    // 3. > MAX_SUBSCRIPTION_RULES Surge flood rejected fail-fast
    let mut surge_flood =
        String::from("[Proxy]\nn0 = ss, 198.51.100.1, 443, aes-256-gcm, pw\n[Rule]\n");
    for i in 0..=MAX_SUBSCRIPTION_RULES {
        surge_flood.push_str(&format!("DOMAIN,h{i}.t,DIRECT\n"));
    }
    *body.lock().unwrap() = surge_flood;
    let r_surge_oom = client
        .call(
            "sub.fetch",
            json!({ "url": format!("http://{addr}/surge-oom"), "group": "g-surge-oom", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(
        r_surge_oom.code,
        ResponseCode::InvalidArgument,
        "{r_surge_oom:?}"
    );

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
