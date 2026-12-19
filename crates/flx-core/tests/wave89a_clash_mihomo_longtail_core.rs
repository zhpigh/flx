//! Wave 89A core integration tests for long-tail Clash / Mihomo compatibility:
//! - A1: `proxy-providers` & `rule-providers` parsing, `ProviderRefreshCache` (`ETag`/`304`,
//!   interval expiry, `type: file`, fail-closed retention & zero URL/token leakage)
//! - A2: `dialer-proxy` acyclic chain validation (`MAX_HOPS=4`, missing upstream, loops),
//!   `ClashGroupEvaluator` (`url-test` non-0ms + `tolerance`, `fallback`, `load-balance` RR & CH).

use std::collections::BTreeMap;
use std::fs;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use flx_core::config::clash::parse_clash_yaml_report;
use flx_core::config::clash_groups::{
    ClashGroupEvaluator, ClashGroupStrategy, ClashLoadBalanceStrategy, NodeProbeHealth,
};
use flx_core::config::clash_providers::{
    ClashProxyProvider, ClashRuleProvider, MAX_DIALER_CHAIN_HOPS, ProviderSourceType,
    RuleProviderBehavior, resolve_dialer_via_hops, validate_dialer_proxy_chains_strict,
};
use flx_core::routing::{RouteQuery, RoutingEngine};
use flx_core::subscription::provider_cache::{
    ProviderFetchError, ProviderHttpResponse, ProviderRefreshCache, ProviderRefreshOptions,
    ProviderRefreshStatus,
};
use flx_core::{ImportWarningCode, RoutingMode};

fn make_temp_dir(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("flx-w89a-{tag}-{}-{nanos}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn wave89a_dialer_proxy_max_hops_4_missing_upstream_and_dial_order() {
    assert_eq!(MAX_DIALER_CHAIN_HOPS, 4);

    // Exactly 4 hops (n0 -> n1 -> n2 -> n3 -> n4) MUST succeed & produce outermost-first dial order.
    let four_hops = r#"
proxies:
  - { name: "h4", type: socks5, server: 198.51.100.4, port: 1080 }
  - { name: "h3", type: http, server: 198.51.100.3, port: 8080, dialer-proxy: "h4" }
  - { name: "h2", type: socks5, server: "2001:db8::2", port: 1082, dialer-proxy: "h3" }
  - { name: "h1", type: http, server: 198.51.100.1, port: 8081, dialer-proxy: "h2" }
  - { name: "exit", type: vless, server: 198.51.100.9, port: 443, uuid: 11111111-2222-3333-4444-555555555555, dialer-proxy: "h1" }
"#;
    let rep = parse_clash_yaml_report(four_hops).expect("4-hop chain must be valid");
    let chain = rep
        .dialer_chains
        .iter()
        .find(|c| c.node_name == "exit")
        .unwrap();
    assert_eq!(chain.hops, vec!["h1", "h2", "h3", "h4"]);
    assert_eq!(chain.dial_order_hops(), vec!["h4", "h3", "h2", "h1"]);
    let via_hops = resolve_dialer_via_hops("exit", &rep.nodes).unwrap();
    assert_eq!(
        via_hops,
        vec![
            "socks5://198.51.100.4:1080",
            "http://198.51.100.3:8080",
            "socks5://[2001:db8::2]:1082",
            "http://198.51.100.1:8081",
        ]
    );

    // 5 hops (> MAX_HOPS=4) MUST fail closed.
    let five_hops = r#"
proxies:
  - { name: "h5", type: socks5, server: 198.51.100.5, port: 1080 }
  - { name: "h4", type: socks5, server: 198.51.100.4, port: 1080, dialer-proxy: "h5" }
  - { name: "h3", type: socks5, server: 198.51.100.3, port: 1080, dialer-proxy: "h4" }
  - { name: "h2", type: socks5, server: 198.51.100.2, port: 1080, dialer-proxy: "h3" }
  - { name: "h1", type: socks5, server: 198.51.100.1, port: 1080, dialer-proxy: "h2" }
  - { name: "exit", type: vless, server: 198.51.100.9, port: 443, uuid: u1, dialer-proxy: "h1" }
"#;
    let err_5 = parse_clash_yaml_report(five_hops).unwrap_err();
    assert!(err_5.to_string().contains("exceeds max hops (4)"));

    // Missing upstream with no proxy-providers MUST fail closed.
    let missing_upstream = r#"
proxies:
  - { name: "exit", type: vless, server: 198.51.100.9, port: 443, uuid: u1, dialer-proxy: "nonexistent-relay" }
"#;
    let err_missing = parse_clash_yaml_report(missing_upstream).unwrap_err();
    assert!(err_missing.to_string().contains("upstream not found"));

    // Missing upstream WITH proxy-providers emits sanitized DialerProxyInvalid warning,
    // and strict post-merge validation fails closed if still unresolved.
    let deferred_yaml = r#"
proxies:
  - { name: "exit", type: vless, server: 198.51.100.9, port: 443, uuid: u1, dialer-proxy: "provider-relay" }
proxy-providers:
  sub:
    type: http
    url: "https://sub.example.com/list?token=SECRET_TOKEN_NEVER_LEAK"
    interval: 600
"#;
    let deferred = parse_clash_yaml_report(deferred_yaml).expect("deferred upstream warns");
    assert!(
        deferred
            .import_warnings
            .iter()
            .any(|w| w.code == ImportWarningCode::DialerProxyInvalid)
    );
    let ser = serde_json::to_string(&deferred).unwrap();
    assert!(!ser.contains("SECRET_TOKEN_NEVER_LEAK"));
    assert!(validate_dialer_proxy_chains_strict(&deferred.nodes, &deferred.proxy_groups).is_err());
}

#[test]
fn wave89a_clash_group_evaluator_url_test_tolerance_fallback_and_lb() {
    // Strictly rejects fake 0 ms latency.
    assert!(NodeProbeHealth::reachable(0).is_none());
    let h10 = NodeProbeHealth::reachable(10).unwrap();
    assert_eq!(h10.rtt_ms(), Some(10));

    let yaml = r#"
proxies:
  - { name: "hk-1", type: vless, server: 198.51.100.1, port: 443, uuid: u1 }
  - { name: "jp-1", type: trojan, server: 198.51.100.2, port: 443, password: p1 }
  - { name: "sg-1", type: trojan, server: 198.51.100.3, port: 443, password: p2 }
proxy-groups:
  - name: "AUTO"
    type: url-test
    url: https://www.gstatic.com/generate_204
    interval: 120
    tolerance: 50
    proxies: [hk-1, jp-1, sg-1]
  - name: "FB"
    type: fallback
    interval: 120
    proxies: [hk-1, jp-1, sg-1]
  - name: "LB-RR"
    type: load-balance
    strategy: round-robin
    proxies: [hk-1, jp-1, sg-1]
  - name: "LB-CH"
    type: load-balance
    strategy: consistent-hashing
    proxies: [hk-1, jp-1, sg-1]
"#;
    let rep = parse_clash_yaml_report(yaml).unwrap();
    let mut eval = ClashGroupEvaluator::from_surge_groups(&rep.proxy_groups);
    assert_eq!(eval.get("AUTO").unwrap().tolerance_ms, 50);
    assert_eq!(
        eval.get("LB-RR").unwrap().lb_strategy,
        ClashLoadBalanceStrategy::RoundRobin
    );
    assert_eq!(
        eval.get("LB-CH").unwrap().lb_strategy,
        ClashLoadBalanceStrategy::ConsistentHashing
    );

    // 1. url-test picks fastest (jp-1 = 40ms) on first eval.
    let mut health = BTreeMap::from([
        ("hk-1".into(), NodeProbeHealth::reachable(80).unwrap()),
        ("jp-1".into(), NodeProbeHealth::reachable(40).unwrap()),
        ("sg-1".into(), NodeProbeHealth::reachable(110).unwrap()),
    ]);
    let d1 = eval.evaluate("AUTO", &health, "api.example.com").unwrap();
    assert_eq!(d1.strategy, ClashGroupStrategy::UrlTest);
    assert_eq!(d1.selected_outbound, "jp-1");
    assert_eq!(d1.selected_rtt_ms, Some(40));
    assert!(!d1.kept_incumbent_by_tolerance);

    // Within tolerance (hk-1 = 25ms, jp-1 = 60ms => 60 <= 25 + 50): MUST keep jp-1!
    health.insert("hk-1".into(), NodeProbeHealth::reachable(25).unwrap());
    health.insert("jp-1".into(), NodeProbeHealth::reachable(60).unwrap());
    let d2 = eval.evaluate("AUTO", &health, "api.example.com").unwrap();
    assert_eq!(d2.selected_outbound, "jp-1");
    assert!(d2.kept_incumbent_by_tolerance);

    // Exceeds tolerance (hk-1 = 20ms, jp-1 = 90ms => 90 > 20 + 50): MUST switch to hk-1!
    health.insert("hk-1".into(), NodeProbeHealth::reachable(20).unwrap());
    health.insert("jp-1".into(), NodeProbeHealth::reachable(90).unwrap());
    let d3 = eval.evaluate("AUTO", &health, "api.example.com").unwrap();
    assert_eq!(d3.selected_outbound, "hk-1");
    assert!(!d3.kept_incumbent_by_tolerance);

    // 2. fallback: picks hk-1 when healthy; switches to jp-1 when hk-1 dies; returns on recovery.
    let fb1 = eval.evaluate("FB", &health, "docs.rs").unwrap();
    assert_eq!(fb1.selected_outbound, "hk-1");
    health.insert("hk-1".into(), NodeProbeHealth::unhealthy());
    let fb2 = eval.evaluate("FB", &health, "docs.rs").unwrap();
    assert_eq!(fb2.selected_outbound, "jp-1");
    assert_eq!(fb2.unhealthy_skipped, 1);
    health.insert("hk-1".into(), NodeProbeHealth::reachable(35).unwrap());
    let fb3 = eval.evaluate("FB", &health, "docs.rs").unwrap();
    assert_eq!(fb3.selected_outbound, "hk-1");

    // 3. load-balance round-robin skips unhealthy jp-1 and rotates [hk-1, sg-1].
    health.insert("jp-1".into(), NodeProbeHealth::unhealthy());
    let rr: Vec<String> = (0..4)
        .map(|_| {
            eval.evaluate("LB-RR", &health, "any.test")
                .unwrap()
                .selected_outbound
        })
        .collect();
    assert_eq!(rr, vec!["hk-1", "sg-1", "hk-1", "sg-1"]);

    // 4. load-balance consistent-hashing is deterministic per host and never picks unhealthy jp-1.
    let host_a_1 = eval
        .evaluate("LB-CH", &health, "alpha.example.com")
        .unwrap()
        .selected_outbound;
    let host_a_2 = eval
        .evaluate("LB-CH", &health, "ALPHA.EXAMPLE.COM.")
        .unwrap()
        .selected_outbound;
    assert_eq!(host_a_1, host_a_2);
    assert_ne!(host_a_1, "jp-1");
    let mut distinct = std::collections::BTreeSet::new();
    for i in 0..32 {
        let pick = eval
            .evaluate("LB-CH", &health, &format!("svc-{i}.example.net"))
            .unwrap()
            .selected_outbound;
        assert_ne!(pick, "jp-1");
        distinct.insert(pick);
    }
    assert_eq!(distinct.len(), 2);
}

#[tokio::test]
async fn wave89a_provider_cache_etag_304_file_hotreload_and_redaction() {
    let dir = make_temp_dir("file-prov");
    let rules_dir = dir.join("rules");
    fs::create_dir_all(&rules_dir).unwrap();
    let rule_file = rules_dir.join("ads.yaml");
    fs::write(&rule_file, "payload:\n  - '+.ad1.test'\n").unwrap();

    let rp = ClashRuleProvider {
        name: "ads".into(),
        source_type: ProviderSourceType::File,
        behavior: RuleProviderBehavior::Domain,
        url: None,
        path: Some("rules/ads.yaml".into()),
        interval_secs: 60,
    };
    let opts = ProviderRefreshOptions {
        cache_dir: Some(dir.clone()),
        ..Default::default()
    };
    let mut cache = ProviderRefreshCache::new();
    let t0 = Instant::now();

    // 1. Initial load from file -> Updated (rev=1, parse_count=1).
    let r1 = cache
        .refresh_rule_provider_at(&rp, "REJECT", &opts, false, t0)
        .await;
    assert_eq!(r1.status, ProviderRefreshStatus::Updated);
    assert_eq!(r1.revision, 1);
    assert_eq!(r1.parse_count, 1);
    assert_eq!(r1.item_count, 1);

    // 2. Before interval elapses -> FreshCached.
    let r2 = cache
        .refresh_rule_provider_at(&rp, "REJECT", &opts, false, t0 + Duration::from_secs(30))
        .await;
    assert_eq!(r2.status, ProviderRefreshStatus::FreshCached);
    assert_eq!(r2.parse_count, 1);

    // 3. Interval elapsed, file unchanged -> NotModified (zero re-parse!).
    let r3 = cache
        .refresh_rule_provider_at(&rp, "REJECT", &opts, false, t0 + Duration::from_secs(61))
        .await;
    assert_eq!(r3.status, ProviderRefreshStatus::NotModified);
    assert_eq!(r3.parse_count, 1);
    assert_eq!(r3.not_modified_hits, 1);

    // 4. File updated + interval elapsed -> atomic hot-reload (rev=2, parse_count=2).
    fs::write(&rule_file, "payload:\n  - '+.ad1.test'\n  - '+.ad2.test'\n").unwrap();
    let r4 = cache
        .refresh_rule_provider_at(&rp, "REJECT", &opts, false, t0 + Duration::from_secs(122))
        .await;
    assert_eq!(r4.status, ProviderRefreshStatus::Updated);
    assert_eq!(r4.revision, 2);
    assert_eq!(r4.parse_count, 2);
    assert_eq!(r4.item_count, 2);

    // Verify RULE-SET expansion into RoutingEngine immediately matches ad2.test!
    let parsed_cfg = parse_clash_yaml_report(
        "proxies:\n  - { name: 'p1', type: vless, server: 198.51.100.1, port: 443, uuid: u1 }\nrules:\n  - RULE-SET,ads,REJECT\n  - MATCH,p1\n",
    )
    .unwrap();
    let compiled = RoutingEngine::compile(
        &cache.expand_clash_rules_with_providers(&parsed_cfg.rules),
        "p1",
    );
    assert_eq!(
        compiled
            .resolve(
                RoutingMode::Rule,
                "p1",
                &RouteQuery::new(Some("cdn.ad2.test".into()), None)
            )
            .outbound,
        "reject"
    );

    // 5. Proxy provider fail-closed retention & zero URL/token leakage on HTTP 500 + HTML garbage.
    let secret_token = "W89A_SECRET_SUB_TOKEN_DO_NOT_LEAK";
    let pp = ClashProxyProvider {
        name: "airport-secret".into(),
        source_type: ProviderSourceType::Http,
        url: Some(format!(
            "http://198.51.100.99/sub.yaml?token={secret_token}"
        )),
        path: None,
        interval_secs: 60,
        health_check_url: None,
        health_check_interval_secs: None,
    };
    let ok_yaml = b"proxies:\n  - { name: 'prov-hk', type: vless, server: 198.51.100.50, port: 443, uuid: 11111111-1111-1111-1111-111111111111 }\n";
    let p1 = cache.apply_proxy_http_response(
        &pp,
        Ok(ProviderHttpResponse {
            status_code: 200,
            etag: Some("\"etag-v1\"".into()),
            last_modified: None,
            body: ok_yaml.to_vec(),
        }),
        &opts,
        t0,
    );
    assert_eq!(p1.status, ProviderRefreshStatus::Updated);
    assert_eq!(p1.item_count, 1);

    let p_err = cache.apply_proxy_http_response(
        &pp,
        Err(ProviderFetchError::UnexpectedStatus(503)),
        &opts,
        t0 + Duration::from_secs(70),
    );
    assert_eq!(p_err.status, ProviderRefreshStatus::DegradedRetained);
    assert_eq!(p_err.revision, 1);
    assert_eq!(p_err.item_count, 1);
    assert_eq!(
        p_err.warnings[0].code,
        ImportWarningCode::ProviderRefreshFailed
    );
    let ser = serde_json::to_string(&p_err).unwrap();
    assert!(!ser.contains(secret_token));
    assert!(!ser.contains("198.51.100.99"));

    // SSRF guard blocks loopback & metadata by default when allow_loopback_for_test == false.
    let ssrf_pp = ClashProxyProvider {
        name: "ssrf-meta".into(),
        source_type: ProviderSourceType::Http,
        url: Some("http://169.254.169.254/latest/meta-data/".into()),
        path: None,
        interval_secs: 60,
        health_check_url: None,
        health_check_interval_secs: None,
    };
    let p_ssrf = cache
        .refresh_proxy_provider_at(&ssrf_pp, &opts, true, t0)
        .await;
    assert_eq!(p_ssrf.status, ProviderRefreshStatus::Failed);
    assert!(
        !serde_json::to_string(&p_ssrf)
            .unwrap()
            .contains("169.254.169.254")
    );

    let _ = fs::remove_dir_all(&dir);
}
