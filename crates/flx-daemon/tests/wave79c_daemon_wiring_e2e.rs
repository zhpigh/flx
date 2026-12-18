//! Wave 79C zero-mock live UDS daemon E2E verification suite:
//! 1. Real loopback concurrent `NonZeroU32` latency probing & immediate `status`/`nodes.list` write-back,
//!    honest timeout/unreachable/untested reporting (zero fake `0 ms`), plus fault-tolerant subscription
//!    `warning_count`/`warnings` passthrough with zero raw URL/token leakage.
//! 2. Selective active-connection disconnect (`diff_affected_connections`) on `mode.set` and `rules.set`,
//!    closing ONLY connections whose routing decision actually changed while preserving unaffected streams.
//! 3. Per-circle hard-isolated Exit Node auto-failover RPC (`circle.exit_failover`) over `0600` UDS:
//!    primary offline/revoked -> same-circle standby failover, zero cross-circle leakage from `work`,
//!    and fail-closed rejection of unknown fields (`deny_unknown`) and `untrusted_external`.

#[path = "support/wave79c_helpers.rs"]
mod helpers;

use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::time::Duration;

use flx_core::{Actor, OutboundNode, OutboundProtocol, ProbeLatency, Transport};
use flx_daemon::{ConnOpenSpec, probe_nodes_latency_with_transport};
use flx_i18n::ResponseCode;
use flx_mesh::PERSONAL_CIRCLE_ID;
use flx_proto::transport::BootstrapResolver;
use helpers::{
    BlackholeTransport, closed_loopback_port, seed_personal_and_work_circles, spawn_daemon,
    spawn_http_sub, spawn_live_tcp, spawn_single_a_dns,
};
use serde_json::json;

#[tokio::test]
async fn wave79c_real_latency_writeback_timeout_and_sub_warnings_passthrough() {
    let live_addr = spawn_live_tcp().await;
    let closed_port = closed_loopback_port().await;

    let secret_tok = "W79C_SUPER_SECRET_SUB_TOKEN_9876";
    let sub_yaml = format!(
        "proxies:\n\
         \x20 - {{ name: \"Live-Edge\", type: vless, server: 127.0.0.1, port: {}, uuid: 550e8400-e29b-41d4-a716-446655440000 }}\n\
         \x20 - {{ name: \"Closed-Edge\", type: vless, server: 127.0.0.1, port: {closed_port}, uuid: 550e8400-e29b-41d4-a716-446655440000 }}\n\
         \x20 - {{ name: \"Untested-Edge\", type: vless, server: 198.51.100.42, port: 443, uuid: 550e8400-e29b-41d4-a716-446655440000 }}\n\
         \x20 - {{ name: \"Bad-SSRF\", type: ss, server: 169.254.169.254, port: 80, cipher: aes-256-gcm, password: secret-pw-{secret_tok} }}\n\
         \x20 - {{ name: \"Bad-Port\", type: ss, server: 198.51.100.55, port: 0, cipher: aes-256-gcm, password: pw }}\n",
        live_addr.port()
    );
    let (sub_addr, _sub_body) = spawn_http_sub(sub_yaml).await;
    let (dir, handle, client) = spawn_daemon("lat-sub").await;
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);

    let sub_url = format!("http://{sub_addr}/feed?token={secret_tok}");
    let fetched = client
        .call(
            "sub.fetch",
            json!({ "url": sub_url, "group": "w79c-sub", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(fetched.code, ResponseCode::Ok, "sub.fetch={fetched:?}");
    assert_eq!(fetched.facts["imported_count"], json!(3));
    assert_eq!(fetched.facts["skipped_count"], json!(2));
    assert!(fetched.facts["warning_count"].as_u64().unwrap() >= 2);
    assert!(fetched.facts["warnings"].as_array().unwrap().len() >= 2);
    let fetched_raw = serde_json::to_string(&fetched).unwrap();
    assert!(!fetched_raw.contains(secret_tok) && !fetched_raw.contains("token="));

    let refreshed = client
        .call(
            "sub.refresh",
            json!({ "group": "w79c-sub", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(refreshed.code, ResponseCode::Ok);
    assert_eq!(refreshed.facts["imported_count"], json!(3));
    assert!(refreshed.facts["warning_count"].as_u64().unwrap() >= 2);
    let refreshed_raw = serde_json::to_string(&refreshed).unwrap();
    assert!(!refreshed_raw.contains(secret_tok) && !refreshed_raw.contains("token="));

    let sel = client
        .call(
            "node.select",
            json!({ "outbound": "Live-Edge", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(sel.code, ResponseCode::Ok);
    let st_before = client.call("status", json!({})).await;
    assert!(st_before.facts["last_rtt_ms"].is_null());
    assert_eq!(
        st_before.facts["selected_outbound_latency"]["status"],
        json!("untested")
    );

    let lat = client
        .call(
            "nodes.test_latency",
            json!({ "names": ["Live-Edge", "Closed-Edge"], "timeout_ms": 800 }),
        )
        .await;
    assert_eq!(lat.code, ResponseCode::Ok, "lat={lat:?}");
    assert_eq!(lat.facts["tested_count"], json!(2));
    assert_eq!(lat.facts["reachable_count"], json!(1));
    assert_eq!(lat.facts["unreachable_count"], json!(1));

    let results = lat.facts["results"].as_array().unwrap();
    let live_r = results.iter().find(|r| r["name"] == "Live-Edge").unwrap();
    let live_ms = live_r["rtt_ms"].as_u64().unwrap();
    assert!(live_r["reachable"] == json!(true) && live_ms >= 1);
    assert_eq!(live_r["latency"]["status"], json!("reachable_ms"));
    assert_eq!(live_r["latency"]["latency_ms"], json!(live_ms));

    let closed_r = results.iter().find(|r| r["name"] == "Closed-Edge").unwrap();
    assert_eq!(closed_r["reachable"], json!(false));
    assert!(closed_r["rtt_ms"].is_null());
    assert_eq!(closed_r["latency"]["status"], json!("unreachable"));

    let st_after = client.call("status", json!({})).await;
    assert_eq!(st_after.facts["selected_outbound"], json!("Live-Edge"));
    assert_eq!(st_after.facts["last_rtt_ms"], json!(live_ms));
    assert_eq!(
        st_after.facts["selected_outbound_latency"]["status"],
        json!("reachable_ms")
    );

    let list = client.call("nodes.list", json!({})).await;
    let nodes = list.facts["nodes"].as_array().unwrap();
    let n_live = nodes.iter().find(|n| n["name"] == "Live-Edge").unwrap();
    assert_eq!(n_live["last_rtt_ms"], json!(live_ms));
    assert_eq!(n_live["probe_latency"]["status"], json!("reachable_ms"));
    let n_closed = nodes.iter().find(|n| n["name"] == "Closed-Edge").unwrap();
    assert!(n_closed["last_rtt_ms"].is_null());
    assert_eq!(n_closed["probe_latency"]["status"], json!("unreachable"));
    let n_untested = nodes.iter().find(|n| n["name"] == "Untested-Edge").unwrap();
    assert!(n_untested["last_rtt_ms"].is_null());
    assert_eq!(n_untested["probe_latency"]["status"], json!("untested"));

    let dns_addr = spawn_single_a_dns(Ipv4Addr::new(198, 51, 100, 99)).await;
    let resolver = Arc::new(
        BootstrapResolver::with_servers(vec![dns_addr])
            .with_timeouts(Duration::from_millis(300), Duration::from_secs(1)),
    );
    let timeout_node = OutboundNode::new(
        "Blackhole-Timeout",
        OutboundProtocol::Vless,
        "bh-timeout.test.example",
        443,
        None,
        BTreeMap::new(),
    );
    let to_res = probe_nodes_latency_with_transport(
        vec![timeout_node],
        120,
        resolver,
        Arc::new(BlackholeTransport) as Arc<dyn Transport>,
    )
    .await;
    assert_eq!(to_res.len(), 1);
    assert!(!to_res[0].reachable && to_res[0].rtt_ms.is_none());
    assert_eq!(to_res[0].latency, ProbeLatency::Timeout);
    assert_eq!(to_res[0].error.as_deref(), Some("timeout"));

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave79c_selective_disconnect_on_mode_switch_and_rule_hot_reload() {
    let (dir, handle, client) = spawn_daemon("selective").await;
    let payload = "vless://550e8400-e29b-41d4-a716-446655440000@198.51.100.10:443#Proxy-HK\n";
    assert_eq!(
        client
            .call(
                "nodes.import",
                json!({ "payload": payload, "actor_kind": "human" })
            )
            .await
            .code,
        ResponseCode::Ok
    );
    assert_eq!(
        client
            .call(
                "node.select",
                json!({ "outbound": "Proxy-HK", "actor_kind": "human" })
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
                    "id": "r-cn-direct",
                    "condition": { "type": "domain_suffix", "domain": "cn.example.com" },
                    "outbound": "direct",
                    "actor_kind": "human"
                }),
            )
            .await
            .code,
        ResponseCode::Ok
    );

    let reg_conn = |host: &str, outbound: &str| {
        handle
            .runtime
            .conn_tracker
            .try_register(ConnOpenSpec {
                network: "tcp".into(),
                host: host.into(),
                port: 443,
                rule_type: "FINAL".into(),
                rule_payload: String::new(),
                group: None,
                outbound: outbound.into(),
                circle_id: None,
            })
            .unwrap()
    };
    let guard_cn = reg_conn("cn.example.com", "direct");
    let guard_global = reg_conn("global.example.com", "Proxy-HK");

    let mode_resp = client
        .call(
            "mode.set",
            json!({ "mode": "direct", "actor_kind": "human", "reason": "w79c mode switch" }),
        )
        .await;
    assert_eq!(mode_resp.code, ResponseCode::Ok, "mode_resp={mode_resp:?}");
    assert_eq!(mode_resp.facts["closed_affected_conns"], json!(1));
    assert_eq!(mode_resp.facts["preserved_conns"], json!(1));
    assert!(guard_global.is_cancelled() && !guard_cn.is_cancelled());
    assert_eq!(handle.runtime.conn_tracker.stats().active_count, 1);
    drop(guard_global);

    assert_eq!(
        client
            .call("mode.set", json!({ "mode": "rule", "actor_kind": "human" }))
            .await
            .code,
        ResponseCode::Ok
    );
    let guard_flip = reg_conn("flip.example.com", "Proxy-HK");
    let rule_resp = client
        .call(
            "rules.set",
            json!({
                "id": "r-flip-direct",
                "condition": { "type": "domain_suffix", "domain": "flip.example.com" },
                "outbound": "direct",
                "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(rule_resp.code, ResponseCode::Ok, "rule_resp={rule_resp:?}");
    assert_eq!(rule_resp.facts["closed_affected_conns"], json!(1));
    assert_eq!(rule_resp.facts["preserved_conns"], json!(1));
    assert!(guard_flip.is_cancelled() && !guard_cn.is_cancelled());
    assert_eq!(handle.runtime.conn_tracker.stats().active_count, 1);

    drop(guard_flip);
    drop(guard_cn);
    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave79c_circle_exit_failover_isolation_revocation_and_guards() {
    let (dir, handle, client) = spawn_daemon("circle-fo").await;
    let owner = Actor::Human("owner".to_string());
    seed_personal_and_work_circles(&handle, &owner).await;

    for (cid, pid, prio) in [
        (PERSONAL_CIRCLE_ID, "p-exit-1", 1u16),
        (PERSONAL_CIRCLE_ID, "p-exit-2", 2u16),
        ("work", "w-exit-1", 1u16),
    ] {
        let reg = client
            .call(
                "circle.exit_failover",
                json!({
                    "action": "register",
                    "circle_id": cid,
                    "peer_id": pid,
                    "priority": prio,
                    "actor_kind": "human"
                }),
            )
            .await;
        assert_eq!(reg.code, ResponseCode::Ok, "reg={reg:?}");
        assert_eq!(reg.facts["circle_isolated"], json!(true));
    }

    let init = client
        .call(
            "circle.exit_failover",
            json!({ "circle_id": PERSONAL_CIRCLE_ID, "requester_peer_id": "p-phone" }),
        )
        .await;
    assert_eq!(init.code, ResponseCode::Ok);
    assert_eq!(init.facts["selected_exit_peer_id"], json!("p-exit-1"));
    assert_eq!(init.facts["failover_occurred"], json!(false));
    assert_eq!(init.facts["circle_isolated"], json!(true));

    handle
        .runtime
        .wave31
        .circles
        .write()
        .await
        .disconnect_peer(PERSONAL_CIRCLE_ID, "p-exit-1", &owner)
        .unwrap();
    let fo = client
        .call(
            "circle.exit_failover",
            json!({ "circle_id": PERSONAL_CIRCLE_ID, "requester_peer_id": "p-phone" }),
        )
        .await;
    assert_eq!(fo.code, ResponseCode::Ok, "fo={fo:?}");
    assert_eq!(fo.facts["selected_exit_peer_id"], json!("p-exit-2"));
    assert_eq!(fo.facts["failover_occurred"], json!(true));
    assert_eq!(fo.facts["previous_exit_peer_id"], json!("p-exit-1"));
    assert_eq!(
        fo.facts["failover_reason"],
        json!("peer_offline_or_removed")
    );
    assert_eq!(fo.facts["circle_isolated"], json!(true));

    let rev = client
        .call(
            "circle.exit_failover",
            json!({
                "action": "revoke",
                "circle_id": PERSONAL_CIRCLE_ID,
                "peer_id": "p-exit-2",
                "requester_peer_id": "p-phone",
                "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(rev.code, ResponseCode::Ok, "rev={rev:?}");
    assert_eq!(rev.facts["verdict"], json!("no_available_exit"));
    assert!(rev.facts["selected_exit_peer_id"].is_null());
    assert_eq!(
        rev.facts["failover_reason"],
        json!("no_healthy_exit_in_circle")
    );
    assert_eq!(rev.facts["circle_isolated"], json!(true));

    let work_ok = client
        .call(
            "circle.exit_failover",
            json!({ "circle_id": "work", "requester_peer_id": "w-client" }),
        )
        .await;
    assert_eq!(work_ok.code, ResponseCode::Ok);
    assert_eq!(work_ok.facts["selected_exit_peer_id"], json!("w-exit-1"));
    assert_eq!(work_ok.facts["circle_isolated"], json!(true));

    let bad_field = client
        .call(
            "circle.exit_failover",
            json!({
                "circle_id": PERSONAL_CIRCLE_ID,
                "requester_peer_id": "p-phone",
                "cross_circle_override": true
            }),
        )
        .await;
    assert_eq!(bad_field.code, ResponseCode::InvalidArgument);

    let untrusted = client
        .call(
            "circle.exit_failover",
            json!({
                "circle_id": "work",
                "requester_peer_id": "w-client",
                "trust": "untrusted_external"
            }),
        )
        .await;
    assert_eq!(untrusted.code, ResponseCode::Unauthorized);

    let ai_revoke = client
        .call(
            "circle.exit_failover",
            json!({
                "action": "revoke",
                "circle_id": "work",
                "peer_id": "w-exit-1",
                "actor_kind": "ai",
                "actor_id": "bot"
            }),
        )
        .await;
    assert_eq!(ai_revoke.code, ResponseCode::Unauthorized);

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
