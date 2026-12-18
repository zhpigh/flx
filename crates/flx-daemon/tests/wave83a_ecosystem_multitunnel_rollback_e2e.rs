//! Wave 83A zero-mock E2E:
//! 1. Subscription deep-link unpacking (`clash://`, `shadowrocket://`, `sub://`) + SSRF/redaction.
//! 2. Four ecosystem clients (`mgo`, `sen`, `emo`, `ori`) concurrently sharing one `0600` `flx.sock`.
//! 3. Live `l1.observability` telemetry (`tunnels` by `qos_class`/`reuse_key`, `connections`, `pipes`, `dns`, `failover`, `sysproxy`).
//! 4. 3-mode Split-DNS (`Rule`/`Global`/`Direct`) zero-leak + anti-poisoning.
//! 5. EWMA auto-failover to healthy low-latency node (zero fake `0 ms`).
//! 6. Atomic sysproxy + DNS rollback on `daemon.stop`/graceful exit AND startup crash-leftover snapshot recovery.

#[path = "support/wave82a_four_pipes.rs"]
mod support;
#[path = "support/wave83a_helpers.rs"]
mod w83;

use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_capture::InMemorySysProxyDriver;
use flx_core::{DnsUpstreamRoute, OutboundNode, OutboundProtocol};
use flx_daemon::link_core::l1_observability;
use flx_i18n::ResponseCode;
use serde_json::json;
use support::{
    add_circle_peer, now_ms, spawn_real_echo_server, spawn_real_http_connect_hop,
    spawn_real_socks5_hop, unique_tmp_dir,
};
use w83::{
    pre_flx_snapshot, run_four_ecosystem_clients, spawn_isolated_daemon, spawn_sub_http_server,
};

#[tokio::test]
async fn wave83a_ecosystem_four_clients_failover_dns_deeplink_and_rollback_e2e() {
    let dir = unique_tmp_dir("w83a");
    let pre_snap = pre_flx_snapshot();
    let driver = Arc::new(InMemorySysProxyDriver::new(pre_snap.clone()));
    let (h, client, link) = spawn_isolated_daemon(&dir, Arc::clone(&driver)).await;

    // Production SSRF switches default OFF; enable test-only loopback flags explicitly.
    assert!(!h.runtime.allow_loopback_sub_fetch());
    assert!(!h.runtime.tunnels.allow_loopback());
    assert!(!h.runtime.tunnels.allow_loopback_hops());
    h.runtime.set_allow_loopback_sub_fetch_for_test(true);
    h.runtime.tunnels.set_allow_loopback_for_test(true);
    h.runtime.tunnels.set_allow_loopback_hops_for_test(true);

    // 1. Deep-link sub.fetch E2E (clash:// + shadowrocket://) & SSRF/redaction check.
    let sub_yaml = "proxies:\n  - { name: DeepLink-HK, type: ss, server: 198.51.100.77, port: 8388, cipher: aes-256-gcm, password: pw1 }\n";
    let (sub_addr, sub_task) = spawn_sub_http_server(sub_yaml.to_string()).await;
    let raw_sub = format!("http://{sub_addr}/sub?token=dl_secret_83a");
    let clash_dl = format!(
        "  clash://install-config?url={}  \n",
        raw_sub
            .replace(':', "%3A")
            .replace('/', "%2F")
            .replace('?', "%3F")
            .replace('=', "%3D")
    );
    let sub_ok = client
        .call("sub.fetch", json!({ "url": clash_dl, "group": "dl-group" }))
        .await;
    assert_eq!(sub_ok.code, ResponseCode::Ok, "{sub_ok:?}");
    assert_eq!(sub_ok.facts["imported_count"], json!(1));
    assert!(
        !serde_json::to_string(&sub_ok)
            .unwrap()
            .contains("dl_secret_83a")
    );

    let ssrf_dl = format!(
        "shadowrocket://add/sub://{}",
        STANDARD.encode("http://169.254.169.254/latest?token=meta_secret_999")
    );
    let ssrf_err = client.call("sub.fetch", json!({ "url": ssrf_dl })).await;
    assert_eq!(ssrf_err.code, ResponseCode::InvalidArgument);
    assert!(
        !serde_json::to_string(&ssrf_err)
            .unwrap()
            .contains("meta_secret_999")
    );
    sub_task.abort();

    // 2. Concurrent 4-ecosystem workload on the same 0600 flx.sock: mgo + sen + emo + ori.
    add_circle_peer(&h, "personal", "peer-emo-1", "emo-phone").await;
    add_circle_peer(&h, "personal", "peer-ori-1", "ori-mac").await;
    let (echo_addr, _echo_hits, echo_task) = spawn_real_echo_server().await;
    let socks_hop = spawn_real_socks5_hop(IpAddr::V4(Ipv4Addr::LOCALHOST)).await;
    let http_hop = spawn_real_http_connect_hop(IpAddr::V6(Ipv6Addr::LOCALHOST)).await;
    run_four_ecosystem_clients(&h, &link, echo_addr, socks_hop.addr, http_hop.addr).await;

    // 3. Split-DNS 3-mode zero-leak + anti-poisoning verification.
    h.runtime
        .dns
        .insert_cache(
            "www.baidu.com",
            IpAddr::V4(Ipv4Addr::new(110, 242, 68, 3)),
            DnsUpstreamRoute::ChinaDirect,
            120,
        )
        .unwrap();
    let d_rule = client
        .call("dns.resolve", json!({ "domain": "www.baidu.com" }))
        .await;
    assert_eq!(d_rule.facts["resolution"]["cache_hit"], json!(true));
    assert_eq!(
        d_rule.facts["resolution"]["upstream_route"],
        json!("china_direct")
    );
    let d_poison = client
        .call(
            "dns.explain_split",
            json!({ "domain": "github.com", "answer_ips": ["10.0.0.1", "140.82.121.4"] }),
        )
        .await;
    assert_eq!(d_poison.facts["route"], json!("overseas_encrypted_dns"));
    assert_eq!(d_poison.facts["poisoned"], json!(true));
    assert_eq!(d_poison.facts["sanitized_ips"], json!(["140.82.121.4"]));

    for (mode, domain, expected_route) in [
        ("global", "www.baidu.com", "overseas_encrypted_dns"),
        ("direct", "github.com", "cn_direct_dns"),
        ("rule", "www.baidu.com", "cn_direct_dns"),
    ] {
        let m = client
            .call(
                "mode.set",
                json!({ "mode": mode, "actor_kind": "human", "actor_id": "owner" }),
            )
            .await;
        assert_eq!(m.code, ResponseCode::Ok);
        let exp = client
            .call("dns.explain_split", json!({ "domain": domain }))
            .await;
        assert_eq!(exp.facts["route"], json!(expected_route));
    }

    // 4. EWMA auto-failover to healthy low-latency node (zero fake 0ms).
    let nodes = vec![
        OutboundNode::new(
            "hk-dead",
            OutboundProtocol::Socks5,
            "198.51.100.81",
            1080,
            None,
            Default::default(),
        ),
        OutboundNode::new(
            "jp-fast",
            OutboundProtocol::Socks5,
            "198.51.100.82",
            1080,
            None,
            Default::default(),
        ),
    ];
    let _ = h
        .control_plane
        .upsert_group_nodes_with_context(
            &flx_core::Actor::Human("owner".into()),
            nodes,
            "seed failover nodes",
            &flx_core::PlaneContext::default(),
        )
        .await
        .unwrap();
    let sel = client
        .call(
            "node.select",
            json!({ "outbound": "hk-dead", "actor_kind": "human", "actor_id": "owner" }),
        )
        .await;
    assert_eq!(sel.code, ResponseCode::Ok);
    {
        let mut lc = h.runtime.latency_cache.write().await;
        lc.insert("DeepLink-HK".into(), 65);
        lc.insert("jp-fast".into(), 12);
    }
    h.runtime.adaptive_scorer.record_success("DeepLink-HK", 65);
    h.runtime.adaptive_scorer.record_success("jp-fast", 12);
    for _ in 0..3 {
        h.runtime.adaptive_scorer.record_failure("hk-dead");
    }
    let fo = client
        .call(
            "health.evaluate_failover",
            json!({ "consecutive_failures": 3, "now_ms": now_ms(), "actor_kind": "human", "actor_id": "owner" }),
        )
        .await;
    assert_eq!(fo.code, ResponseCode::Ok, "{fo:?}");
    assert_eq!(fo.facts["switched"], json!(true));
    assert_eq!(fo.facts["selected_outbound"], json!("jp-fast"));
    assert!(fo.facts["selected_ewma_ms"].as_u64().unwrap() >= 1);

    // 5. Real-time l1.observability validation (tunnels, connections, pipes, dns, failover, security).
    let obs = l1_observability(&link).await;
    assert_eq!(obs.code, ResponseCode::Ok, "{obs:?}");
    assert_eq!(obs.facts["tunnels"]["active_count"], json!(3));
    assert_eq!(
        obs.facts["tunnels"]["by_qos_class"]["realtime_av"]["tunnel_count"],
        json!(1)
    );
    assert_eq!(
        obs.facts["tunnels"]["by_qos_class"]["database_long_lived"]["tunnel_count"],
        json!(1)
    );
    assert_eq!(
        obs.facts["tunnels"]["by_qos_class"]["control_tunnel"]["tunnel_count"],
        json!(1)
    );
    assert_eq!(
        obs.facts["tunnels"]["by_reuse_key"]["sen-db-prod"]["reused"],
        json!(true)
    );
    assert!(obs.facts["tunnels"]["total_bytes_tx"].as_u64().unwrap() > 0);
    assert!(obs.facts["tunnels"]["total_bytes_rx"].as_u64().unwrap() > 0);
    assert!(
        obs.facts["connections"]["total_upload_bytes"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert!(
        obs.facts["connections"]["total_download_bytes"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert!(obs.facts["connections"]["up_bps"].is_u64());
    assert!(obs.facts["connections"]["down_bps"].is_u64());
    assert!(obs.facts["pipes"]["sync_topics"].as_u64().unwrap() >= 1);
    assert_eq!(obs.facts["pipes"]["stream_active"], json!(1));
    assert!(obs.facts["dns"]["cache_hits"].as_u64().unwrap() >= 1);
    assert!(obs.facts["dns"]["poison_blocked"].as_u64().unwrap() >= 1);
    assert_eq!(obs.facts["failover"]["active_node"], json!("jp-fast"));
    assert!(obs.facts["failover"]["failover_count"].as_u64().unwrap() >= 1);
    assert_eq!(obs.facts["failover"]["strict_hold"], json!(false));
    let obs_raw = serde_json::to_string(&obs).unwrap();
    assert!(!obs_raw.contains("emo-e2ee-circle-secret-payload-xyz"));
    assert!(!obs_raw.contains("dl_secret_83a"));
    assert_eq!(
        client
            .call("l1.observability", json!({ "bogus_key": 1 }))
            .await
            .code,
        ResponseCode::InvalidArgument
    );
    assert_eq!(
        client
            .call("l1.observability", json!({ "trust": "untrusted_external" }))
            .await
            .code,
        ResponseCode::Unauthorized
    );

    // 6a. Sysproxy enable -> graceful daemon.stop rollback (isolated driver, zero host mutation).
    let en = client
        .call(
            "sysproxy.apply",
            json!({ "enable": true, "actor_kind": "human", "actor_id": "owner" }),
        )
        .await;
    assert_eq!(en.code, ResponseCode::Ok, "{en:?}");
    assert_eq!(en.facts["snapshot_exists"], json!(true));
    let mutated_snap = driver.current_snapshot();
    assert_ne!(mutated_snap, pre_snap);
    let snap_path = h.runtime.sysproxy_snapshot_path();
    let crash_snap_bytes = fs::read(&snap_path).unwrap();

    let stop = client
        .call(
            "daemon.stop",
            json!({ "actor_kind": "human", "actor_id": "owner" }),
        )
        .await;
    assert_eq!(stop.code, ResponseCode::Ok, "{stop:?}");
    assert_eq!(stop.facts["stopping"], json!(true));
    assert_eq!(stop.facts["sysproxy_restored"], json!(true));
    assert_eq!(stop.facts["snapshot_present"], json!(false));
    h.shutdown().await;
    assert_eq!(driver.current_snapshot(), pre_snap);
    assert!(!snap_path.exists());

    // 6b. Simulate unclean SIGKILL crash (leftover 0600 snapshot + mutated proxy) -> restart auto-recovers.
    driver.simulate_external_tamper(mutated_snap.clone());
    assert_eq!(driver.current_snapshot(), mutated_snap);
    flx_core::config::persistence::write_atomic_file_no_backup(&snap_path, &crash_snap_bytes)
        .unwrap();
    assert!(snap_path.exists());

    let (h2, client2, link2) = spawn_isolated_daemon(&dir, Arc::clone(&driver)).await;
    assert!(h2.runtime.sysproxy_startup_recovered());
    assert_eq!(driver.current_snapshot(), pre_snap);
    assert!(!snap_path.exists());
    let obs2 = l1_observability(&link2).await;
    assert_eq!(obs2.code, ResponseCode::Ok);
    assert_eq!(obs2.facts["sysproxy"]["startup_recovered"], json!(true));
    assert_eq!(obs2.facts["sysproxy"]["snapshot_present"], json!(false));
    let audit2 = client2.call("audit.list", json!({})).await;
    assert!(
        audit2.facts["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["stage"] == "sysproxy_crash_recovered")
    );

    socks_hop.task.abort();
    http_hop.task.abort();
    echo_task.abort();
    h2.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
