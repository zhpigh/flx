//! Wave 79A zero-mock real-loopback E2E tests for Clash/Surge/Shadowrocket core hardening:
//! 1. Fault-tolerant 5-format subscription import + full protocol parameter normalization
//!    (zero raw URL/token leakage in warnings, fail-closed on all-invalid payloads).
//! 2. Bounded-concurrency real TCP millisecond latency prober (`ProbeLatency::ReachableMs(>= 1)`,
//!    zero fake `0 ms`, SSRF & non-dialable skips, EWMA `AdaptiveNodeScorer` sync).
//! 3. `RuleSet` / `AtomicRuleSet` hot-reload selective connection disconnect diffing.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_core::routing::MatchedLayer;
use flx_core::{
    ActiveConnection, AdaptiveNodeScorer, AtomicRuleSet, ImportWarningCode, OutboundNode,
    OutboundProtocol, ProbeLatency, RouteDecision, RouteQuery, RouteRule, RoutingMode, RuleExpr,
    RuleSet, SubscriptionFormat, TcpLatencyProber, TcpLatencyProberConfig,
    diff_affected_connections, import_subscription_auto, should_close_on_route_change,
};
use tokio::net::TcpListener;

fn opt<'a>(node: &'a OutboundNode, key: &str) -> Option<&'a str> {
    node.transport_options.get(key).map(String::as_str)
}

#[test]
fn mixed_subscriptions_tolerate_malformed_and_ssrf_nodes_and_normalize_protocols() {
    // 1. Clash YAML: valid VLESS(Reality+XHTTP)/Hy2/TUIC/WG + malformed + SSRF
    let clash_yaml = r#"
proxies:
  - { name: "HK-Entry", type: vless, server: 198.51.100.10, port: 443, uuid: 550e8400-e29b-41d4-a716-446655440000, flow: " XTLS-RPRX-VISION ", servername: edge.example.net, alpn: " h2 , http/1.1 , h2 ", client-fingerprint: Chrome, network: splithttp, xhttp-opts: { path: /xh, mode: STREAM-ONE }, reality-opts: { public-key: PUBKEY_DEMO, short-id: ab12cd34 } }
  - { name: "Bad-ZeroPort", type: trojan, server: 198.51.100.11, port: 0, password: SECRET_ZERO_PORT_TOKEN }
  - { name: "Bad-EmptyHost", type: vless, server: "", port: 443, uuid: 11111111-1111-1111-1111-111111111111 }
  - { name: "Bad-Unsupported", type: quantum_experimental, server: 198.51.100.12, port: 443 }
  - { name: "Bad-SSRF-Meta", type: trojan, server: 169.254.169.254, port: 443, password: SECRET_SSRF_META_TOKEN }
  - { name: "JP-Hy2-Relay", type: hysteria2, server: 198.51.100.20, port: 8443, password: SECRET_HY2_RELAY_PW, sni: hy2.example.net, ports: "20000-20100, 0-5, 443, 900-100", up: "200 Mbps", down: "500 Mbps", connect-timeout: "5s", dialer-proxy: "HK-Entry" }
  - { name: "US-TUIC", type: tuic, server: 198.51.100.21, port: 443, uuid: 22222222-3333-4444-5555-666666666666, password: SECRET_TUIC_PW, congestion-controller: BBR, udp-relay-mode: Native, reduce-rtt: true }
  - { name: "SG-WG", type: wireguard, server: 198.51.100.22, port: 51820, private-key: SECRET_WG_PRIV, public-key: WG_PEER_PUB, mtu: 9000, persistent-keepalive: 25 }
"#;
    let cl = import_subscription_auto(clash_yaml).expect("mixed Clash YAML must survive bad nodes");
    assert_eq!(cl.format, SubscriptionFormat::ClashYaml);
    assert_eq!(cl.nodes.len(), 4);
    assert_eq!(cl.skipped_count, 4);
    let codes: Vec<_> = cl.structured_warnings.iter().map(|w| w.code).collect();
    for expected in [
        ImportWarningCode::InvalidPort,
        ImportWarningCode::EmptyHost,
        ImportWarningCode::UnsupportedProtocol,
        ImportWarningCode::SsrfHostRejected,
    ] {
        assert!(codes.contains(&expected), "missing warning {expected:?}");
    }

    let hk = cl.nodes.iter().find(|n| n.name == "HK-Entry").unwrap();
    assert_eq!(opt(hk, "flow"), Some("xtls-rprx-vision"));
    assert_eq!(opt(hk, "sni"), Some("edge.example.net"));
    assert_eq!(opt(hk, "alpn"), Some("h2,http/1.1"));
    assert_eq!(opt(hk, "fp"), Some("chrome"));
    assert_eq!(opt(hk, "network"), Some("xhttp"));
    assert_eq!(opt(hk, "xhttp_mode"), Some("stream-one"));

    let jp = cl.nodes.iter().find(|n| n.name == "JP-Hy2-Relay").unwrap();
    assert_eq!(opt(jp, "dialer_proxy"), Some("HK-Entry"));
    assert_eq!(opt(jp, "port_ranges"), Some("20000-20100,443"));
    assert_eq!(opt(jp, "connect_timeout_ms"), Some("5000"));
    assert_eq!(opt(jp, "up_mbps"), Some("200"));

    let tuic = cl.nodes.iter().find(|n| n.name == "US-TUIC").unwrap();
    assert_eq!(opt(tuic, "congestion_control"), Some("bbr"));
    assert_eq!(opt(tuic, "zero_rtt_handshake"), Some("true"));

    let wg = cl.nodes.iter().find(|n| n.name == "SG-WG").unwrap();
    assert_eq!(opt(wg, "peer_public_key"), Some("WG_PEER_PUB"));
    assert_eq!(opt(wg, "mtu"), Some("1500"));

    // 2. Sing-box JSON: AnyTLS + SS2022 + detour + malformed + SSRF
    let singbox_json = r#"{"outbounds":[
        "not-an-object",
        {"type":"unknown_proto","tag":"Bad-Proto","server":"198.51.100.30","server_port":443},
        {"type":"trojan","tag":"Bad-Port","server":"198.51.100.31","server_port":99999,"password":"SECRET_SB_BADPORT"},
        {"type":"trojan","tag":"Bad-SSRF","server":"10.0.0.5","server_port":443,"password":"SECRET_SB_SSRF"},
        {"type":"anytls","tag":"SB-AnyTLS","server":"198.51.100.32","server_port":443,"password":"SECRET_ANYTLS_PW","detour":"SB-SS2022","idle_session_check_interval":"30s","min_idle_session":999,"tls":{"enabled":true,"server_name":"anytls.example.net","alpn":["h2","http/1.1"]}},
        {"type":"shadowsocks","tag":"SB-SS2022","server":"198.51.100.33","server_port":8388,"method":"2022-blake3-aes-256-gcm","password":"SECRET_SS2022_PW"}
    ]}"#;
    let sb = import_subscription_auto(singbox_json).expect("mixed Sing-box JSON must succeed");
    assert_eq!(sb.format, SubscriptionFormat::SingboxJson);
    assert_eq!(sb.nodes.len(), 2);
    assert_eq!(sb.skipped_count, 4);
    assert_eq!(opt(&sb.nodes[0], "dialer_proxy"), Some("SB-SS2022"));
    assert_eq!(opt(&sb.nodes[0], "min_idle_session"), Some("64"));
    assert_eq!(sb.nodes[1].protocol, OutboundProtocol::Shadowsocks2022);

    // 3. Base64 URI bundle: valid Trojan + VLESS(WS) + broken scheme + SSRF + bad port
    let raw_uris = "\
        trojan://SECRET_OK_TROJAN@198.51.100.40:443?sni=ok.example.net&alpn=h2,http/1.1&fp=Safari#URI-Trojan\n\
        vless://550e8400-e29b-41d4-a716-446655440000@198.51.100.41:443?type=websocket&path=/ws&sni=ws.example.net&flow=none#URI-VLESS-WS\n\
        badscheme://SECRET_NEVER_LEAK_TOKEN@evil.example.net:443?token=SUPER_SECRET_QUERY#Broken\n\
        trojan://SECRET_SSRF_URI_TOKEN@127.0.0.1:443?token=SECRET_LOOPBACK#SSRF-Local\n\
        trojan://SECRET_ZEROPORT_URI@198.51.100.42:0#ZeroPort\n";
    let ur = import_subscription_auto(&STANDARD.encode(raw_uris)).expect("mixed URI bundle ok");
    assert_eq!(ur.format, SubscriptionFormat::UriBundle);
    assert_eq!(ur.nodes.len(), 2);
    assert_eq!(ur.skipped_count, 3);
    assert_eq!(opt(&ur.nodes[0], "fp"), Some("safari"));
    assert_eq!(opt(&ur.nodes[1], "network"), Some("ws"));
    assert!(opt(&ur.nodes[1], "flow").is_none());

    // 4. Surge INI & SIP008 JSON fault tolerance + underlying-proxy normalization
    let surge_ini = "[Proxy]\n\
        SR-Good = trojan, 198.51.100.50, 443, password=SECRET_SR_GOOD, sni=sr.example.net, underlying-proxy=HK-Entry\n\
        SR-BadProto = bogusproto, 198.51.100.51, 443\n\
        SR-BadPort = ss, 198.51.100.52, 0, aes-256-gcm, pw\n\
        SR-SSRF = trojan, 192.168.1.1, 443, password=SECRET_SR_SSRF\n";
    let sr = import_subscription_auto(surge_ini).expect("mixed Surge INI must succeed");
    assert_eq!(sr.nodes.len(), 1);
    assert_eq!(sr.skipped_count, 3);
    assert_eq!(opt(&sr.nodes[0], "dialer_proxy"), Some("HK-Entry"));

    let sip008 = r#"{"version":1,"servers":[
        {"remarks":"Bad-NoPw","server":"198.51.100.60","server_port":8388,"method":"aes-256-gcm"},
        {"remarks":"Bad-SSRF","server":"127.0.0.1","server_port":8388,"method":"aes-256-gcm","password":"x"},
        {"remarks":"OK-SS","server":"198.51.100.61","server_port":8388,"method":"2022-blake3-aes-128-gcm","password":"SECRET_SIP_PW"}
    ]}"#;
    let sip = import_subscription_auto(sip008).expect("mixed SIP008 JSON must succeed");
    assert_eq!(sip.nodes.len(), 1);
    assert_eq!(sip.skipped_count, 2);
    assert_eq!(sip.nodes[0].protocol, OutboundProtocol::Shadowsocks2022);

    // Zero raw URL / token / password leakage across serialized results & warnings
    let blob = [
        serde_json::to_string(&cl).unwrap(),
        serde_json::to_string(&sb).unwrap(),
        serde_json::to_string(&ur).unwrap(),
        serde_json::to_string(&sr).unwrap(),
        serde_json::to_string(&sip).unwrap(),
    ]
    .join("\n");
    for secret in [
        "SECRET_ZERO_PORT_TOKEN",
        "SECRET_SSRF_META_TOKEN",
        "SECRET_HY2_RELAY_PW",
        "SECRET_TUIC_PW",
        "SECRET_WG_PRIV",
        "SECRET_SB_BADPORT",
        "SECRET_SB_SSRF",
        "SECRET_ANYTLS_PW",
        "SECRET_SS2022_PW",
        "SECRET_OK_TROJAN",
        "SECRET_NEVER_LEAK_TOKEN",
        "SUPER_SECRET_QUERY",
        "SECRET_SSRF_URI_TOKEN",
        "SECRET_LOOPBACK",
        "SECRET_ZEROPORT_URI",
        "SECRET_SR_GOOD",
        "SECRET_SR_SSRF",
        "SECRET_SIP_PW",
        "badscheme://",
    ] {
        assert!(!blob.contains(secret), "leaked secret: {secret}");
    }

    // 5. All-malformed / all-SSRF payload MUST still fail closed
    assert!(
        import_subscription_auto("trojan://pw@10.0.0.1:443#Priv\nbad://x@198.51.100.5:443#Bad\n")
            .is_err()
    );
}

#[tokio::test]
async fn bounded_concurrent_tcp_prober_reports_real_nonzero_ms_and_enforces_ssrf() {
    let mut live_ports = Vec::with_capacity(5);
    let mut tasks = Vec::with_capacity(5);
    for _ in 0..5 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        live_ports.push(listener.local_addr().unwrap().port());
        tasks.push(tokio::spawn(async move {
            let _ = listener.accept().await;
        }));
    }
    let dead_port = {
        let tmp = TcpListener::bind("127.0.0.1:0").await.unwrap();
        tmp.local_addr().unwrap().port()
    };

    let mk = |name: String, proto, host: &str, port: u16| {
        OutboundNode::new(name, proto, host, port, Some("pw".into()), BTreeMap::new())
    };
    let mut nodes: Vec<OutboundNode> = live_ports
        .iter()
        .enumerate()
        .map(|(i, &p)| {
            mk(
                format!("live-{i}"),
                OutboundProtocol::Trojan,
                "127.0.0.1",
                p,
            )
        })
        .collect();
    nodes.push(mk(
        "dead-closed".into(),
        OutboundProtocol::Trojan,
        "127.0.0.1",
        dead_port,
    ));
    nodes.push(mk(
        "ssrf-cloud-meta".into(),
        OutboundProtocol::Trojan,
        "169.254.169.254",
        443,
    ));
    nodes.push(mk(
        "non-dialable-ovpn".into(),
        OutboundProtocol::OpenVpn,
        "127.0.0.1",
        live_ports[0],
    ));

    // Production default MUST skip loopback via SSRF guard
    let prod_res = TcpLatencyProber::default().probe_nodes(&nodes[..1]).await;
    assert_eq!(prod_res[0].latency, ProbeLatency::Untested);
    assert!(prod_res[0].skipped);

    // Bounded concurrency = 4 + EWMA AdaptiveNodeScorer integration
    let cfg = TcpLatencyProberConfig {
        max_concurrency: 4,
        timeout: Duration::from_millis(800),
        allow_loopback_for_test: false,
    }
    .with_loopback_allowed_for_test();
    let scorer = AdaptiveNodeScorer::new();
    let results = TcpLatencyProber::new(cfg)
        .probe_nodes_and_update_scorer(&nodes, &scorer)
        .await;

    assert_eq!(results.len(), 8);
    for (i, res) in results.iter().take(5).enumerate() {
        assert_eq!(res.node_name, format!("live-{i}"));
        assert!(!res.skipped);
        match res.latency {
            ProbeLatency::ReachableMs(ms) => assert!(ms.get() >= 1),
            other => panic!("expected ReachableMs(>= 1) for live-{i}, got {other:?}"),
        }
    }
    assert!(matches!(
        results[5].latency,
        ProbeLatency::Unreachable | ProbeLatency::Timeout
    ));
    assert!(results[6].skipped && results[6].latency == ProbeLatency::Untested);
    assert!(results[7].skipped && results[7].latency == ProbeLatency::Untested);

    // Verify EWMA scorer tracked 5 live successes + 1 dead failure, ignoring skipped nodes
    assert_eq!(scorer.tracked_count(), 6);
    let snaps = scorer.snapshot_all();
    assert_eq!(
        snaps
            .iter()
            .find(|s| s.name == "dead-closed")
            .unwrap()
            .consecutive_failures,
        1
    );
    for i in 0..5 {
        let s = snaps
            .iter()
            .find(|s| s.name == format!("live-{i}"))
            .unwrap();
        assert_eq!(s.consecutive_failures, 0);
        assert!(s.ema_rtt_ms.is_some_and(|rtt| rtt >= 1));
    }
    for task in tasks {
        task.abort();
    }
}

#[test]
fn ruleset_hot_reload_selectively_disconnects_only_affected_connections() {
    let base_rules = vec![
        RouteRule {
            id: "cn-video".into(),
            expr: RuleExpr::DomainSuffix("bilibili.com".into()),
            outbound: "direct".into(),
        },
        RouteRule {
            id: "dev-github".into(),
            expr: RuleExpr::DomainSuffix("github.com".into()),
            outbound: "hk-01".into(),
        },
        RouteRule {
            id: "ai-api".into(),
            expr: RuleExpr::DomainSuffix("openai.com".into()),
            outbound: "hk-01".into(),
        },
    ];
    let initial = RuleSet::from_rules(&base_rules, "hk-01", RoutingMode::Rule, "hk-01", 1);
    let atomic = AtomicRuleSet::new(initial.clone());

    let active = vec![
        ActiveConnection {
            conn_id: "conn-cn-video".into(),
            query: RouteQuery::new(Some("www.bilibili.com".into()), None),
            current_outbound: "direct".into(),
        },
        ActiveConnection {
            conn_id: "conn-github".into(),
            query: RouteQuery::new(Some("api.github.com".into()), None),
            current_outbound: "hk-01".into(),
        },
        ActiveConnection {
            conn_id: "conn-openai".into(),
            query: RouteQuery::new(Some("api.openai.com".into()), None),
            current_outbound: "hk-01".into(),
        },
        ActiveConnection {
            conn_id: "conn-loopback".into(),
            query: RouteQuery::new(None, Some(IpAddr::V4(Ipv4Addr::LOCALHOST))),
            current_outbound: "direct".into(),
        },
    ];

    // 1. Hot-reload single rule (github.com: hk-01 -> jp-01): only conn-github disconnects
    let mut updated = base_rules.clone();
    updated[1].outbound = "jp-01".into();
    let (_prev, diff_rule) = atomic.swap_and_diff(initial.with_rules(&updated, "hk-01"), &active);
    assert_eq!(diff_rule.close_conn_ids(), vec!["conn-github".to_string()]);
    assert!(diff_rule.should_close("conn-github"));
    assert!(!diff_rule.should_close("conn-cn-video"));
    assert_eq!(diff_rule.preserved_count(), 3);

    // 2. Mode switch (Rule -> Direct): CN video & loopback stay alive; proxy conns close
    let diff_direct =
        diff_affected_connections(&initial, &initial.with_mode(RoutingMode::Direct), &active);
    assert_eq!(
        diff_direct.close_conn_ids(),
        vec!["conn-github".to_string(), "conn-openai".to_string()]
    );
    assert_eq!(
        diff_direct.preserved_conn_ids,
        vec!["conn-cn-video".to_string(), "conn-loopback".to_string()]
    );

    // 3. Mode switch (Rule -> Global): only CN video changes (direct -> hk-01); loopback stays pinned direct
    let diff_global =
        diff_affected_connections(&initial, &initial.with_mode(RoutingMode::Global), &active);
    assert_eq!(
        diff_global.close_conn_ids(),
        vec!["conn-cn-video".to_string()]
    );
    assert_eq!(diff_global.preserved_count(), 3);

    // 4. Case-insensitive built-in direct equivalence never triggers spurious disconnects
    let d1 = RouteDecision {
        outbound: "DIRECT".into(),
        matched_rule: "r1".into(),
        matched_layer: MatchedLayer::UserRule,
    };
    let d2 = RouteDecision {
        outbound: "direct".into(),
        matched_rule: "r2".into(),
        matched_layer: MatchedLayer::GlobalDefault,
    };
    assert!(!should_close_on_route_change(&d1, &d2));
}
