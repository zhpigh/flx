//! Wave 86A isolated zero-mock all-protocol & daily-driver stress E2E suite
//! (`0600` UDS + `127.0.0.1:0` only; ZERO touch to host `networksetup` or Clash Verge):
//! 1. All 6 mainstream protocols (VLESS+Reality, Hysteria2, TUIC, SS2022, Trojan, WireGuard)
//!    across Clash YAML / V2Ray Base64 / Sing-box JSON / Raw URI list + `clash://`,
//!    `shadowrocket://`, `sub://` deep-links, lossless params, and 100% redacted `ImportWarning`s.
//! 2. Tri-state routing (`rule`/`global`/`direct`) + `block` reject + process-tree inheritance
//!    (`executable_name` + `include_child_processes`) + live `conn.list` catch-and-rule selective
//!    disconnect (`diff_affected_connections`).
//! 3. Real concurrent `NonZeroU32` TCP latency probing (zero fake `0 ms`) + real node drop ->
//!    `health.evaluate_failover` seamless switch, `StrictHold`, and cooldown hysteresis.
//! 4. FakeIP + Split-DNS 3-mode (`rule`/`global`/`direct`) anti-poisoning, cache hits & flush.
//! 5. Multi-Circle (`circle-a` / `circle-b`) isolation, `circle.exit_failover`, `mesh.path_status`,
//!    real UDP hole-punching Relay->Direct P2P upgrade (`p99 < 15 ms`), and full-outage DTN replay.

#[path = "support/wave86a_fixtures.rs"]
mod fixtures;
#[path = "support/wave86a_helpers.rs"]
mod helpers;
#[path = "support/wave86a_mesh_dtn.rs"]
mod mesh_dtn;
#[path = "support/wave86a_tristate.rs"]
mod tristate;

use std::fs;
use std::time::Instant;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use fixtures::{
    SECRET_SUB_TOK, assert_all6_nodes_intact, assert_zero_secret_leak, build_all6_clash_yaml,
    build_all6_singbox_json, build_all6_uri_lines, pct_encode_url,
};
use flx_i18n::ResponseCode;
use helpers::{spawn_http_sub_server, spawn_isolated_daemon};
use serde_json::json;
use tokio::net::TcpListener;

#[tokio::test]
async fn wave86a_1_all6_protocols_multiformat_deeplinks_and_redacted_warnings() {
    let (dir, handle, client) = spawn_isolated_daemon("all6-sub", false).await;

    // Production SSRF guard MUST reject loopback and metadata inside deep-links with zero leaks.
    for blocked in [
        format!(
            "clash://install-config?url={}",
            pct_encode_url(&format!("http://127.0.0.1:9999/sub?token={SECRET_SUB_TOK}"))
        ),
        format!(
            "shadowrocket://add/sub://{}",
            STANDARD.encode(format!(
                "http://169.254.169.254/latest?token={SECRET_SUB_TOK}"
            ))
        ),
    ] {
        let err = client.call("sub.fetch", json!({ "url": blocked })).await;
        assert!(!err.ok, "production SSRF must block {blocked}");
        assert_zero_secret_leak(&serde_json::to_value(&err).unwrap());
    }

    // Explicit test-only loopback allowance for local HTTP subscription servers.
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);

    let (clash_addr, t1) = spawn_http_sub_server(build_all6_clash_yaml("clash")).await;
    let (b64_addr, t2) =
        spawn_http_sub_server(STANDARD.encode(build_all6_uri_lines("v2b64"))).await;
    let (sb_addr, t3) = spawn_http_sub_server(build_all6_singbox_json("sbox")).await;
    let (uri_addr, t4) = spawn_http_sub_server(build_all6_uri_lines("rawuri")).await;

    let cases = [
        (
            "clash",
            "grp-clash",
            format!(
                "clash://install-config?url={}&name=w86",
                pct_encode_url(&format!("http://{clash_addr}/sub?token={SECRET_SUB_TOK}"))
            ),
        ),
        (
            "v2b64",
            "grp-v2b64",
            format!(
                "shadowrocket://add/sub://{}?remark=w86",
                STANDARD.encode(format!("http://{b64_addr}/sub?token={SECRET_SUB_TOK}"))
            ),
        ),
        (
            "sbox",
            "grp-sbox",
            format!(
                "sub://{}#w86",
                URL_SAFE_NO_PAD.encode(format!("http://{sb_addr}/sub?token={SECRET_SUB_TOK}"))
            ),
        ),
        (
            "rawuri",
            "grp-rawuri",
            format!("http://{uri_addr}/raw?token={SECRET_SUB_TOK}"),
        ),
    ];

    for (prefix, group, sub_url) in cases {
        let r = client
            .call(
                "sub.fetch",
                json!({ "url": sub_url, "group": group, "actor_kind": "human" }),
            )
            .await;
        assert_eq!(r.code, ResponseCode::Ok, "{prefix} sub.fetch failed: {r:?}");
        assert_eq!(r.facts["imported_count"], json!(6), "prefix={prefix}");
        assert_eq!(r.facts["skipped_count"], json!(2), "prefix={prefix}");
        assert!(r.facts["warning_count"].as_u64().unwrap() >= 2);
        assert!(r.facts["structured_warnings"].as_array().unwrap().len() >= 2);
        assert_zero_secret_leak(&serde_json::to_value(&r).unwrap());
    }

    // Also verify fault-tolerant URI bundle import directly via `nodes.import`.
    let raw_direct = client
        .call(
            "nodes.import",
            json!({ "payload": build_all6_uri_lines("directimp"), "actor_kind": "human" }),
        )
        .await;
    assert_eq!(raw_direct.code, ResponseCode::Ok, "{raw_direct:?}");
    assert!(raw_direct.facts["warning_count"].as_u64().unwrap() >= 1);
    assert_zero_secret_leak(&serde_json::to_value(&raw_direct).unwrap());

    let stored = handle.control_plane.list_nodes().await;
    for prefix in ["clash", "v2b64", "sbox", "rawuri"] {
        assert_all6_nodes_intact(&stored, prefix);
    }

    let list_view = client.call("nodes.list", json!({})).await;
    assert_eq!(list_view.code, ResponseCode::Ok);
    assert_zero_secret_leak(&serde_json::to_value(&list_view).unwrap());
    let audit = client.call("audit.list", json!({})).await;
    assert_zero_secret_leak(&serde_json::to_value(&audit).unwrap());

    for t in [t1, t2, t3, t4] {
        t.abort();
    }
    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave86a_2_tristate_mixed_proxy_process_tree_and_catch_live_rule_selective_disconnect() {
    tristate::run_tristate_process_tree_and_catch_live().await;
}

#[tokio::test]
async fn wave86a_3_real_nonzero_latency_probe_and_ewma_failover_strict_hold_cooldown() {
    let (dir, handle, client) = spawn_isolated_daemon("latency-fo", false).await;
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);

    let l_primary = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let l_fast = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let l_slow = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let l_out = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let (p_pri, p_fast, p_slow, p_out) = (
        l_primary.local_addr().unwrap().port(),
        l_fast.local_addr().unwrap().port(),
        l_slow.local_addr().unwrap().port(),
        l_out.local_addr().unwrap().port(),
    );

    let uris = format!(
        "vless://550e8400-e29b-41d4-a716-446655440000@127.0.0.1:{p_pri}#edge-primary\n\
         vless://550e8400-e29b-41d4-a716-446655440000@127.0.0.1:{p_fast}#edge-backup-fast\n\
         vless://550e8400-e29b-41d4-a716-446655440000@127.0.0.1:{p_slow}#edge-backup-slow\n\
         vless://550e8400-e29b-41d4-a716-446655440000@127.0.0.1:{p_out}#outside-fast\n"
    );
    assert!(
        client
            .call(
                "nodes.import",
                json!({ "actor_kind": "human", "payload": uris }),
            )
            .await
            .ok
    );
    assert!(
        client
            .call(
                "group.upsert",
                json!({
                    "actor_kind": "human", "group_id": "pool-strict", "name": "Strict Pool",
                    "enabled": true, "strategy": "fastest", "outage_policy": "strict_hold",
                    "node_ids": ["edge-primary", "edge-backup-fast", "edge-backup-slow"]
                }),
            )
            .await
            .ok
    );
    assert!(
        client
            .call(
                "node.select",
                json!({ "actor_kind": "human", "outbound": "edge-primary" }),
            )
            .await
            .ok
    );

    // Real concurrent TCP probe -> ALL 4 return NonZeroU32 rtt_ms >= 1 (zero fake 0 ms).
    let lat = client
        .call(
            "nodes.test_latency",
            json!({ "names": ["edge-primary", "edge-backup-fast", "edge-backup-slow", "outside-fast"], "timeout_ms": 1500 }),
        )
        .await;
    assert_eq!(lat.code, ResponseCode::Ok, "{lat:?}");
    assert_eq!(lat.facts["reachable_count"], json!(4));
    for r in lat.facts["results"].as_array().unwrap() {
        assert_eq!(r["reachable"], json!(true));
        assert!(r["rtt_ms"].as_u64().unwrap_or(0) >= 1, "no fake 0 ms: {r}");
        assert_eq!(r["latency"]["status"], json!("reachable_ms"));
    }

    // Calibrate distinct EWMA latencies so backup-fast beats backup-slow while outside-fast is fastest.
    let now = Instant::now();
    handle
        .runtime
        .adaptive_scorer
        .record_success_at("edge-backup-fast", 14, now);
    handle
        .runtime
        .adaptive_scorer
        .record_success_at("edge-backup-slow", 88, now);
    handle
        .runtime
        .adaptive_scorer
        .record_success_at("outside-fast", 3, now);

    // Shut down primary TCP listener and probe 3 real failures.
    drop(l_primary);
    for _ in 0..3 {
        let dead_probe = client
            .call(
                "nodes.test_latency",
                json!({ "names": ["edge-primary"], "timeout_ms": 800 }),
            )
            .await;
        let r = &dead_probe.facts["results"][0];
        assert_eq!(r["reachable"], json!(false));
        assert!(r["rtt_ms"].is_null());
        assert_eq!(r["latency"]["status"], json!("unreachable"));
    }

    // Seamless EWMA auto-failover to next-best healthy node inside StrictHold pool.
    let fo = client
        .call(
            "health.evaluate_failover",
            json!({ "group": "pool-strict", "now_ms": 2_000_000u64, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(fo.code, ResponseCode::Ok, "{fo:?}");
    assert_eq!(fo.facts["switched"], json!(true), "fo={fo:?}");
    assert_eq!(fo.facts["previous_outbound"], json!("edge-primary"));
    assert_eq!(fo.facts["selected_outbound"], json!("edge-backup-fast"));
    assert_eq!(fo.facts["strict_hold_preserved"], json!(true));
    assert!(fo.facts["selected_ewma_ms"].as_u64().unwrap() >= 1);

    // Cooldown hysteresis suppresses rapid flapping inside 30s window.
    let flap = client
        .call(
            "health.evaluate_failover",
            json!({ "group": "pool-strict", "consecutive_failures": 4, "now_ms": 2_005_000u64, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(flap.facts["switched"], json!(false));
    assert_eq!(flap.facts["suppressed_by_cooldown"], json!(true));
    assert_eq!(flap.facts["suppressed_flaps"], json!(1));

    // Drop remaining pool nodes -> pool exhausted, StrictHold NEVER leaks to `outside-fast`.
    drop(l_fast);
    drop(l_slow);
    let _ = client
        .call(
            "nodes.test_latency",
            json!({ "names": ["edge-backup-fast", "edge-backup-slow"], "timeout_ms": 800 }),
        )
        .await;
    let ex = client
        .call(
            "health.evaluate_failover",
            json!({ "group": "pool-strict", "consecutive_failures": 4, "now_ms": 2_050_000u64, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(ex.facts["switched"], json!(false));
    assert_eq!(ex.facts["pool_exhausted"], json!(true));
    assert_eq!(ex.facts["strict_hold_preserved"], json!(true));
    assert_eq!(ex.facts["selected_outbound"], json!("edge-backup-fast"));

    drop(l_out);
    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave86a_4_fakeip_split_dns_tristate_anti_poison_and_cache_lifecycle() {
    tristate::run_fakeip_split_dns_tristate().await;
}

#[tokio::test]
async fn wave86a_5_multi_circle_isolation_udp_holepunch_p2p_upgrade_and_dtn_outage_recovery() {
    mesh_dtn::run_multi_circle_p2p_and_dtn().await;
}
