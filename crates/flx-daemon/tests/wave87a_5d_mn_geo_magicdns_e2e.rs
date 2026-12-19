//! Wave 87A zero-mock full-stack E2E on isolated `0600` UDS + `127.0.0.1:0` mixed inbound:
//! 1. M:N concurrent multi-exit real forwarding (`exit-jp`, `exit-us`, `direct`, `block`) +
//!    selective disconnect on rule hot-reload & real-time `conn.list` grab-to-rule!
//! 2. 5D zero-regex routing: app process-tree inheritance (`executable_name` +
//!    `include_child_processes`), AI NL rule draft validation/preview (`rules.draft`), and
//!    paste-URL `rules.test` chain (`dns_split_route` + zero credential/query leak).
//! 3. GeoIP/GeoSite atomic hot-reload (with SSRF guard & malformed/tampered fail-closed rollback)
//!    + `.flx` MagicDNS physical cross-circle zero-leakage & Split-DNS anti-poisoning.

#[path = "support/wave87a_geo_dns.rs"]
mod geo_dns;
#[path = "support/wave87a_helpers.rs"]
mod helpers;

use std::fs;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::atomic::Ordering;

use flx_i18n::ResponseCode;
use helpers::{
    echo_line, http_get_via_mixed, open_connect_tunnel, seed_circle_peer, spawn_dual_target,
    spawn_upstream_hop, spawn_w87a_daemon, upsert_rule,
};
use serde_json::json;

#[tokio::test]
async fn wave87a_mn_concurrent_multi_exit_live_grab_and_selective_disconnect() {
    let (target_addr, target_hits, target_task) = spawn_dual_target().await;
    let (jp_addr, jp_hits, jp_task) = spawn_upstream_hop(target_addr).await;
    let (us_addr, us_hits, us_task) = spawn_upstream_hop(target_addr).await;
    let tp = target_addr.port();

    let (dir, handle, client) = spawn_w87a_daemon("mn-exit", true).await;
    let mixed = handle.mixed_listen_addr.expect("mixed port bound");
    assert!(mixed.ip().is_loopback());

    // Map `direct.wave87.test` -> `0.0.0.0` (non-loopback in pins; reaches local 127.0.0.1:<tp>).
    handle
        .runtime
        .dns
        .set_custom_record("direct.wave87.test", IpAddr::V4(Ipv4Addr::UNSPECIFIED))
        .unwrap();

    let payload = format!(
        "http://127.0.0.1:{}#exit-jp\nhttp://127.0.0.1:{}#exit-us\n",
        jp_addr.port(),
        us_addr.port()
    );
    assert_eq!(
        client
            .call(
                "nodes.import",
                json!({ "actor_kind": "human", "payload": payload })
            )
            .await
            .code,
        ResponseCode::Ok
    );
    assert_eq!(
        client
            .call(
                "node.select",
                json!({ "actor_kind": "human", "outbound": "exit-us" })
            )
            .await
            .code,
        ResponseCode::Ok
    );
    assert_eq!(
        client
            .call("mode.set", json!({ "actor_kind": "human", "mode": "rule" }))
            .await
            .code,
        ResponseCode::Ok
    );

    // Install M:N rules: A -> exit-jp, B -> exit-us, C -> direct, D -> block.
    for (id, dom, out) in [
        ("rule-a-jp", "jp.wave87.test", "exit-jp"),
        ("rule-b-us", "us.wave87.test", "exit-us"),
        ("rule-c-direct", "direct.wave87.test", "direct"),
        ("rule-d-block", "blocked.wave87.test", "block"),
    ] {
        let r = upsert_rule(
            &client,
            id,
            json!({ "type": "domain_suffix", "domain": dom }),
            out,
        )
        .await;
        assert_eq!(r.code, ResponseCode::Ok, "rule {id}: {r:?}");
    }

    // 1. Concurrent M:N real HTTP forwarding across 2 upstream hops + direct + block.
    let (r_jp, r_us, r_dir, r_blk) = tokio::join!(
        http_get_via_mixed(mixed, "jp.wave87.test", tp, "/via-jp"),
        http_get_via_mixed(mixed, "us.wave87.test", tp, "/via-us"),
        http_get_via_mixed(mixed, "direct.wave87.test", tp, "/via-direct"),
        http_get_via_mixed(mixed, "blocked.wave87.test", tp, "/blocked"),
    );
    assert!(r_jp.contains("TARGET_OK:/via-jp"), "r_jp={r_jp}");
    assert!(r_us.contains("TARGET_OK:/via-us"), "r_us={r_us}");
    assert!(r_dir.contains("TARGET_OK:/via-direct"), "r_dir={r_dir}");
    assert!(r_blk.starts_with("HTTP/1.1 502"), "r_blk={r_blk}");
    assert_eq!(jp_hits.load(Ordering::Relaxed), 1);
    assert_eq!(us_hits.load(Ordering::Relaxed), 1);
    assert_eq!(target_hits.load(Ordering::Relaxed), 3);

    // 2. Two simultaneous live CONNECT tunnels (A via exit-jp, B via exit-us).
    let mut tun_a = open_connect_tunnel(mixed, "jp.wave87.test", tp).await;
    let mut tun_b = open_connect_tunnel(mixed, "us.wave87.test", tp).await;
    assert_eq!(
        echo_line(&mut tun_a, "a1").await.as_deref(),
        Some("PONG:a1")
    );
    assert_eq!(
        echo_line(&mut tun_b, "b1").await.as_deref(),
        Some("PONG:b1")
    );

    // Hot-update Rule B (`us.wave87.test`: exit-us -> exit-jp): MUST disconnect ONLY Tunnel B!
    let hot = upsert_rule(
        &client,
        "rule-b-us",
        json!({ "type": "domain_suffix", "domain": "us.wave87.test" }),
        "exit-jp",
    )
    .await;
    assert_eq!(hot.code, ResponseCode::Ok, "hot={hot:?}");
    assert_eq!(hot.facts["closed_affected_conns"], json!(1));
    assert_eq!(hot.facts["preserved_conns"], json!(1));

    // Tunnel B MUST drop immediately; Tunnel A MUST stay alive uninterrupted!
    assert!(echo_line(&mut tun_b, "b-after").await.is_none());
    assert_eq!(
        echo_line(&mut tun_a, "a-still-alive").await.as_deref(),
        Some("PONG:a-still-alive")
    );
    drop(tun_b);

    // New traffic to `us.wave87.test` now hits `exit-jp` (not `exit-us`).
    let jp_before = jp_hits.load(Ordering::Relaxed);
    let us_before = us_hits.load(Ordering::Relaxed);
    let r_us2 = http_get_via_mixed(mixed, "us.wave87.test", tp, "/re-routed-jp").await;
    assert!(r_us2.contains("TARGET_OK:/re-routed-jp"));
    assert_eq!(jp_hits.load(Ordering::Relaxed), jp_before + 1);
    assert_eq!(us_hits.load(Ordering::Relaxed), us_before);

    // 3. Real-time connection grab -> add rule + selective disconnect.
    let mut tun_grab = open_connect_tunnel(mixed, "grab.wave87.test", tp).await;
    assert_eq!(
        echo_line(&mut tun_grab, "g1").await.as_deref(),
        Some("PONG:g1")
    );
    let active = client
        .call("conn.list", json!({ "state": "active", "limit": 20 }))
        .await;
    assert_eq!(active.code, ResponseCode::Ok);
    let grabbed = active.facts["connections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["host"] == "grab.wave87.test")
        .expect("live grab.wave87.test connection visible in conn.list");
    assert_eq!(grabbed["outbound"], json!("exit-us"));
    let grabbed_host = grabbed["host"].as_str().unwrap().to_string();

    let add_grab = upsert_rule(
        &client,
        "rule-grab-block",
        json!({ "type": "domain_suffix", "domain": grabbed_host }),
        "block",
    )
    .await;
    assert_eq!(add_grab.code, ResponseCode::Ok);
    assert_eq!(add_grab.facts["closed_affected_conns"], json!(1));
    assert!(add_grab.facts["preserved_conns"].as_u64().unwrap() >= 1);
    assert!(echo_line(&mut tun_grab, "g-after").await.is_none());
    assert_eq!(
        echo_line(&mut tun_a, "a-after-grab").await.as_deref(),
        Some("PONG:a-after-grab")
    );
    assert!(
        http_get_via_mixed(mixed, "grab.wave87.test", tp, "/blocked-now")
            .await
            .starts_with("HTTP/1.1 502")
    );

    drop(tun_grab);
    drop(tun_a);
    handle.shutdown().await;
    jp_task.abort();
    us_task.abort();
    target_task.abort();
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave87a_5d_rules_process_tree_ai_draft_and_paste_url_chain() {
    let (dir, handle, client) = spawn_w87a_daemon("5d-rules", false).await;
    let _ = seed_circle_peer(&handle, "personal", "p-mac", "mac-studio").await;

    let payload = "http://198.51.100.10:8080#exit-jp\nhttp://198.51.100.20:8080#exit-us\n";
    assert_eq!(
        client
            .call(
                "nodes.import",
                json!({ "actor_kind": "human", "payload": payload })
            )
            .await
            .code,
        ResponseCode::Ok
    );

    // 1. App process-tree inheritance (`executable_name` + `include_child_processes`).
    assert_eq!(
        client
            .call(
                "rules.set",
                json!({
                    "actor_kind": "human",
                    "id": "r-app-cursor",
                    "condition": {
                        "type": "app_process",
                        "name_or_bundle": "com.cursor.ide",
                        "executable_name": "Cursor",
                        "include_child_processes": true
                    },
                    "outbound": "exit-jp"
                })
            )
            .await
            .code,
        ResponseCode::Ok
    );
    assert_eq!(
        client
            .call(
                "rules.set",
                json!({
                    "actor_kind": "human",
                    "id": "r-app-safari",
                    "condition": {
                        "type": "app_process",
                        "name_or_bundle": "Safari",
                        "include_child_processes": false
                    },
                    "outbound": "direct"
                })
            )
            .await
            .code,
        ResponseCode::Ok
    );
    let child_hit = client
        .call(
            "rules.test",
            json!({ "target": "https://registry.npmjs.org/pkg", "app": "node", "app_ancestors": ["Cursor"] }),
        )
        .await;
    assert_eq!(child_hit.facts["matched_rule"], json!("r-app-cursor"));
    assert_eq!(child_hit.facts["target_outbound"], json!("exit-jp"));
    let child_miss = client
        .call(
            "rules.test",
            json!({ "target": "https://example.org/", "app": "WebKit", "app_ancestors": ["Safari"] }),
        )
        .await;
    assert_ne!(child_miss.facts["matched_rule"], json!("r-app-safari"));

    // 2. AI NL rule draft validation/preview (`rules.draft`) — strictly read-only!
    let before_count = client.call("rules.list", json!({})).await.facts["rules"]
        .as_array()
        .unwrap()
        .len();

    let d_nl = client
        .call(
            "rules.draft",
            json!({ "actor_kind": "ai", "actor_id": "mcp", "prompt": "claude.ai 走 exit-jp" }),
        )
        .await;
    assert_eq!(d_nl.code, ResponseCode::Ok, "d_nl={d_nl:?}");
    assert_eq!(d_nl.facts["preview_only"], json!(true));
    assert_eq!(d_nl.facts["requires_human_apply"], json!(true));
    assert_eq!(d_nl.facts["outbound_available"], json!(true));
    assert_eq!(d_nl.facts["draft"]["valid"], json!(true));
    assert_eq!(d_nl.facts["draft"]["outbound"], json!("exit-jp"));
    assert_eq!(
        d_nl.facts["draft"]["condition_view"]["type"],
        json!("domain_suffix")
    );

    let (sec_pw, sec_q) = ("W87A_DRAFT_PW", "W87A_DRAFT_TOK");
    let d_url = client
        .call(
            "rules.draft",
            json!({
                "actor_kind": "ai",
                "prompt": format!("route https://bob:{sec_pw}@api.vendor.test:8443/v1/chat?token={sec_q}#frag via exit-us")
            }),
        )
        .await;
    assert_eq!(d_url.code, ResponseCode::Ok);
    assert_eq!(
        d_url.facts["draft"]["condition_view"]["type"],
        json!("api_endpoint")
    );
    let d_url_raw = serde_json::to_string(&d_url).unwrap();
    assert!(!d_url_raw.contains(sec_pw) && !d_url_raw.contains(sec_q));

    let d_lockout = client
        .call("rules.draft", json!({ "prompt": "屏蔽 api.openai.com" }))
        .await;
    assert_eq!(d_lockout.code, ResponseCode::Ok);
    assert_eq!(d_lockout.facts["draft"]["valid"], json!(false));
    assert_eq!(
        d_lockout.facts["draft"]["anti_self_lockout_conflict"],
        json!(true)
    );

    // Negative guards on `rules.draft`: unknown field & untrusted_external.
    assert_eq!(
        client
            .call(
                "rules.draft",
                json!({ "prompt": "x.test 直连", "bogus": 1 })
            )
            .await
            .code,
        ResponseCode::InvalidArgument
    );
    assert_eq!(
        client
            .call(
                "rules.draft",
                json!({ "prompt": "x.test 直连", "trust": "untrusted_external" })
            )
            .await
            .code,
        ResponseCode::Unauthorized
    );
    assert_eq!(
        client.call("rules.list", json!({})).await.facts["rules"]
            .as_array()
            .unwrap()
            .len(),
        before_count
    );

    // 3. Paste-URL `rules.test` hit chain (API endpoint + credential strip + `dns_split_route`).
    assert_eq!(
        upsert_rule(
            &client,
            "r-api-v1",
            json!({ "type": "api_endpoint", "host": "api.vendor.test", "port": 8443, "path_prefix": "/v1" }),
            "exit-us"
        )
        .await
        .code,
        ResponseCode::Ok
    );
    let t_api = client
        .call(
            "rules.test",
            json!({
                "target": format!("https://bob:{sec_pw}@api.vendor.test:8443/v1/chat?token={sec_q}#h")
            }),
        )
        .await;
    assert_eq!(t_api.code, ResponseCode::Ok);
    assert_eq!(t_api.facts["matched_rule"], json!("r-api-v1"));
    assert_eq!(t_api.facts["target_outbound"], json!("exit-us"));
    assert_eq!(
        t_api.facts["dns_split_route"],
        json!("overseas_encrypted_dns")
    );
    let t_api_raw = serde_json::to_string(&t_api).unwrap();
    assert!(!t_api_raw.contains(sec_pw) && !t_api_raw.contains(sec_q));

    let t_flx = client
        .call(
            "rules.test",
            json!({ "target": "https://mac-studio.personal.flx/api?tok=NOLEAK87" }),
        )
        .await;
    assert_eq!(t_flx.facts["dns_split_route"], json!("magic_dns"));
    assert!(!serde_json::to_string(&t_flx).unwrap().contains("NOLEAK87"));

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave87a_geo_atomic_hot_reload_rollback_and_magicdns_circle_isolation() {
    geo_dns::run_geo_and_magicdns_suite().await;
}
