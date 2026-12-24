//! Wave 39 zero-mock live daemon E2E tests for:
//! 1. Multi-format `sub.fetch` (Sing-box JSON, SIP008 JSON, Shadowrocket/Surge INI, Clash YAML, Base64 URI)
//!    with info-node extraction & SSRF/control-char negative controls.
//! 2. Read-only `route.ladder_status` RPC (global + `StrictHold` group boundary + `deny_unknown` + `trim` + taint).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_core::cjson as json;
use flx_core::{LadderFailureSignal, ProtocolTier};
use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use flx_i18n::ResponseCode;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_static_http(body: String) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            let b = body.clone();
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
    addr
}

async fn spawn_daemon(tag: &str) -> (PathBuf, DaemonHandle, DaemonClient) {
    let dir = std::env::temp_dir().join(format!(
        "flx-w39-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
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
async fn wave39_sub_fetch_all_5_formats_and_ssrf_negative_controls() {
    let singbox_body = r#"{
        "outbounds": [
            { "type": "hysteria2", "tag": "Edge-Hy2", "server": "198.51.100.10", "server_port": 443, "password": "pw1", "tls": { "enabled": true, "server_name": "hy2.example.com" } },
            { "type": "vless", "tag": "Edge-VLESS-Reality", "server": "198.51.100.11", "server_port": 443, "uuid": "550e8400-e29b-41d4-a716-446655440000", "tls": { "enabled": true, "server_name": "www.microsoft.com", "reality": { "enabled": true, "public_key": "PK1", "short_id": "01" } } },
            { "type": "anytls", "tag": "Edge-AnyTLS", "server": "198.51.100.12", "server_port": 443, "password": "pw2" },
            { "type": "wireguard", "tag": "Edge-WG", "server": "198.51.100.13", "server_port": 51820, "private_key": "SECRET_WG_PRIV", "peer_public_key": "WG_PUB" },
            { "type": "shadowsocks", "tag": "Traffic Reset: 20 Days Left", "server": "127.0.0.53", "server_port": 8388, "method": "aes-256-gcm", "password": "x" }
        ],
        "route": { "rules": [{ "domain_suffix": ["openai.com"], "outbound": "Edge-VLESS-Reality" }], "final": "Edge-Hy2" }
    }"#;
    let sip008_body = r#"{
        "version": 1,
        "bytes_used": 512,
        "bytes_remaining": 4096,
        "servers": [
            { "id": "s1", "remarks": "SIP-SS-JP", "server": "198.51.100.20", "server_port": 8388, "method": "aes-256-gcm", "password": "sip-secret-password" }
        ]
    }"#;
    let surge_body = "[General]\nipv6 = true\n\n[Proxy]\nSurge-Trojan = trojan, 198.51.100.30, 443, password=tr-pw, sni=tr.example.com\n\n[Rule]\nDOMAIN-SUFFIX,github.com,Surge-Trojan\nFINAL,DIRECT\n";
    let clash_body = "proxies:\n  - { name: Clash-SS-SG, type: ss, server: 198.51.100.40, port: 8388, cipher: aes-256-gcm, password: cpw }\n";
    let b64_uri_body =
        STANDARD.encode("trojan://pw@198.51.100.50:443?sni=uri.example.com#B64-Trojan\n");
    let ssrf_v6_body = r#"{"outbounds":[{"type":"trojan","tag":"Evil-V6","server":"64:ff9b::127.0.0.1","server_port":443,"password":"pw"}]}"#;
    let ctrl_body = r#"{"version":1,"servers":[{"remarks":"Evil\r\nCtrl","server":"198.51.100.99","server_port":443,"method":"aes-256-gcm","password":"pw"}]}"#;

    let a_sb = spawn_static_http(singbox_body.into()).await;
    let a_sip = spawn_static_http(sip008_body.into()).await;
    let a_surge = spawn_static_http(surge_body.into()).await;
    let a_clash = spawn_static_http(clash_body.into()).await;
    let a_uri = spawn_static_http(b64_uri_body).await;
    let a_ssrf = spawn_static_http(ssrf_v6_body.into()).await;
    let a_ctrl = spawn_static_http(ctrl_body.into()).await;

    let (dir, handle, client) = spawn_daemon("sub5").await;

    let r_sb = client
        .call(
            "sub.fetch",
            json!({ "url": format!("http://{a_sb}/sub"), "group": "g-singbox", "filter_info_nodes": true, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(r_sb.code, ResponseCode::Ok, "{r_sb:?}");
    assert_eq!(r_sb.facts["format"], json!("singbox_json"));
    assert_eq!(r_sb.facts["imported_count"], json!(4));
    assert_eq!(r_sb.facts["filtered_info_count"], json!(1));
    assert_eq!(r_sb.facts["rules_count"], json!(2));
    assert_eq!(
        r_sb.facts["info_metadata"]["banners"],
        json!(["Traffic Reset: 20 Days Left"])
    );

    let r_sip = client
        .call(
            "sub.fetch",
            json!({ "url": format!("http://{a_sip}/sub"), "group": "g-sip008", "filter_info_nodes": true, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(r_sip.code, ResponseCode::Ok, "{r_sip:?}");
    assert_eq!(r_sip.facts["format"], json!("sip008_json"));
    assert_eq!(r_sip.facts["info_metadata"]["bytes_used"], json!(512));
    assert_eq!(r_sip.facts["info_metadata"]["bytes_remaining"], json!(4096));

    let r_sr = client
        .call(
            "sub.fetch",
            json!({ "url": format!("http://{a_surge}/sub"), "group": "g-surge", "filter_info_nodes": true, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(r_sr.code, ResponseCode::Ok, "{r_sr:?}");
    assert_eq!(r_sr.facts["format"], json!("surge_shadowrocket_conf"));
    assert_eq!(r_sr.facts["rules_count"], json!(2));

    let r_cl = client
        .call(
            "sub.fetch",
            json!({ "url": format!("http://{a_clash}/sub"), "group": "g-clash", "filter_info_nodes": true, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(r_cl.code, ResponseCode::Ok, "{r_cl:?}");
    assert_eq!(r_cl.facts["format"], json!("clash_yaml"));

    let r_uri = client
        .call(
            "sub.fetch",
            json!({ "url": format!("http://{a_uri}/sub"), "group": "g-uri", "filter_info_nodes": true, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(r_uri.code, ResponseCode::Ok, "{r_uri:?}");
    assert_eq!(r_uri.facts["format"], json!("uri_bundle"));

    // Negative controls: NAT64 IPv6 SSRF & control-char node rejected
    let bad_v6 = client
        .call(
            "sub.fetch",
            json!({ "url": format!("http://{a_ssrf}/sub"), "group": "g-bad-v6", "filter_info_nodes": true, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(bad_v6.code, ResponseCode::InvalidArgument);

    let bad_ctrl = client
        .call(
            "sub.fetch",
            json!({ "url": format!("http://{a_ctrl}/sub"), "group": "g-bad-ctrl", "filter_info_nodes": true, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(bad_ctrl.code, ResponseCode::InvalidArgument);

    // Zero secret leakage in nodes.list
    let listed = client.call("nodes.list", json!({})).await;
    let listed_s = serde_json::to_string(&listed.facts).unwrap();
    assert!(!listed_s.contains("SECRET_WG_PRIV"));
    assert!(!listed_s.contains("sip-secret-password"));

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave39_route_ladder_status_rpc_strict_validation_and_strict_hold() {
    let (dir, handle, client) = spawn_daemon("ladder").await;

    let seed = r#"{
        "outbounds": [
            { "type": "hysteria2", "tag": "Edge-Hy2", "server": "198.51.100.10", "server_port": 443, "password": "pw1" },
            { "type": "vless", "tag": "Edge-VLESS-Reality", "server": "198.51.100.11", "server_port": 443, "uuid": "550e8400-e29b-41d4-a716-446655440000", "tls": { "enabled": true, "reality": { "enabled": true, "public_key": "PK1" } } },
            { "type": "trojan", "tag": "Edge-Trojan", "server": "198.51.100.12", "server_port": 443, "password": "pw2" }
        ]
    }"#;
    let imp = client
        .call(
            "nodes.import",
            json!({ "payload": seed, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(imp.code, ResponseCode::Ok);

    // 1. Initial healthy global ladder status
    let st0 = client.call("route.ladder_status", json!({})).await;
    assert_eq!(st0.code, ResponseCode::Ok, "{st0:?}");
    assert_eq!(
        st0.facts["ladder"]["active_tier"],
        json!("quic_high_throughput")
    );
    assert_eq!(st0.facts["ladder"]["degraded"], json!(false));
    assert_eq!(st0.facts["ladder"]["selected_node"], json!("Edge-Hy2"));

    // 2. Real QuicBlocked signal -> smooth demotion observed via read-only RPC
    let now = Instant::now();
    handle.runtime.protocol_ladder.record_signal_at(
        "global",
        ProtocolTier::QuicHighThroughput,
        LadderFailureSignal::QuicBlocked,
        now,
    );
    let st1 = client.call("route.ladder_status", json!({})).await;
    assert_eq!(st1.code, ResponseCode::Ok);
    assert_eq!(
        st1.facts["ladder"]["active_tier"],
        json!("stealth_tcp_utls")
    );
    assert_eq!(st1.facts["ladder"]["degraded"], json!(true));
    assert_eq!(
        st1.facts["ladder"]["last_demotion_reason"],
        json!("quic_blocked")
    );
    assert_eq!(
        st1.facts["ladder"]["selected_node"],
        json!("Edge-VLESS-Reality")
    );

    // 3. Create StrictHold group with only [Edge-Hy2]; quarantine Edge-Hy2 -> NEVER escapes to Edge-Trojan
    let grp = client
        .call(
            "group.upsert",
            json!({
                "group_id": "strict_pool",
                "name": "Strict Pool",
                "node_ids": ["Edge-Hy2"],
                "strategy": "fastest",
                "outage_policy": "strict_hold",
                "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(grp.code, ResponseCode::Ok, "{grp:?}");
    for _ in 0..5 {
        handle.runtime.adaptive_scorer.record_failure("Edge-Hy2");
    }
    let st_pool = client
        .call("route.ladder_status", json!({ "group_id": "strict_pool" }))
        .await;
    assert_eq!(st_pool.code, ResponseCode::Ok, "{st_pool:?}");
    assert_eq!(st_pool.facts["ladder"]["strict_hold_enforced"], json!(true));
    assert!(st_pool.facts["ladder"]["selected_node"].is_null());
    assert_eq!(
        st_pool.facts["ladder"]["selection"]["outcome"],
        json!("strict_hold_pool_exhausted")
    );
    assert_eq!(
        st_pool.facts["ladder"]["selection"]["escaped_pool"],
        json!(false)
    );

    // 4. Strict negative controls: deny_unknown, untrimmed group_id/scope, not_found, untrusted_external
    let unk = client
        .call("route.ladder_status", json!({ "unknown_key": 123 }))
        .await;
    assert_eq!(unk.code, ResponseCode::InvalidArgument);

    let untrimmed_grp = client
        .call(
            "route.ladder_status",
            json!({ "group_id": " strict_pool " }),
        )
        .await;
    assert_eq!(untrimmed_grp.code, ResponseCode::InvalidArgument);

    let untrimmed_scope = client
        .call("route.ladder_status", json!({ "scope": "global\t" }))
        .await;
    assert_eq!(untrimmed_scope.code, ResponseCode::InvalidArgument);

    let missing_grp = client
        .call(
            "route.ladder_status",
            json!({ "group_id": "does_not_exist" }),
        )
        .await;
    assert_eq!(missing_grp.code, ResponseCode::NotFound);

    let untrusted = client
        .call(
            "route.ladder_status",
            json!({ "actor_kind": "ai", "trust": "untrusted_external" }),
        )
        .await;
    assert_eq!(untrusted.code, ResponseCode::Unauthorized);

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
