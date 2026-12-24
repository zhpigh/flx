//! Scenario 2 runner for Wave 86A: tri-state mixed proxy + process-tree inheritance +
//! live `conn.list` catch-and-rule selective disconnect (`diff_affected_connections`).

use std::fs;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::Ordering;
use std::time::Duration;

use flx_core::DnsUpstreamRoute;
use flx_i18n::ResponseCode;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::helpers::{
    http_get_via_mixed, open_connect_stream, spawn_isolated_daemon, spawn_real_connect_hop,
    spawn_real_echo_target, spawn_real_http_target,
};

pub async fn run_tristate_process_tree_and_catch_live() {
    let (dir, handle, client) = spawn_isolated_daemon("tristate-live", true).await;
    let mixed = handle.mixed_listen_addr.expect("mixed listener active");
    assert!(mixed.ip().is_loopback());

    let (http_target, target_hits, t_http) = spawn_real_http_target().await;
    let (echo_target, t_echo) = spawn_real_echo_target().await;
    let (hop_addr, hop_hits, t_hop) =
        spawn_real_connect_hop(vec![http_target.port(), echo_target.port()]).await;
    let tp = http_target.port();

    handle
        .runtime
        .dns
        .set_custom_record("direct.w86.test", IpAddr::V4(Ipv4Addr::UNSPECIFIED))
        .unwrap();

    assert!(
        client
            .call(
                "nodes.import",
                json!({
                    "actor_kind": "human",
                    "payload": format!("http://127.0.0.1:{}#hop-w86", hop_addr.port())
                }),
            )
            .await
            .ok
    );
    assert!(
        client
            .call(
                "node.select",
                json!({ "actor_kind": "human", "outbound": "hop-w86" }),
            )
            .await
            .ok
    );

    for (id, domain, outbound) in [
        ("r-direct", "direct.w86.test", "direct"),
        ("r-proxy", "proxy.w86.test", "hop-w86"),
        ("r-block", "blocked.w86.test", "block"),
    ] {
        assert!(
            client
                .call(
                    "rules.set",
                    json!({
                        "actor_kind": "human", "id": id,
                        "condition": { "type": "domain_suffix", "value": domain },
                        "outbound": outbound
                    }),
                )
                .await
                .ok
        );
    }

    let counts = || {
        (
            target_hits.load(Ordering::Relaxed),
            hop_hits.load(Ordering::Relaxed),
        )
    };

    // 1. Tri-state hot-switching (`rule` -> `global` -> `direct` -> `rule`) + `block` reject.
    assert!(
        http_get_via_mixed(mixed, "direct.w86.test", tp, "/r-dir")
            .await
            .contains("OK:/r-dir")
    );
    assert_eq!(counts(), (1, 0));
    assert!(
        http_get_via_mixed(mixed, "proxy.w86.test", tp, "/r-prx")
            .await
            .contains("OK:/r-prx")
    );
    assert_eq!(counts(), (2, 1));
    assert!(
        http_get_via_mixed(mixed, "blocked.w86.test", tp, "/nope")
            .await
            .starts_with("HTTP/1.1 502")
    );
    assert_eq!(counts(), (2, 1));

    for (mode, path, expected) in [("global", "/glob", (3, 2)), ("direct", "/dir", (4, 2))] {
        assert!(
            client
                .call("mode.set", json!({ "actor_kind": "human", "mode": mode }))
                .await
                .ok
        );
        assert!(
            http_get_via_mixed(mixed, "direct.w86.test", tp, path)
                .await
                .contains(&format!("OK:{path}"))
        );
        assert_eq!(counts(), expected);
    }
    assert!(
        client
            .call("mode.set", json!({ "actor_kind": "human", "mode": "rule" }))
            .await
            .ok
    );

    // 2. Process-tree routing (`executable_name` + `include_child_processes`) & child inheritance.
    let app_cur = client
        .call(
            "rules.set",
            json!({
                "actor_kind": "human", "id": "r-app-cursor",
                "condition": {
                    "type": "app_process", "name_or_bundle": "com.cursor.ide",
                    "executable_name": "Cursor", "include_child_processes": true
                },
                "outbound": "hop-w86"
            }),
        )
        .await;
    assert_eq!(app_cur.code, ResponseCode::Ok);
    assert_eq!(app_cur.facts["rule"]["executable_name"], json!("Cursor"));
    assert_eq!(
        app_cur.facts["rule"]["include_child_processes"],
        json!(true)
    );
    assert_eq!(
        client
            .call(
                "rules.set",
                json!({
                    "actor_kind": "human", "id": "r-app-safari",
                    "condition": {
                        "type": "app_process", "name_or_bundle": "Safari",
                        "include_child_processes": false
                    },
                    "outbound": "direct"
                }),
            )
            .await
            .code,
        ResponseCode::Ok
    );

    let child_hit = client
        .call(
            "rules.test",
            json!({ "target": "https://api.openai.com/v1", "app": "node", "app_ancestors": ["Cursor"] }),
        )
        .await;
    assert_eq!(child_hit.facts["matched_rule"], json!("r-app-cursor"));
    assert_eq!(child_hit.facts["target_outbound"], json!("hop-w86"));
    let child_miss = client
        .call(
            "rules.test",
            json!({ "target": "https://api.openai.com/v1", "app": "WebKit", "app_ancestors": ["Safari"] }),
        )
        .await;
    assert_ne!(child_miss.facts["matched_rule"], json!("r-app-safari"));

    // 3. Catch-live one-click rule from `conn.list` -> selective disconnect (`diff_affected_connections`).
    let (h_a, mut stream_a) =
        open_connect_stream(mixed, "catch.w86.test", echo_target.port()).await;
    let (h_b, mut stream_b) = open_connect_stream(mixed, "keep.w86.test", echo_target.port()).await;
    assert!(h_a.starts_with("HTTP/1.1 200") && h_b.starts_with("HTTP/1.1 200"));

    stream_a.write_all(b"PING_A").await.unwrap();
    stream_b.write_all(b"PING_B").await.unwrap();
    let (mut ba, mut bb) = ([0u8; 6], [0u8; 6]);
    stream_a.read_exact(&mut ba).await.unwrap();
    stream_b.read_exact(&mut bb).await.unwrap();
    assert_eq!((&ba, &bb), (b"PING_A", b"PING_B"));

    let active = client
        .call("conn.list", json!({ "state": "active", "limit": 20 }))
        .await;
    assert_eq!(active.code, ResponseCode::Ok);
    let conns = active.facts["connections"].as_array().unwrap();
    let caught = conns
        .iter()
        .find(|c| c["host"] == "catch.w86.test")
        .unwrap();
    let caught_host = caught["host"].as_str().unwrap().to_string();
    let caught_id = caught["id"].as_str().unwrap().to_string();

    let catch_rule = client
        .call(
            "rules.set",
            json!({
                "actor_kind": "human", "id": "r-catch-live",
                "condition": { "type": "domain_suffix", "value": caught_host },
                "outbound": "block"
            }),
        )
        .await;
    assert_eq!(catch_rule.code, ResponseCode::Ok, "{catch_rule:?}");
    assert_eq!(catch_rule.facts["closed_affected_conns"], json!(1));
    assert_eq!(catch_rule.facts["preserved_conns"], json!(1));
    assert_eq!(catch_rule.facts["closed_conn_ids"], json!([caught_id]));

    let mut eof_buf = [0u8; 8];
    let a_res = tokio::time::timeout(Duration::from_secs(1), stream_a.read(&mut eof_buf))
        .await
        .expect("affected stream must close promptly");
    assert!(matches!(a_res, Ok(0) | Err(_)));

    stream_b.write_all(b"STILL_OK").await.unwrap();
    let mut b2 = [0u8; 8];
    stream_b.read_exact(&mut b2).await.unwrap();
    assert_eq!(&b2, b"STILL_OK");

    drop(stream_a);
    drop(stream_b);
    t_http.abort();
    t_echo.abort();
    t_hop.abort();
    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

pub async fn run_fakeip_split_dns_tristate() {
    let (dir, handle, client) = spawn_isolated_daemon("split-dns", false).await;

    let fake_ip = handle
        .runtime
        .dns
        .allocate_fake_ip("api.openai.com")
        .unwrap();
    assert_eq!(fake_ip.octets()[0], 198);
    assert!(matches!(fake_ip.octets()[1], 18 | 19));
    assert_eq!(
        handle
            .runtime
            .dns
            .reverse_lookup_fake_ip(fake_ip)
            .as_deref(),
        Some("api.openai.com")
    );
    handle
        .runtime
        .dns
        .insert_cache(
            "www.baidu.com",
            IpAddr::V4(Ipv4Addr::new(110, 242, 68, 3)),
            DnsUpstreamRoute::ChinaDirect,
            120,
        )
        .unwrap();
    handle
        .runtime
        .dns
        .insert_cache(
            "github.com",
            IpAddr::V4(Ipv4Addr::new(140, 82, 121, 4)),
            DnsUpstreamRoute::OverseasSecure,
            120,
        )
        .unwrap();

    let resolved = client
        .call("dns.resolve", json!({ "domain": "www.baidu.com" }))
        .await;
    assert_eq!(resolved.facts["resolution"]["cache_hit"], json!(true));
    let poison = client
        .call(
            "dns.explain_split",
            json!({
                "domain": "github.com",
                "answer_ips": ["10.0.0.1", "198.18.0.5", "140.82.121.4"]
            }),
        )
        .await;
    assert_eq!(poison.facts["route"], json!("overseas_encrypted_dns"));
    assert_eq!(poison.facts["poisoned"], json!(true));
    assert_eq!(poison.facts["sanitized_ips"], json!(["140.82.121.4"]));
    assert_eq!(poison.facts["blocked_ips"].as_array().unwrap().len(), 2);

    for (mode, dom, expected) in [
        ("rule", "www.baidu.com", "cn_direct_dns"),
        ("rule", "github.com", "overseas_encrypted_dns"),
        ("global", "www.baidu.com", "overseas_encrypted_dns"),
        ("global", "github.com", "overseas_encrypted_dns"),
        ("direct", "github.com", "cn_direct_dns"),
        ("direct", "www.baidu.com", "cn_direct_dns"),
    ] {
        assert!(
            client
                .call("mode.set", json!({ "actor_kind": "human", "mode": mode }))
                .await
                .ok
        );
        let exp = client
            .call("dns.explain_split", json!({ "domain": dom }))
            .await;
        assert_eq!(exp.facts["route"], json!(expected), "mode={mode} dom={dom}");
    }

    let stats_before = client.call("dns.cache_stats", json!({})).await;
    assert_eq!(stats_before.code, ResponseCode::Ok);
    assert!(stats_before.facts["entries"].as_u64().unwrap() >= 2);
    assert!(stats_before.facts["hits"].as_u64().unwrap() >= 1);
    assert!(stats_before.facts["poison_blocked"].as_u64().unwrap() >= 2);
    assert!(stats_before.facts["fake_ip_entries"].as_u64().unwrap() >= 1);

    let flush_one = client
        .call(
            "dns.flush_cache",
            json!({ "domain": "github.com", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(flush_one.code, ResponseCode::Ok);
    assert_eq!(flush_one.facts["flushed_count"], json!(1));

    let flush_all = client
        .call("dns.flush_cache", json!({ "actor_kind": "human" }))
        .await;
    assert_eq!(flush_all.code, ResponseCode::Ok);
    assert_eq!(flush_all.facts["remaining_entries"], json!(0));
    let stats_after = client.call("dns.cache_stats", json!({})).await;
    assert_eq!(stats_after.facts["entries"], json!(0));
    assert!(stats_after.facts["flushes"].as_u64().unwrap() >= 2);

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
