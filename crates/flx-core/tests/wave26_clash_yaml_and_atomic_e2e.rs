//! Wave 26 zero-mock regression suite for Clash/Mihomo complex airport YAML parity:
//! `dialer-proxy` chains, `proxy-providers`, `rule-providers`, `proxy-groups` integrated with
//! `AdaptiveNodeScorer` / `AutoQuarantine`, and full `rules:` mapping (`GEOIP`, `GEOSITE`,
//! `IP-CIDR`/`IP-CIDR6`, `PROCESS-NAME`, `DOMAIN-KEYWORD`, `DST-PORT`, `MATCH`, `no-resolve`).

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use flx_core::config::clash::parse_clash_yaml_report;
use flx_core::config::clash_providers::{ProviderSourceType, RuleProviderBehavior};
use flx_core::config::import::import_with_report;
use flx_core::routing::{
    AdaptiveNodeScorer, AutoQuarantineConfig, GeoPackSnapshot, ProxyGroupRouter,
    ProxyGroupStrategy, RouteQuery, RoutingEngine,
};
use flx_core::{OutboundProtocol, RoutingMode};

const COMPLEX_AIRPORT_YAML: &str = r#"
proxies:
  - name: "hk-entry"
    type: vless
    server: 198.51.100.11
    port: 443
    uuid: 11111111-2222-3333-4444-555555555555
    servername: cdn.example.net
    reality-opts:
      public-key: pubkey_demo_001
      short-id: 1a2b3c4d
  - name: "jp-relay"
    type: hysteria2
    server: 198.51.100.12
    port: 8443
    password: secret-password-never-leak
    dialer-proxy: "hk-entry"
  - name: "us-exit"
    type: ss
    server: 198.51.100.13
    port: 8388
    cipher: 2022-blake3-aes-128-gcm
    password: ss2022-password-secret
    dialer-proxy: "jp-relay"
  - { name: "sg-fast", type: trojan, server: 198.51.100.14, port: 443, password: trojan-secret, sni: sg.example.net }

proxy-groups:
  - name: "PROXY"
    type: select
    proxies: [AUTO-FAST, FALLBACK-POOL, LB-POOL, us-exit, DIRECT]
  - name: "AUTO-FAST"
    type: url-test
    url: https://www.gstatic.com/generate_204
    interval: 300
    tolerance: 50
    proxies: [hk-entry, sg-fast, jp-relay]
    use: [airport-sub]
  - name: "FALLBACK-POOL"
    type: fallback
    interval: 180
    proxies: [hk-entry, sg-fast]
  - name: "LB-POOL"
    type: load-balance
    strategy: consistent-hashing
    proxies: [hk-entry, sg-fast, jp-relay]

proxy-providers:
  airport-sub:
    type: http
    url: https://sub.example.com/clash.yaml
    path: ./providers/airport-sub.yaml
    interval: 3600
    health-check:
      enable: true
      url: https://www.gstatic.com/generate_204
      interval: 600

rule-providers:
  reject-ads:
    type: http
    behavior: domain
    url: https://rules.example.com/ads.yaml
    path: ./rules/ads.yaml
    interval: 86400
  cn-cidr:
    type: file
    behavior: ipcidr
    path: rules/cn-cidr.yaml
    interval: 86400
  custom-classic:
    type: http
    behavior: classical
    url: https://rules.example.com/classic.yaml
    path: rules/classic.yaml
    interval: 43200

rules:
  - PROCESS-NAME,curl,DIRECT
  - DOMAIN-KEYWORD,openai,PROXY
  - DST-PORT,53,DIRECT
  - IP-CIDR,10.0.0.0/8,DIRECT,no-resolve
  - IP-CIDR6,fc00::/7,DIRECT,no-resolve
  - GEOSITE,CN,DIRECT
  - GEOIP,CN,DIRECT,no-resolve
  - MATCH,PROXY
"#;

#[test]
fn complex_airport_yaml_parses_all_sections_chains_groups_and_rules() {
    let report = import_with_report(COMPLEX_AIRPORT_YAML).expect("complex YAML must import");
    assert_eq!(report.format, "clash_yaml");
    assert_eq!(report.nodes.len(), 4);
    assert_eq!(report.proxy_groups.len(), 4);
    assert_eq!(report.proxy_providers.len(), 1);
    assert_eq!(report.rule_providers.len(), 3);
    assert_eq!(report.rules.len(), 8);

    let us_chain = report
        .dialer_chains
        .iter()
        .find(|c| c.node_name == "us-exit")
        .expect("us-exit chain");
    assert_eq!(us_chain.hops, vec!["jp-relay", "hk-entry"]);
    let us_node = report
        .nodes
        .iter()
        .find(|n| n.name == "us-exit")
        .expect("us-exit node");
    assert_eq!(us_node.protocol, OutboundProtocol::Shadowsocks2022);
    assert_eq!(
        us_node
            .transport_options
            .get("dialer_proxy")
            .map(String::as_str),
        Some("jp-relay")
    );

    let pp = &report.proxy_providers[0];
    assert_eq!(pp.name, "airport-sub");
    assert_eq!(pp.source_type, ProviderSourceType::Http);
    assert_eq!(pp.path.as_deref(), Some("providers/airport-sub.yaml"));
    assert_eq!(pp.health_check_interval_secs, Some(600));

    let rp_cidr = report
        .rule_providers
        .iter()
        .find(|r| r.name == "cn-cidr")
        .unwrap();
    assert_eq!(rp_cidr.source_type, ProviderSourceType::File);
    assert_eq!(rp_cidr.behavior, RuleProviderBehavior::IpCidr);

    let geoip_rule = report
        .rules
        .iter()
        .find(|r| r.rule_type == "GEOIP")
        .expect("GEOIP rule");
    assert!(geoip_rule.is_no_resolve());

    let route_rules: Vec<_> = report
        .rules
        .iter()
        .enumerate()
        .filter_map(|(i, r)| r.to_route_rule(format!("clash:{i}")))
        .collect();
    assert_eq!(route_rules.len(), 8);

    let engine = RoutingEngine::compile(&route_rules, "direct")
        .with_geo_pack(Arc::new(GeoPackSnapshot::builtin()));

    let q_proc =
        RouteQuery::new(Some("example.org".into()), None).with_app(Some("curl".into()), Vec::new());
    assert_eq!(
        engine.resolve(RoutingMode::Rule, "PROXY", &q_proc).outbound,
        "direct"
    );

    let q_kw = RouteQuery::new(Some("chat.openai.com".into()), None);
    assert_eq!(
        engine.resolve(RoutingMode::Rule, "PROXY", &q_kw).outbound,
        "PROXY"
    );

    let q_port =
        RouteQuery::new(Some("dns.example.org".into()), None).with_endpoint(Some(53), None);
    assert_eq!(
        engine.resolve(RoutingMode::Rule, "PROXY", &q_port).outbound,
        "direct"
    );

    let q_v4 = RouteQuery::new(None, Some(IpAddr::V4(Ipv4Addr::new(10, 20, 30, 40))));
    assert_eq!(
        engine.resolve(RoutingMode::Rule, "PROXY", &q_v4).outbound,
        "direct"
    );

    let q_v6 = RouteQuery::new(
        None,
        Some(IpAddr::V6("fd00::1".parse::<Ipv6Addr>().unwrap())),
    );
    assert_eq!(
        engine.resolve(RoutingMode::Rule, "PROXY", &q_v6).outbound,
        "direct"
    );

    let q_geosite_cn = RouteQuery::new(Some("www.qq.com".into()), None);
    assert_eq!(
        engine
            .resolve(RoutingMode::Rule, "PROXY", &q_geosite_cn)
            .outbound,
        "direct"
    );

    let q_geoip_cn = RouteQuery::new(None, Some(IpAddr::V4(Ipv4Addr::new(114, 114, 114, 114))));
    assert_eq!(
        engine
            .resolve(RoutingMode::Rule, "PROXY", &q_geoip_cn)
            .outbound,
        "direct"
    );

    let q_match = RouteQuery::new(
        Some("overseas-unlisted.example".into()),
        Some(IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))),
    );
    assert_eq!(
        engine
            .resolve(RoutingMode::Rule, "PROXY", &q_match)
            .outbound,
        "PROXY"
    );
}

#[test]
fn proxy_groups_integrate_with_adaptive_scorer_and_auto_quarantine() {
    let report = parse_clash_yaml_report(COMPLEX_AIRPORT_YAML).unwrap();
    let mut router = ProxyGroupRouter::from_surge_groups(&report.proxy_groups);
    router.register_provider_nodes("airport-sub", vec!["tw-provider-1".to_string()]);

    let scorer = AdaptiveNodeScorer::new().with_quarantine_config(AutoQuarantineConfig {
        consecutive_failure_threshold: 2,
        max_jitter_ms: 150.0,
        base_cooldown: Duration::from_secs(60),
        max_cooldown: Duration::from_secs(300),
    });
    let now = Instant::now();
    scorer.record_failure_at("hk-entry", now);
    scorer.record_failure_at("hk-entry", now);
    assert!(scorer.is_quarantined_at("hk-entry", now));

    scorer.record_success_at("sg-fast", 25, now);
    scorer.record_success_at("jp-relay", 95, now);
    scorer.record_success_at("tw-provider-1", 40, now);

    let lat = HashMap::from([
        ("hk-entry".to_string(), 15),
        ("sg-fast".to_string(), 25),
        ("jp-relay".to_string(), 95),
        ("tw-provider-1".to_string(), 40),
    ]);

    let sel_dec = router
        .resolve_at("PROXY", &scorer, &lat, "api.github.com", now)
        .expect("PROXY resolves");
    assert_eq!(sel_dec.strategy, ProxyGroupStrategy::Select);
    assert_eq!(sel_dec.selected_outbound, "sg-fast");
    assert_eq!(sel_dec.resolved_chain, vec!["PROXY", "AUTO-FAST"]);
    assert!(sel_dec.quarantined_skipped >= 1);

    let fb_dec = router
        .resolve_at("FALLBACK-POOL", &scorer, &lat, "docs.rs", now)
        .expect("FALLBACK resolves");
    assert_eq!(fb_dec.selected_outbound, "sg-fast");

    for key in ["a.example", "b.example", "c.example", "d.example"] {
        let lb = router
            .resolve_at("LB-POOL", &scorer, &lat, key, now)
            .expect("LB resolves");
        assert_ne!(lb.selected_outbound, "hk-entry");
    }

    assert!(router.set_selected("PROXY", "us-exit"));
    let manual = router
        .resolve_at("PROXY", &scorer, &lat, "api.github.com", now)
        .unwrap();
    assert_eq!(manual.selected_outbound, "us-exit");
}
