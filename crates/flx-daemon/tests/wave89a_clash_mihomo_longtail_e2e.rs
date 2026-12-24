//! Wave 89A zero-mock isolated-port E2E suite for long-tail Clash / Mihomo compatibility:
//! 1. `proxy-providers` & `rule-providers`: real HTTP `200 OK` -> `ETag`/`If-None-Match` `304 Not
//!    Modified` (zero re-parse) -> ETag change atomic hot-reload -> HTTP 500/malformed fail-closed
//!    retention with zero URL/token leakage & dirty-node fault-tolerant `ImportWarning`s.
//! 2. `dialer-proxy` chained multi-hop: parsed Clash YAML -> outermost-first `via_hops` -> real
//!    `flx-daemon` tunnel -> real 2-hop SOCKS5 + HTTP CONNECT forwarding -> echo, plus loop / >4-hop
//!    / missing-upstream fail-closed interception.
//! 3. `proxy-groups`: real `TcpLatencyProber` non-0ms probes driving `url-test` (`tolerance`
//!    hysteresis), `fallback` (live failover on real listener shutdown), and `load-balance`
//!    (`round-robin` + `consistent-hashing` skipping dead listeners).

#[path = "support/wave89a_fixtures.rs"]
mod fixtures;
#[path = "support/wave89a_helpers.rs"]
mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use fixtures::{
    BAD_DIALER_CONFIGS, PROXY_PROVIDER_V1, PROXY_PROVIDER_V2, RULES_PROVIDER_V1, RULES_PROVIDER_V2,
    SECRET_QUERY_TOKEN, multihop_clash_yaml, probe_groups_clash_yaml, provider_clash_yaml,
};
use flx_core::config::clash::parse_clash_yaml_report;
use flx_core::config::clash_groups::{
    ClashGroupEvaluator, NodeProbeHealth, build_probe_health_map,
};
use flx_core::config::clash_providers::resolve_dialer_via_hops;
use flx_core::routing::{RouteQuery, RoutingEngine};
use flx_core::subscription::provider_cache::{
    ProviderHttpFetchConfig, ProviderRefreshCache, ProviderRefreshOptions, ProviderRefreshStatus,
};
use flx_core::{
    ImportWarningCode, OutboundProtocol, RoutingMode, TcpLatencyProber, TcpLatencyProberConfig,
};
use flx_daemon::link_core::{TunnelOpenParams, close_tunnel, open_tunnel_with};
use flx_i18n::ResponseCode;
use support::{
    spawn_daemon, spawn_etag_provider_server, spawn_real_echo_server, spawn_real_http_connect_hop,
    spawn_real_socks5_hop, unique_tmp_dir,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[tokio::test]
async fn wave89a_providers_etag_304_hotreload_and_fault_tolerant_import_e2e() {
    let srv = spawn_etag_provider_server().await;
    let dir = unique_tmp_dir("providers-e2e");

    srv.set_route("/proxies.yaml", "\"pp-v1\"", PROXY_PROVIDER_V1.as_bytes());
    srv.set_route("/rules.yaml", "\"rp-v1\"", RULES_PROVIDER_V1.as_bytes());
    let report = parse_clash_yaml_report(&provider_clash_yaml(srv.addr)).expect("YAML parses");
    assert_eq!(report.proxy_providers.len(), 1);
    assert_eq!(report.rule_providers.len(), 1);
    let (pp, rp) = (&report.proxy_providers[0], &report.rule_providers[0]);

    let opts = ProviderRefreshOptions {
        http: ProviderHttpFetchConfig::default().with_loopback_allowed_for_test(),
        cache_dir: Some(dir.clone()),
        ..Default::default()
    };
    let mut cache = ProviderRefreshCache::new();
    let t0 = Instant::now();

    // 1. First fetch: real HTTP 200 OK; dirty nodes skipped with sanitized ImportWarnings.
    let p1 = cache.refresh_proxy_provider_at(pp, &opts, false, t0).await;
    assert_eq!(p1.status, ProviderRefreshStatus::Updated);
    assert_eq!((p1.revision, p1.parse_count, p1.item_count), (1, 1, 1));
    assert_eq!(p1.etag.as_deref(), Some("\"pp-v1\""));
    let warn_codes: Vec<_> = p1.warnings.iter().map(|w| w.code).collect();
    for expected in [
        ImportWarningCode::InvalidPort,
        ImportWarningCode::SsrfHostRejected,
        ImportWarningCode::UnsupportedProtocol,
    ] {
        assert!(warn_codes.contains(&expected), "missing {expected:?}");
    }
    assert!(dir.join("providers/airport-main.yaml").exists());

    let r1 = cache
        .refresh_rule_provider_at(rp, "REJECT", &opts, false, t0)
        .await;
    assert_eq!(r1.status, ProviderRefreshStatus::Updated);
    assert_eq!((r1.revision, r1.item_count), (1, 1));
    assert_eq!(srv.hits_200.load(Ordering::Relaxed), 2);

    // 2. Within interval: FreshCached (zero extra HTTP hits).
    let p_fresh = cache
        .refresh_proxy_provider_at(pp, &opts, false, t0 + Duration::from_secs(20))
        .await;
    assert_eq!(p_fresh.status, ProviderRefreshStatus::FreshCached);
    assert_eq!(srv.hits_200.load(Ordering::Relaxed), 2);

    // 3. Interval elapsed, unchanged ETag -> real If-None-Match -> 304 Not Modified (0 re-parse).
    let t1 = t0 + Duration::from_secs(61);
    let p304 = cache.refresh_proxy_provider_at(pp, &opts, false, t1).await;
    let r304 = cache
        .refresh_rule_provider_at(rp, "REJECT", &opts, false, t1)
        .await;
    assert_eq!(p304.status, ProviderRefreshStatus::NotModified);
    assert_eq!(
        (p304.revision, p304.parse_count, p304.not_modified_hits),
        (1, 1, 1)
    );
    assert_eq!(r304.status, ProviderRefreshStatus::NotModified);
    assert_eq!((r304.parse_count, r304.not_modified_hits), (1, 1));
    assert_eq!(srv.hits_304.load(Ordering::Relaxed), 2);
    let seen_inm = srv.seen_if_none_match.lock().unwrap().clone();
    assert!(seen_inm.contains(&"\"pp-v1\"".to_string()));
    assert!(seen_inm.contains(&"\"rp-v1\"".to_string()));

    // 4. Server bumps ETag to v2 -> atomic hot-reload into new nodes & live RoutingEngine rules.
    srv.set_route("/proxies.yaml", "\"pp-v2\"", PROXY_PROVIDER_V2.as_bytes());
    srv.set_route("/rules.yaml", "\"rp-v2\"", RULES_PROVIDER_V2.as_bytes());
    let t2 = t1 + Duration::from_secs(61);
    let p2 = cache.refresh_proxy_provider_at(pp, &opts, false, t2).await;
    let r2 = cache
        .refresh_rule_provider_at(rp, "REJECT", &opts, false, t2)
        .await;
    assert_eq!(p2.status, ProviderRefreshStatus::Updated);
    assert_eq!((p2.revision, p2.parse_count, p2.item_count), (2, 2, 2));
    assert_eq!(p2.etag.as_deref(), Some("\"pp-v2\""));
    assert_eq!(r2.status, ProviderRefreshStatus::Updated);
    assert_eq!((r2.revision, r2.item_count), (2, 2));

    let mut group_eval = ClashGroupEvaluator::from_surge_groups(&report.proxy_groups);
    group_eval.sync_provider_cache(&cache);
    let health = BTreeMap::from([
        ("base-jp".into(), NodeProbeHealth::reachable(90).unwrap()),
        ("prov-hk-v1".into(), NodeProbeHealth::reachable(60).unwrap()),
        ("prov-tw-v2".into(), NodeProbeHealth::reachable(18).unwrap()),
    ]);
    assert_eq!(
        group_eval
            .evaluate("AUTO", &health, "app.example")
            .unwrap()
            .selected_outbound,
        "prov-tw-v2"
    );

    let engine = RoutingEngine::compile(
        &cache.expand_clash_rules_with_providers(&report.rules),
        "base-jp",
    );
    assert_eq!(
        engine
            .resolve(
                RoutingMode::Rule,
                "base-jp",
                &RouteQuery::new(Some("track.ad-v2.test".into()), None)
            )
            .outbound,
        "reject"
    );

    // 5. Upstream HTTP 500 + malformed HTML 200 -> fail-closed retains v2 & leaks zero secrets.
    srv.set_error_route("/proxies.yaml", "500 Internal Server Error", b"boom");
    srv.set_route(
        "/rules.yaml",
        "\"rp-bad\"",
        b"<html><body>502 Bad Gateway</body></html>",
    );
    let t3 = t2 + Duration::from_secs(61);
    let p_deg = cache.refresh_proxy_provider_at(pp, &opts, false, t3).await;
    let r_deg = cache
        .refresh_rule_provider_at(rp, "REJECT", &opts, false, t3)
        .await;
    assert_eq!(p_deg.status, ProviderRefreshStatus::DegradedRetained);
    assert_eq!((p_deg.revision, p_deg.item_count), (2, 2));
    assert_eq!(p_deg.etag.as_deref(), Some("\"pp-v2\""));
    assert_eq!(r_deg.status, ProviderRefreshStatus::DegradedRetained);
    assert_eq!((r_deg.revision, r_deg.item_count), (2, 2));
    assert_eq!(r_deg.etag.as_deref(), Some("\"rp-v2\""));
    assert_eq!(srv.hits_err.load(Ordering::Relaxed), 1);

    let serialized = [
        serde_json::to_string(&p1).unwrap(),
        serde_json::to_string(&p_deg).unwrap(),
        serde_json::to_string(&r_deg).unwrap(),
        serde_json::to_string(&cache.proxy_snapshot("airport-main").unwrap()).unwrap(),
    ]
    .join("\n");
    for forbidden in [
        SECRET_QUERY_TOKEN,
        "W89A_NODE_SECRET",
        "SECRET_BAD_PORT",
        "SECRET_SSRF",
        "SECRET_TW_V2",
        "169.254.169.254",
    ] {
        assert!(
            !serialized.contains(forbidden),
            "forbidden secret `{forbidden}` leaked"
        );
    }
    srv.task.abort();
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave89a_dialer_proxy_multihop_real_forwarding_and_loop_intercept_e2e() {
    let (echo_addr, echo_hits, echo_task) = spawn_real_echo_server().await;
    let hop1 = spawn_real_socks5_hop(IpAddr::V4(Ipv4Addr::LOCALHOST)).await;
    let hop2 = spawn_real_http_connect_hop(IpAddr::V6(Ipv6Addr::LOCALHOST)).await;
    let (h, link, dir) = spawn_daemon("dialer-multihop").await;
    h.runtime.tunnels.set_allow_loopback_for_test(true);
    h.runtime.tunnels.set_allow_loopback_hops_for_test(true);

    // 1. Parse Clash YAML 2-hop dialer-proxy chain and resolve outermost-first via_hops.
    let chain_yaml = multihop_clash_yaml(hop1.addr.port(), hop2.addr.port(), echo_addr.port());
    let rep = parse_clash_yaml_report(&chain_yaml).expect("valid 2-hop dialer chain");
    let via_hops = resolve_dialer_via_hops("exit-app", &rep.nodes).unwrap();
    assert_eq!(
        via_hops,
        vec![
            format!("socks5://localhost:{}", hop1.addr.port()),
            format!("http://[::1]:{}", hop2.addr.port()),
        ]
    );

    // 2. Open real flx-daemon tunnel through hop1 (SOCKS5) -> hop2 (HTTP CONNECT) -> echo.
    let opened = open_tunnel_with(
        &link,
        &TunnelOpenParams {
            target_host: "127.0.0.1".into(),
            target_port: echo_addr.port(),
            via: Some("direct".into()),
            ttl_secs: Some(300),
            owner_app: Some("wave89a".into()),
            via_hops,
            ..Default::default()
        },
    )
    .await;
    assert_eq!(opened.code, ResponseCode::Ok, "{opened:?}");
    let tun_id = opened.facts["tunnel_id"].as_str().unwrap().to_string();
    let listen = opened.facts["listen_addr"].as_str().unwrap().to_string();

    let payload: Vec<u8> = (0..4096usize).map(|i| ((i * 31) & 0xFF) as u8).collect();
    let mut s = TcpStream::connect(&listen).await.unwrap();
    s.write_all(&payload).await.unwrap();
    let mut got = vec![0u8; payload.len()];
    s.read_exact(&mut got).await.unwrap();
    assert_eq!(got, payload);
    drop(s);

    assert_eq!(hop1.hits.load(Ordering::Relaxed), 1);
    assert_eq!(hop2.hits.load(Ordering::Relaxed), 1);
    assert_eq!(echo_hits.load(Ordering::Relaxed), 1);
    assert_eq!(
        hop1.forwarded_targets.lock().unwrap().as_slice(),
        &[hop2.addr.to_string()]
    );
    assert_eq!(
        hop2.forwarded_targets.lock().unwrap().as_slice(),
        &[echo_addr.to_string()]
    );

    // 3. Negative controls: self-loop, 2-cycle, indirect group cycle, missing upstream, >4 hops.
    for bad_yaml in BAD_DIALER_CONFIGS {
        assert!(
            parse_clash_yaml_report(bad_yaml).is_err(),
            "unsafe dialer-proxy config must be intercepted"
        );
    }

    let _ = close_tunnel(&link, &tun_id).await;
    hop1.task.abort();
    hop2.task.abort();
    echo_task.abort();
    h.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave89a_proxy_groups_url_test_fallback_and_load_balance_real_probes_e2e() {
    let l1 = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let l2 = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let l3 = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let yaml = probe_groups_clash_yaml(
        l1.local_addr().unwrap().port(),
        l2.local_addr().unwrap().port(),
        l3.local_addr().unwrap().port(),
    );
    let rep = parse_clash_yaml_report(&yaml).unwrap();
    assert_eq!(rep.nodes[0].protocol, OutboundProtocol::Trojan);

    let prober =
        TcpLatencyProber::new(TcpLatencyProberConfig::default().with_loopback_allowed_for_test());
    let probe1 = prober.probe_nodes(&rep.nodes).await;
    for r in &probe1 {
        assert!(r.latency.millis().unwrap() >= 1, "must never report 0 ms");
    }
    let mut health = build_probe_health_map(&probe1);
    let mut eval = ClashGroupEvaluator::from_surge_groups(&rep.proxy_groups);
    assert_eq!(
        eval.evaluate("FB", &health, "app.test")
            .unwrap()
            .selected_outbound,
        "node-a"
    );

    // url-test tolerance hysteresis (50ms): stays within tolerance, switches when exceeded.
    assert!(NodeProbeHealth::reachable(0).is_none());
    health.insert("node-a".into(), NodeProbeHealth::reachable(40).unwrap());
    health.insert("node-b".into(), NodeProbeHealth::reachable(85).unwrap());
    health.insert("node-c".into(), NodeProbeHealth::reachable(120).unwrap());
    assert_eq!(
        eval.evaluate("AUTO", &health, "app.test")
            .unwrap()
            .selected_outbound,
        "node-a"
    );
    health.insert("node-a".into(), NodeProbeHealth::reachable(75).unwrap());
    health.insert("node-b".into(), NodeProbeHealth::reachable(35).unwrap());
    let ut_hold = eval.evaluate("AUTO", &health, "app.test").unwrap();
    assert_eq!(ut_hold.selected_outbound, "node-a");
    assert!(ut_hold.kept_incumbent_by_tolerance);
    health.insert("node-b".into(), NodeProbeHealth::reachable(15).unwrap());
    let ut_sw = eval.evaluate("AUTO", &health, "app.test").unwrap();
    assert_eq!(ut_sw.selected_outbound, "node-b");
    assert!(!ut_sw.kept_incumbent_by_tolerance);

    // Drop real listener l1 -> real re-probe marks node-a unhealthy -> fallback & LB skip it.
    drop(l1);
    let h_after = build_probe_health_map(&prober.probe_nodes(&rep.nodes).await);
    assert!(!h_after["node-a"].healthy && h_after["node-b"].healthy && h_after["node-c"].healthy);

    let fb = eval.evaluate("FB", &h_after, "app.test").unwrap();
    assert_eq!(
        (fb.selected_outbound.as_str(), fb.unhealthy_skipped),
        ("node-b", 1)
    );

    let rr: Vec<String> = (0..4)
        .map(|_| {
            eval.evaluate("LB-RR", &h_after, "any.test")
                .unwrap()
                .selected_outbound
        })
        .collect();
    assert_eq!(rr, vec!["node-b", "node-c", "node-b", "node-c"]);

    let ch1 = eval
        .evaluate("LB-CH", &h_after, "api.openai.com")
        .unwrap()
        .selected_outbound;
    let ch2 = eval
        .evaluate("LB-CH", &h_after, "api.openai.com")
        .unwrap()
        .selected_outbound;
    assert_eq!(ch1, ch2);
    assert_ne!(ch1, "node-a");
    let mut ch_set = BTreeSet::new();
    for i in 0..24 {
        let pick = eval
            .evaluate("LB-CH", &h_after, &format!("host-{i}.example.org"))
            .unwrap()
            .selected_outbound;
        assert_ne!(pick, "node-a");
        ch_set.insert(pick);
    }
    assert_eq!(ch_set.len(), 2);

    drop(l2);
    drop(l3);
}
