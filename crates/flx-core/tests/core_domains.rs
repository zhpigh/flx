use std::fs;
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use flx_core::config::import::import_nodes;
use flx_core::config::uri::parse_share_uri;
use flx_core::dns::sniffer::{SniffResult, sniff_protocol};
use flx_core::{
    ActiveConnection, CaptureMode, ControlPlane, DiagnoseOutcome, EffectiveTheme, FakeIpPool,
    OutboundProtocol, Profile, RouteQuery, RouteRule, RoutingEngine, RoutingMode, RuleExpr,
    ThemeMode, compute_invalidated_connections,
};
use flx_i18n::ResponseCode;
use tokio::net::TcpListener;

#[test]
fn profile_defaults_and_tri_state_theme_persistence() {
    let profile = Profile::default();
    assert_eq!(profile.mode, RoutingMode::Rule);
    assert_eq!(profile.capture, CaptureMode::TunAuto);
    assert!(profile.fake_ip);
    assert!(profile.sniffing);
    assert!(profile.kill_switch);
    assert_eq!(profile.theme, ThemeMode::System);
    assert_eq!(profile.locale, "system");

    // Derived effective theme MUST NOT overwrite persisted ThemeMode::System
    assert_eq!(
        profile.theme.resolve_effective(EffectiveTheme::Dark),
        EffectiveTheme::Dark
    );
    assert_eq!(profile.theme, ThemeMode::System);
    assert_eq!(
        ThemeMode::Light.resolve_effective(EffectiveTheme::Dark),
        EffectiveTheme::Light
    );
    assert_eq!(
        ThemeMode::Dark.resolve_effective(EffectiveTheme::Light),
        EffectiveTheme::Dark
    );

    assert!(ThemeMode::parse("neon").is_err());
    assert!(Profile::validate_locale_pref("not a tag!!").is_err());
    assert_eq!(Profile::validate_locale_pref("zh_TW").unwrap(), "zh-TW");

    let tmp = std::env::temp_dir().join(format!("flx-profile-{}.json", std::process::id()));
    let mut saved = profile.clone();
    saved.set_theme(ThemeMode::System);
    saved.set_locale("ar-SA").unwrap();
    saved.save_to_file(&tmp).unwrap();

    let reloaded = Profile::load_from_file(&tmp).unwrap();
    assert_eq!(reloaded.theme, ThemeMode::System);
    assert_eq!(reloaded.locale, "ar-SA");
    let _ = fs::remove_file(&tmp);
}

#[test]
fn lossless_import_uris_clash_yaml_and_singbox_json() {
    let vless = parse_share_uri(
        "vless://11111111-1111-1111-1111-111111111111@jp.example.com:443?security=reality&sni=www.cloudflare.com#jp-reality",
    )
    .unwrap();
    assert_eq!(vless.protocol, OutboundProtocol::Vless);
    assert_eq!(vless.name, "jp-reality");
    assert_eq!(vless.port, 443);
    assert_eq!(
        vless.transport_options.get("reality").map(String::as_str),
        Some("true")
    );

    let hy2 = parse_share_uri("hysteria2://secret@sg.example.com:8443?sni=sg.example.com#sg-hy2")
        .unwrap();
    assert_eq!(hy2.protocol, OutboundProtocol::Hysteria2);
    assert_eq!(hy2.port, 8443);

    // SIP002 Shadowsocks 2022
    let ss = parse_share_uri(
        "ss://MjAyMi1ibGFrZTMtYWVzLTEyOC1nY206cGFzc3dvcmQ=@hk.example.com:8388#hk-ss22",
    )
    .unwrap();
    assert_eq!(ss.protocol, OutboundProtocol::Shadowsocks2022);
    assert_eq!(ss.name, "hk-ss22");

    let trojan = parse_share_uri("trojan://pw@us.example.com:443#us-tr").unwrap();
    assert_eq!(trojan.protocol, OutboundProtocol::Trojan);

    let socks = parse_share_uri("socks5://127.0.0.1:1080#local-socks").unwrap();
    assert_eq!(socks.protocol, OutboundProtocol::Socks5);

    let http = parse_share_uri("http://127.0.0.1:8080#local-http").unwrap();
    assert_eq!(http.protocol, OutboundProtocol::HttpConnect);

    let clash_yaml = r#"
proxies:
  - name: "clash-hk"
    type: trojan
    server: hk.clash.example
    port: 443
    password: secret-value
    sni: hk.clash.example
  - { name: "clash-socks", type: socks5, server: 127.0.0.1, port: 1081 }
"#;
    let clash_nodes = import_nodes(clash_yaml).unwrap();
    assert_eq!(clash_nodes.len(), 2);
    assert_eq!(clash_nodes[0].protocol, OutboundProtocol::Trojan);
    assert!(!clash_nodes[0].transport_options.contains_key("password"));
    assert_eq!(clash_nodes[1].protocol, OutboundProtocol::Socks5);

    let singbox_json = r#"{
      "outbounds": [
        {"type": "direct", "tag": "direct"},
        {"type": "vless", "tag": "sb-vless", "server": "de.example.com", "server_port": 443, "tls": {"server_name": "de.example.com"}},
        {"type": "shadowsocks", "tag": "sb-ss22", "server": "nl.example.com", "server_port": 9000, "method": "2022-blake3-aes-256-gcm"}
      ]
    }"#;
    let sb_nodes = import_nodes(singbox_json).unwrap();
    assert_eq!(sb_nodes.len(), 2);
    assert_eq!(sb_nodes[0].name, "sb-vless");
    assert_eq!(sb_nodes[1].protocol, OutboundProtocol::Shadowsocks2022);
}

#[test]
fn routing_trie_cidrs_combinators_and_selective_invalidation() {
    let rules = vec![
        RouteRule {
            id: "r_video_direct".to_string(),
            expr: RuleExpr::DomainSuffix("zoom.us".to_string()),
            outbound: "direct".to_string(),
        },
        RouteRule {
            id: "r_internal_v4".to_string(),
            expr: RuleExpr::IpCidr("10.0.0.0/8".to_string()),
            outbound: "direct".to_string(),
        },
        RouteRule {
            id: "r_internal_v6".to_string(),
            expr: RuleExpr::IpCidr("fc00::/7".to_string()),
            outbound: "direct".to_string(),
        },
        RouteRule {
            id: "r_combo".to_string(),
            expr: RuleExpr::And(vec![
                RuleExpr::DomainKeyword("api".to_string()),
                RuleExpr::Not(Box::new(RuleExpr::DomainExact("api.local".to_string()))),
            ]),
            outbound: "hk-01".to_string(),
        },
    ];

    let engine = RoutingEngine::compile(&rules, "us-01");

    let d1 = engine.resolve(
        RoutingMode::Rule,
        "us-01",
        &RouteQuery {
            domain: Some("us02web.zoom.us".to_string()),
            ip: None,
        },
    );
    assert_eq!(d1.outbound, "direct");
    assert_eq!(d1.matched_rule, "r_video_direct");

    let d2 = engine.resolve(
        RoutingMode::Rule,
        "us-01",
        &RouteQuery {
            domain: None,
            ip: Some("fd12::1".parse::<IpAddr>().unwrap()),
        },
    );
    assert_eq!(d2.outbound, "direct");

    let d3 = engine.resolve(
        RoutingMode::Rule,
        "us-01",
        &RouteQuery {
            domain: Some("api.github.com".to_string()),
            ip: None,
        },
    );
    assert_eq!(d3.outbound, "hk-01");

    // Selective invalidation: switch default outbound from us-01 -> jp-01.
    // Zoom video call (direct) & api.github.com (hk-01) MUST NOT be invalidated!
    // Only example.org (which falls through to default us-01 -> jp-01) is invalidated.
    let new_engine = RoutingEngine::compile(&rules, "jp-01");
    let active = vec![
        ActiveConnection {
            conn_id: "conn_zoom_call".to_string(),
            query: RouteQuery {
                domain: Some("us02web.zoom.us".to_string()),
                ip: None,
            },
            current_outbound: "direct".to_string(),
        },
        ActiveConnection {
            conn_id: "conn_github".to_string(),
            query: RouteQuery {
                domain: Some("api.github.com".to_string()),
                ip: None,
            },
            current_outbound: "hk-01".to_string(),
        },
        ActiveConnection {
            conn_id: "conn_default_web".to_string(),
            query: RouteQuery {
                domain: Some("example.org".to_string()),
                ip: None,
            },
            current_outbound: "us-01".to_string(),
        },
    ];

    let invalidated =
        compute_invalidated_connections(&active, &new_engine, RoutingMode::Rule, "jp-01");
    assert_eq!(invalidated, vec!["conn_default_web".to_string()]);
}

#[test]
fn fake_ip_pool_reserved_offsets_and_protocol_sniffer() {
    let mut pool = FakeIpPool::default();
    assert_eq!(pool.tun_ip(), Ipv4Addr::new(198, 18, 0, 1));
    assert_eq!(pool.dns_ip(), Ipv4Addr::new(198, 18, 0, 2));
    assert_eq!(pool.local_proxy_ip(), Ipv4Addr::new(198, 18, 0, 3));
    assert_eq!(pool.reject_ip(), Ipv4Addr::new(198, 18, 0, 4));
    assert!(pool.is_reserved(pool.tun_ip()));
    assert!(pool.is_reserved(pool.reject_ip()));

    let ip = pool.allocate("Example.COM.");
    assert!(!pool.is_reserved(ip));
    assert!(pool.contains(ip));
    assert_eq!(pool.allocate("example.com"), ip);
    assert_eq!(pool.lookup_domain(ip), Some("example.com"));

    // Real binary TLS ClientHello with SNI "api.example.com"
    let tls_pkt = build_tls_client_hello("api.example.com");
    assert_eq!(
        sniff_protocol(&tls_pkt),
        SniffResult::Tls {
            sni: "api.example.com".to_string()
        }
    );

    // Real HTTP/1.1 request
    let http_pkt = b"GET /health HTTP/1.1\r\nHost: Edge.Example.org:8080\r\n\r\n";
    assert_eq!(
        sniff_protocol(http_pkt),
        SniffResult::Http {
            host: "edge.example.org".to_string()
        }
    );

    // Real QUIC v1 Initial Long Header packet
    let mut quic_pkt = vec![0xC0, 0x00, 0x00, 0x00, 0x01, 0x08];
    quic_pkt.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]); // DCID
    quic_pkt.push(0x04);
    quic_pkt.extend_from_slice(&[9, 10, 11, 12]); // SCID
    match sniff_protocol(&quic_pkt) {
        SniffResult::QuicInitial(q) => {
            assert_eq!(q.version, 1);
            assert_eq!(q.dcid_len, 8);
            assert_eq!(q.scid_len, 4);
        }
        other => panic!("expected QuicInitial, got {other:?}"),
    }
}

#[tokio::test]
async fn diagnose_single_url_live_tcp_and_preferences_rpc() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let accept_task = tokio::spawn(async move {
        let _ = listener.accept().await;
    });

    let cp = ControlPlane::default();
    let report = cp
        .diagnose(
            &format!("http://{addr}/ping"),
            Some("en"),
            Duration::from_secs(2),
        )
        .await
        .unwrap();
    assert_eq!(report.outcome, DiagnoseOutcome::Healthy);
    assert!(report.probe_ok);
    assert_eq!(report.selected_outbound, "direct");
    assert!(report.latency_ms.is_some());
    assert_eq!(report.steps.len(), 4);
    let _ = accept_task.await;

    // Verify invalid theme returns structured ResponseCode::InvalidArgument
    let err = cp
        .set_preferences(
            &flx_core::Actor::Human("owner".into()),
            Some("neon"),
            None,
            "bad",
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, ResponseCode::InvalidArgument);
}

fn build_tls_client_hello(sni: &str) -> Vec<u8> {
    let sni_bytes = sni.as_bytes();
    let mut sni_ext = Vec::new();
    let list_len = (1 + 2 + sni_bytes.len()) as u16;
    sni_ext.extend_from_slice(&list_len.to_be_bytes());
    sni_ext.push(0x00); // host_name
    sni_ext.extend_from_slice(&(sni_bytes.len() as u16).to_be_bytes());
    sni_ext.extend_from_slice(sni_bytes);

    let mut exts = Vec::new();
    exts.extend_from_slice(&0x0000u16.to_be_bytes()); // SNI extension type
    exts.extend_from_slice(&(sni_ext.len() as u16).to_be_bytes());
    exts.extend_from_slice(&sni_ext);

    let mut body = Vec::new();
    body.extend_from_slice(&[0x03, 0x03]); // TLS 1.2 legacy version
    body.extend_from_slice(&[0xAA; 32]); // Random
    body.push(0x00); // Session ID len
    body.extend_from_slice(&2u16.to_be_bytes()); // Cipher suites len
    body.extend_from_slice(&[0x13, 0x01]); // TLS_AES_128_GCM_SHA256
    body.push(0x01); // Compression methods len
    body.push(0x00); // null compression
    body.extend_from_slice(&(exts.len() as u16).to_be_bytes());
    body.extend_from_slice(&exts);

    let mut hs = Vec::new();
    hs.push(0x01); // ClientHello
    let hs_len = body.len() as u32;
    hs.push(((hs_len >> 16) & 0xFF) as u8);
    hs.push(((hs_len >> 8) & 0xFF) as u8);
    hs.push((hs_len & 0xFF) as u8);
    hs.extend_from_slice(&body);

    let mut record = Vec::new();
    record.push(0x16); // Handshake
    record.extend_from_slice(&[0x03, 0x01]); // Record version
    record.extend_from_slice(&(hs.len() as u16).to_be_bytes());
    record.extend_from_slice(&hs);
    record
}
