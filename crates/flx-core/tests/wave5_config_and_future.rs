use flx_core::config::import::{import_nodes, import_with_report};
use flx_core::config::legacy::{MAX_IMPORT_PAYLOAD_BYTES, format_legacy_warning_diagnostic};
use flx_core::{
    AntiSelfLockoutPins, ClientPlane, DefaultKeyExchangeNegotiator, IntentChannelStrategy,
    IntentRoute, KeyExchangeNegotiator, KeyExchangeOffer, KeyExchangeSuite, OutboundProtocol,
    PlaneContext, QosClass, TransportMedium, TrustLevel, parse_surge_conf, parse_wg_quick_conf,
    plan_intent_route,
};
use flx_i18n::ResponseCode;

#[test]
fn surge_and_shadowrocket_conf_lossless_import_all_sections_and_protocols() {
    let sample = r#"
[General]
loglevel = notify
bypass-system = true
dns-server = 1.1.1.1, 8.8.8.8
ipv6 = true

[Proxy]
Direct = direct
HK-SS = ss, hk.example.com, 8388, encrypt-method=2022-blake3-aes-128-gcm, password=secret-ss-pass
JP-VMess = vmess, jp.example.com, 443, username=11111111-1111-1111-1111-111111111111, ws=true, tls=true
US-VLESS = vless, us.example.com, 443, uuid=22222222-2222-2222-2222-222222222222, sni=cdn.example.com
SG-Trojan = trojan, sg.example.com, 443, password=super-secret-trojan, sni=sg.example.com
DE-Hy2 = hysteria2, de.example.com, 443, password=hy2-pass, sni=de.example.com
UK-TUIC = tuic, uk.example.com, 443, password=tuic-pass, uuid=33333333-3333-3333-3333-333333333333
Home-WG = wireguard, home.example.com, 51820, private-key=wg-secret
Corp-HTTP = https, corp.example.com, 8443, username=alice, password=corp-pass
Local-S5 = socks5, 127.0.0.1, 1080
Fast-Snell = snell, snell.example.com, 6160, psk=snell-secret, version=4
# Unicode comment with multi-byte UTF-8: 中文节点 🚀
中文节点 = trojan, cn-edge.example.com, 443, password=pw // inline comment

[Proxy Group]
Auto = url-test, HK-SS, JP-VMess, US-VLESS, url=http://www.gstatic.com/generate_204, interval=300
Select = select, Auto, SG-Trojan, DIRECT

[Rule]
DOMAIN,api.example.com,Select
DOMAIN-SUFFIX,github.com,Auto
DOMAIN-KEYWORD,openai,US-VLESS
IP-CIDR,192.168.0.0/16,DIRECT,no-resolve
FINAL,Select
"#;

    let report = import_with_report(sample).expect("parse Surge/Shadowrocket .conf");
    assert_eq!(report.format, "surge_shadowrocket_conf");
    assert_eq!(report.general.get("ipv6").map(String::as_str), Some("true"));
    assert_eq!(report.nodes.len(), 11);
    assert_eq!(report.proxy_groups.len(), 2);
    assert_eq!(report.rules.len(), 5);
    assert!(report.legacy_warnings.is_empty());

    let protos: Vec<OutboundProtocol> = report.nodes.iter().map(|n| n.protocol).collect();
    assert!(protos.contains(&OutboundProtocol::Shadowsocks2022));
    assert!(protos.contains(&OutboundProtocol::Vmess));
    assert!(protos.contains(&OutboundProtocol::Vless));
    assert!(protos.contains(&OutboundProtocol::Trojan));
    assert!(protos.contains(&OutboundProtocol::Hysteria2));
    assert!(protos.contains(&OutboundProtocol::Tuic));
    assert!(protos.contains(&OutboundProtocol::WireGuard));
    assert!(protos.contains(&OutboundProtocol::HttpConnect));
    assert!(protos.contains(&OutboundProtocol::Socks5));
    assert!(protos.contains(&OutboundProtocol::Snell));

    // Plaintext passwords/UUIDs/PSKs must NEVER leak into transport_options
    for node in &report.nodes {
        assert!(!node.transport_options.contains_key("password"));
        assert!(!node.transport_options.contains_key("uuid"));
        assert!(!node.transport_options.contains_key("psk"));
        assert!(!node.transport_options.contains_key("private-key"));
    }

    // Surge rules convert cleanly to RouteRule
    let route_rule = report.rules[1]
        .to_route_rule("r1".to_string())
        .expect("DOMAIN-SUFFIX converts to RouteRule");
    assert_eq!(route_rule.outbound, "Auto");

    // Regression P2-1: `http://` inside `[Proxy Group]` MUST NOT be truncated as a `//` comment!
    let auto_grp = &report.proxy_groups[0];
    assert_eq!(auto_grp.name, "Auto");
    assert_eq!(
        auto_grp.options.get("url").map(String::as_str),
        Some("http://www.gstatic.com/generate_204")
    );
    assert_eq!(
        auto_grp.options.get("interval").map(String::as_str),
        Some("300")
    );
}

#[test]
fn wg_quick_conf_lossless_import_interface_and_multiple_peers() {
    let wg_conf = r#"
[Interface]
PrivateKey = AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=
Address = 10.66.66.2/32, fd42:42:42::2/128
DNS = 1.1.1.1, 2606:4700:4700::1111
MTU = 1380
ListenPort = 51820

[Peer]
# Primary exit node
PublicKey = BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB=
PresharedKey = CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC=
AllowedIPs = 0.0.0.0/0, ::/0
Endpoint = vpn.example.com:51820
PersistentKeepalive = 25

[Peer]
# Internal flx-mesh peer (IPv6 endpoint)
PublicKey = DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDD=
AllowedIPs = 100.64.10.2/32, 192.168.50.0/24
Endpoint = [2001:db8::9]:51821
PersistentKeepalive = 15
"#;

    let parsed = parse_wg_quick_conf(wg_conf).expect("parse wg-quick");
    assert!(parsed.interface.has_private_key);
    assert_eq!(parsed.interface.addresses.len(), 2);
    assert_eq!(parsed.interface.dns.len(), 2);
    assert_eq!(parsed.interface.mtu, Some(1380));
    assert_eq!(parsed.peers.len(), 2);
    assert!(parsed.peers[0].is_exit_peer);
    assert!(parsed.peers[0].has_preshared_key);
    assert!(!parsed.peers[1].is_exit_peer);
    assert_eq!(
        parsed.peers[1].endpoint_host.as_deref(),
        Some("2001:db8::9")
    );
    assert_eq!(parsed.peers[1].endpoint_port, Some(51821));

    let report = import_with_report(wg_conf).expect("unified import wg-quick");
    assert_eq!(report.format, "wg_quick_conf");
    assert_eq!(report.nodes.len(), 2);
    assert_eq!(report.nodes[0].protocol, OutboundProtocol::WireGuard);
    assert_eq!(
        report.nodes[0]
            .transport_options
            .get("mount_role")
            .map(String::as_str),
        Some("exit_outbound")
    );
    assert_eq!(
        report.nodes[1]
            .transport_options
            .get("mount_role")
            .map(String::as_str),
        Some("mesh_peer")
    );
    // Raw PrivateKey / PresharedKey must never appear in transport_options
    let serialized = serde_json::to_string(&report).unwrap();
    assert!(!serialized.contains("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="));
    assert!(!serialized.contains("CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC="));
}

#[test]
fn legacy_weak_crypto_protocols_import_with_explicit_warnings() {
    let legacy_desc = r#"
[L2TP/IPsec]
name = Corp-L2TP-2015
server = l2tp.corp.example
port = 1701
psk = legacy-psk-123
password = legacy-pw

[PPTP]
name = Legacy-PPTP-Branch
server = pptp.corp.example
password = old-pw

[SoftEther]
name = Campus-SoftEther
server = se.campus.example
port = 443
hub = DEFAULT
password = se-pw
"#;

    let report = import_with_report(legacy_desc).expect("import legacy VPN descriptors");
    assert_eq!(report.nodes.len(), 3);
    assert_eq!(report.legacy_warnings.len(), 3);
    assert_eq!(report.nodes[0].protocol, OutboundProtocol::L2tpIpsec);
    assert_eq!(report.nodes[1].protocol, OutboundProtocol::Pptp);
    assert_eq!(report.nodes[2].protocol, OutboundProtocol::SoftEther);

    for w in &report.legacy_warnings {
        assert_eq!(w.code, "LegacyWeakCryptoWarning");
        assert!(w.recommended_upgrades.contains(&"wireguard".to_string()));
        assert!(w.recommended_upgrades.contains(&"vless".to_string()));
        assert!(w.recommended_upgrades.contains(&"hysteria2".to_string()));
    }

    let diag = format_legacy_warning_diagnostic(&report.legacy_warnings).unwrap();
    assert!(diag.contains("LegacyWeakCryptoWarning"));
    assert!(diag.contains("WireGuard/VLESS/Hysteria2"));

    // Plaintext secrets stripped
    let json_text = serde_json::to_string(&report).unwrap();
    assert!(!json_text.contains("legacy-psk-123"));
    assert!(!json_text.contains("old-pw"));

    // Also works via URIs and Surge .conf
    let uri_report = import_with_report("pptp://user:pw@legacy.example:1723#old-pptp").unwrap();
    assert_eq!(uri_report.legacy_warnings.len(), 1);
    assert_eq!(
        uri_report.legacy_warnings[0].code,
        "LegacyWeakCryptoWarning"
    );

    let surge_legacy = parse_surge_conf("[Proxy]\nOld-L2TP = l2tp, l2tp.example, 1701, psk=abc")
        .expect("surge legacy");
    assert_eq!(surge_legacy.legacy_warnings.len(), 1);
}

#[test]
fn negative_control_oversized_and_multibyte_utf8_configs_never_panic() {
    let oversized = "a".repeat(MAX_IMPORT_PAYLOAD_BYTES + 64);
    assert!(import_nodes(&oversized).is_err());

    // Multi-byte UTF-8 comments & quotes (L-009)
    let utf8_surge = "[Proxy]\n🚀高速 = ss, 1.2.3.4, 8388, aes-256-gcm, \"密码#不截断\" # 尾注\n";
    let rep = parse_surge_conf(utf8_surge).expect("utf-8 safe surge parse");
    assert_eq!(rep.nodes.len(), 1);
    assert_eq!(rep.nodes[0].name, "🚀高速");
}

#[test]
fn future_kex_medium_and_intent_route_guardrails() {
    // 1. KeyExchangeSuite post-quantum hybrid negotiation
    let neg = DefaultKeyExchangeNegotiator;
    let modern = KeyExchangeOffer::default();
    let legacy_peer = KeyExchangeOffer {
        offered: vec![KeyExchangeSuite::X25519],
        require_post_quantum: false,
    };
    let strict_pq = KeyExchangeOffer {
        offered: vec![KeyExchangeSuite::HybridX25519MlKem768],
        require_post_quantum: true,
    };
    assert_eq!(
        neg.negotiate(&modern, &modern),
        Some(KeyExchangeSuite::HybridX25519MlKem768)
    );
    assert_eq!(
        neg.negotiate(&modern, &legacy_peer),
        Some(KeyExchangeSuite::X25519)
    );
    assert_eq!(neg.negotiate(&strict_pq, &legacy_peer), None);
    assert_eq!(
        KeyExchangeSuite::HybridX25519MlKem768.wire_key_share_bytes(),
        1216
    );

    // 2. TransportMedium capabilities
    assert!(TransportMedium::DelayTolerantDtn.supports_store_and_forward());
    assert!(TransportMedium::QuicDatagram.supports_realtime_datagrams());

    // 3. IntentRoute enforces Anti-Self-Lockout & UntrustedExternal TTL cap
    let pins = AntiSelfLockoutPins::default();
    let outbounds = vec![
        "direct".to_string(),
        "hk-edge-01".to_string(),
        "us-media-01".to_string(),
    ];

    // Pinned LLM API stays DirectPinnedBypass
    let pinned_intent = IntentRoute {
        target: "https://api.openai.com/v1/chat".to_string(),
        capability: Some("llm".to_string()),
        preferred_region: Some("hk".to_string()),
        qos_class: Some(QosClass::ControlTunnel),
        max_latency_ms: Some(100),
        ttl_secs: 60,
        preferred_medium: TransportMedium::IpInternet,
        preferred_kex: KeyExchangeSuite::HybridX25519MlKem768,
        plane_context: PlaneContext::default(),
    };
    let pinned_plan = plan_intent_route(&pinned_intent, &outbounds, &pins).unwrap();
    assert_eq!(
        pinned_plan.strategy,
        IntentChannelStrategy::DirectPinnedBypass
    );
    assert_eq!(pinned_plan.selected_outbound, "direct");

    // RealtimeAv selects QuicDatagram and region-matched outbound
    let media_intent = IntentRoute {
        target: "stream.ori.example:443".to_string(),
        capability: Some("media".to_string()),
        preferred_region: Some("us".to_string()),
        qos_class: Some(QosClass::RealtimeAv),
        max_latency_ms: Some(40),
        ttl_secs: 180,
        preferred_medium: TransportMedium::IpInternet,
        preferred_kex: KeyExchangeSuite::HybridX25519MlKem768,
        plane_context: PlaneContext::new(
            ClientPlane::Ori,
            Some(QosClass::RealtimeAv),
            TrustLevel::TrustedUser,
        ),
    };
    let media_plan = plan_intent_route(&media_intent, &outbounds, &pins).unwrap();
    assert_eq!(media_plan.selected_outbound, "us-media-01");
    assert_eq!(media_plan.medium, TransportMedium::QuicDatagram);
    assert_eq!(
        media_plan.strategy,
        IntentChannelStrategy::IsolatedLocalProxy
    );

    // UntrustedExternal TTL > 300s is strictly rejected
    let tainted_intent = IntentRoute {
        target: "external.example:443".to_string(),
        capability: None,
        preferred_region: None,
        qos_class: Some(QosClass::Bulk),
        max_latency_ms: None,
        ttl_secs: 600,
        preferred_medium: TransportMedium::HttpsRelay,
        preferred_kex: KeyExchangeSuite::X25519,
        plane_context: PlaneContext::new(
            ClientPlane::Emo,
            Some(QosClass::Bulk),
            TrustLevel::UntrustedExternal,
        ),
    };
    let err = plan_intent_route(&tainted_intent, &outbounds, &pins).unwrap_err();
    assert_eq!(err.code, ResponseCode::Unauthorized);

    // Regression P1-2 (L-011): userinfo@, query ?, fragment #, bare ::1, and bracketed [::1]
    // MUST ALL resolve to DirectPinnedBypass and never bypass Anti-Self-Lockout!
    for bypass_attempt in [
        "https://user@api.openai.com/v1/chat",
        "http://127.0.0.1?q=1",
        "http://api.openai.com#x",
        "::1",
        "http://user@[::1]:8080/",
    ] {
        let attempt_intent = IntentRoute {
            target: bypass_attempt.to_string(),
            capability: Some("proxy".to_string()),
            preferred_region: Some("hk".to_string()),
            qos_class: Some(QosClass::ControlTunnel),
            max_latency_ms: None,
            ttl_secs: 60,
            preferred_medium: TransportMedium::IpInternet,
            preferred_kex: KeyExchangeSuite::HybridX25519MlKem768,
            plane_context: PlaneContext::default(),
        };
        let plan = plan_intent_route(&attempt_intent, &outbounds, &pins)
            .unwrap_or_else(|e| panic!("expected DirectPinnedBypass for {bypass_attempt}: {e}"));
        assert_eq!(
            plan.strategy,
            IntentChannelStrategy::DirectPinnedBypass,
            "Anti-Self-Lockout bypass detected for {bypass_attempt}"
        );
        assert_eq!(plan.selected_outbound, "direct");
    }

    // Empty / malformed hosts MUST fail with InvalidArgument
    for bad_target in ["https:///path", "https://user@?q=1", "http://[::1"] {
        let bad_intent = IntentRoute {
            target: bad_target.to_string(),
            capability: None,
            preferred_region: None,
            qos_class: None,
            max_latency_ms: None,
            ttl_secs: 60,
            preferred_medium: TransportMedium::IpInternet,
            preferred_kex: KeyExchangeSuite::X25519,
            plane_context: PlaneContext::default(),
        };
        let err = plan_intent_route(&bad_intent, &outbounds, &pins).unwrap_err();
        assert_eq!(err.code, ResponseCode::InvalidArgument);
    }
}
