//! Wave 39 zero-mock tests for unified 5-format subscription auto-detector & security guards.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_core::config::OutboundProtocol;
use flx_core::subscription::{
    MAX_SUBSCRIPTION_PAYLOAD_BYTES, SubscriptionFormat, detect_subscription_format,
    import_subscription_auto,
};

#[test]
fn singbox_json_parses_all_8_protocols_rules_groups_and_filters_info_nodes() {
    let payload = r#"{
        "outbounds": [
            { "type": "direct", "tag": "direct" },
            { "type": "block", "tag": "block" },
            {
                "type": "selector",
                "tag": "Proxy",
                "outbounds": ["SB-VLESS-Reality", "SB-Hy2"]
            },
            {
                "type": "vless",
                "tag": "SB-VLESS-Reality",
                "server": "198.51.100.10",
                "server_port": 443,
                "uuid": "550e8400-e29b-41d4-a716-446655440000",
                "flow": "xtls-rprx-vision",
                "tls": {
                    "enabled": true,
                    "server_name": "www.microsoft.com",
                    "utls": { "enabled": true, "fingerprint": "chrome" },
                    "reality": { "enabled": true, "public_key": "PUBKEY123", "short_id": "abcd" }
                }
            },
            {
                "type": "vmess",
                "tag": "SB-VMess-WS",
                "server": "vmess.example.com",
                "server_port": 443,
                "uuid": "11111111-2222-3333-4444-555555555555",
                "security": "auto",
                "alter_id": 0,
                "transport": { "type": "ws", "path": "/vm", "headers": { "Host": "cdn.example.com" } }
            },
            {
                "type": "trojan",
                "tag": "SB-Trojan",
                "server": "trojan.example.com",
                "server_port": 443,
                "password": "trojan-secret-password",
                "tls": { "enabled": true, "server_name": "trojan.example.com" }
            },
            {
                "type": "shadowsocks",
                "tag": "SB-SS2022",
                "server": "ss.example.com",
                "server_port": 8388,
                "method": "2022-blake3-aes-256-gcm",
                "password": "ss2022-secret-password"
            },
            {
                "type": "hysteria2",
                "tag": "SB-Hy2",
                "server": "hy2.example.com",
                "server_port": 443,
                "password": "hy2-secret-password",
                "up_mbps": 100,
                "down_mbps": 500,
                "tls": { "enabled": true, "server_name": "hy2.example.com", "alpn": ["h3"] }
            },
            {
                "type": "tuic",
                "tag": "SB-TUIC",
                "server": "tuic.example.com",
                "server_port": 8443,
                "uuid": "22222222-3333-4444-5555-666666666666",
                "password": "tuic-secret-password",
                "congestion_control": "bbr",
                "udp_relay_mode": "native"
            },
            {
                "type": "wireguard",
                "tag": "SB-WG",
                "server": "203.0.113.42",
                "server_port": 51820,
                "private_key": "WG_SUPER_SECRET_PRIVATE_KEY",
                "peer_public_key": "WG_PUBLIC_KEY_XYZ",
                "local_address": ["10.66.0.2/32"],
                "mtu": 1408,
                "reserved": [1, 2, 3]
            },
            {
                "type": "anytls",
                "tag": "SB-AnyTLS",
                "server": "anytls.example.com",
                "server_port": 443,
                "password": "anytls-secret-password",
                "idle_session_check_interval": "30s",
                "min_idle_session": 2,
                "tls": { "enabled": true, "server_name": "anytls.example.com" }
            },
            {
                "type": "shadowsocks",
                "tag": "Traffic Reset: 28 Days Left",
                "server": "127.0.0.53",
                "server_port": 8388,
                "method": "aes-256-gcm",
                "password": "dummy"
            }
        ],
        "route": {
            "rules": [
                { "domain_suffix": ["openai.com", "claude.ai"], "outbound": "SB-VLESS-Reality" },
                { "ip_cidr": ["198.51.100.0/24", "2001:db8::/32"], "outbound": "direct" },
                { "geosite": "cn", "outbound": "direct" },
                { "port": [443, 8443], "outbound": "Proxy" }
            ],
            "final": "Proxy"
        }
    }"#;

    assert_eq!(
        detect_subscription_format(payload),
        Some(SubscriptionFormat::SingboxJson)
    );
    let res = import_subscription_auto(payload).expect("sing-box JSON import must succeed");
    assert_eq!(res.format, SubscriptionFormat::SingboxJson);
    assert_eq!(res.nodes.len(), 8);
    assert_eq!(res.filtered_info_count, 1);
    assert_eq!(
        res.info_metadata.banners,
        vec!["Traffic Reset: 28 Days Left"]
    );
    assert!(res.info_metadata.traffic_hint.is_some());
    assert_eq!(res.proxy_groups.len(), 1);
    assert_eq!(res.proxy_groups[0].name, "Proxy");

    let protos: Vec<OutboundProtocol> = res.nodes.iter().map(|n| n.protocol).collect();
    assert_eq!(
        protos,
        vec![
            OutboundProtocol::Vless,
            OutboundProtocol::Vmess,
            OutboundProtocol::Trojan,
            OutboundProtocol::Shadowsocks2022,
            OutboundProtocol::Hysteria2,
            OutboundProtocol::Tuic,
            OutboundProtocol::WireGuard,
            OutboundProtocol::AnyTls,
        ]
    );
    assert_eq!(res.rules.len(), 8);
    let compiled = res.to_route_rules();
    assert_eq!(compiled.len(), 8);

    // Zero plaintext secret leakage when serialized
    let serialized = serde_json::to_string(&res).unwrap();
    assert!(!serialized.contains("WG_SUPER_SECRET_PRIVATE_KEY"));
    assert!(!serialized.contains("anytls-secret-password"));
    assert!(!serialized.contains("tuic-secret-password"));
}

#[test]
fn surge_shadowrocket_sip008_clash_and_uri_bundle_auto_detect_and_filter_info() {
    // 1. Shadowrocket / Surge .conf INI
    let surge = "\u{FEFF}[General]\nbypass-system = true\n\n[Proxy]\n\
        SR-AnyTLS = anytls, anytls.example.com, 443, password=sr-pw, sni=anytls.example.com, protocol_plugin=evil\n\
        SR-Hy2 = hysteria2, 198.51.100.22, 443, password=hy2-pw, sni=hy2.example.com\n\
        剩余流量：88.5 GB = ss, 127.0.0.53, 8388, encrypt-method=aes-256-gcm, password=x\n\n\
        [Proxy Group]\nAuto = url-test, SR-AnyTLS, SR-Hy2, url=http://www.gstatic.com/generate_204\n\n\
        [Rule]\nDOMAIN-SUFFIX,github.com,Auto\nFINAL,DIRECT\n";
    assert_eq!(
        detect_subscription_format(surge),
        Some(SubscriptionFormat::ShadowrocketSurgeIni)
    );
    let sr = import_subscription_auto(surge).expect("surge/shadowrocket import");
    assert_eq!(sr.format, SubscriptionFormat::ShadowrocketSurgeIni);
    assert_eq!(sr.nodes.len(), 2);
    assert_eq!(sr.nodes[0].protocol, OutboundProtocol::AnyTls);
    assert!(
        !sr.nodes[0]
            .transport_options
            .contains_key("protocol_plugin")
    );
    assert_eq!(sr.proxy_groups.len(), 1);
    assert_eq!(sr.rules.len(), 2);
    assert_eq!(sr.filtered_info_count, 1);
    assert_eq!(sr.info_metadata.banners, vec!["剩余流量：88.5 GB"]);

    // 2. SIP008 JSON
    let sip008 = r#"{
        "version": 1,
        "bytes_used": 1073741824,
        "bytes_remaining": 9663676416,
        "servers": [
            {
                "id": "srv-1",
                "remarks": "HK-SIP008",
                "server": "hk-ss.example.com",
                "server_port": 8388,
                "password": "sip008-secret-pw",
                "method": "aes-256-gcm",
                "plugin": "v2ray-plugin",
                "plugin_opts": "tls;host=hk-ss.example.com"
            },
            {
                "id": "srv-2",
                "remarks": "JP-SS2022",
                "server": "198.51.100.88",
                "server_port": 9443,
                "password": "sip008-2022-secret",
                "method": "2022-blake3-chacha20-poly1305"
            },
            {
                "id": "info-1",
                "remarks": "过期时间：2027-06-01",
                "server": "0.0.0.0",
                "server_port": 8388,
                "password": "x",
                "method": "aes-256-gcm"
            }
        ]
    }"#;
    assert_eq!(
        detect_subscription_format(sip008),
        Some(SubscriptionFormat::Sip008Json)
    );
    let sip = import_subscription_auto(sip008).expect("SIP008 import");
    assert_eq!(sip.format, SubscriptionFormat::Sip008Json);
    assert_eq!(sip.nodes.len(), 2);
    assert_eq!(sip.nodes[0].protocol, OutboundProtocol::Shadowsocks);
    assert_eq!(sip.nodes[1].protocol, OutboundProtocol::Shadowsocks2022);
    assert_eq!(sip.filtered_info_count, 1);
    assert_eq!(sip.info_metadata.bytes_used, Some(1_073_741_824));
    assert_eq!(sip.info_metadata.bytes_remaining, Some(9_663_676_416));
    assert_eq!(
        sip.info_metadata.expire_hint.as_deref(),
        Some("过期时间：2027-06-01")
    );
    assert!(
        !serde_json::to_string(&sip)
            .unwrap()
            .contains("sip008-secret-pw")
    );

    // 3. Clash / Mihomo YAML (100% backward compatible + info filtering + direct/reject skip)
    let clash = "proxies:\n\
        - { name: \"direct\", type: ss, server: 198.51.100.1, port: 8388, cipher: aes-256-gcm, password: x }\n\
        - { name: \"Expire Date: 2027/01/13\", type: ss, server: 127.0.0.53, port: 8388, cipher: aes-256-gcm, password: x }\n\
        - { name: \"Clash-SG-01\", type: trojan, server: sg.example.com, port: 443, password: pw1 }\n\
        rules:\n\
        - DOMAIN-SUFFIX,example.org,Clash-SG-01\n\
        - MATCH,DIRECT\n";
    let cl = import_subscription_auto(clash).expect("Clash YAML import");
    assert_eq!(cl.format, SubscriptionFormat::ClashYaml);
    assert_eq!(cl.nodes.len(), 1);
    assert_eq!(cl.nodes[0].name, "Clash-SG-01");
    assert_eq!(cl.skipped_count, 1);
    assert_eq!(cl.filtered_info_count, 1);
    assert_eq!(cl.rules.len(), 2);

    // 4. Base64-encoded URI bundle & Base64-encoded SIP008 JSON
    let uri_raw = "\
        vless://550e8400-e29b-41d4-a716-446655440000@edge.example.com:443?security=reality&sni=edge.example.com&pbk=PK#URI-VLESS\n\
        hysteria2://pw@hy2.example.com:443?sni=hy2.example.com#URI-Hy2\n\
        trojan://pw@127.0.0.53:443#26.59%20GB%20%7C%20200%20GB\n";
    let b64_uris = STANDARD.encode(uri_raw);
    assert_eq!(
        detect_subscription_format(&b64_uris),
        Some(SubscriptionFormat::UriBundle)
    );
    let ur = import_subscription_auto(&b64_uris).expect("Base64 URI import");
    assert_eq!(ur.format, SubscriptionFormat::UriBundle);
    assert_eq!(ur.nodes.len(), 2);
    assert_eq!(ur.filtered_info_count, 1);
    assert!(ur.info_metadata.traffic_hint.is_some());

    let b64_sip008 = STANDARD.encode(sip008);
    assert_eq!(
        detect_subscription_format(&b64_sip008),
        Some(SubscriptionFormat::Sip008Json)
    );
    let b64_sip = import_subscription_auto(&b64_sip008).expect("Base64-wrapped SIP008 import");
    assert_eq!(b64_sip.format, SubscriptionFormat::Sip008Json);
    assert_eq!(b64_sip.nodes.len(), 2);
}

#[test]
fn negative_controls_reject_oversized_malformed_control_chars_and_ssrf_hosts() {
    // 1. Oversized payload (> 1 MiB) rejected before parsing
    let huge = "a".repeat(MAX_SUBSCRIPTION_PAYLOAD_BYTES + 1);
    assert!(import_subscription_auto(&huge).is_err());

    // 2. NUL byte & control chars rejected across formats
    let nul_payload = "vless://uuid@edge.example.com:443#Node\0Bad";
    assert!(import_subscription_auto(nul_payload).is_err());
    let crlf_sip008 = r#"{"version":1,"servers":[{"remarks":"Bad\r\nHeader","server":"edge.example.com","server_port":443,"method":"aes-256-gcm","password":"pw"}]}"#;
    assert!(import_subscription_auto(crlf_sip008).is_err());
    let ctrl_host_sb = r#"{"outbounds":[{"type":"trojan","tag":"T1","server":"edge.example.com\tbad","server_port":443,"password":"pw"}]}"#;
    assert!(import_subscription_auto(ctrl_host_sb).is_err());

    // 3. SSRF non-global IPv6 (reusing is_non_global_ipv6) & IPv4 & localhost & obfuscated numeric hosts
    let ssrf_hosts = [
        "::1",
        "fc00::1",
        "fe80::1",
        "fe80::1%eth0",
        "64:ff9b::127.0.0.1",
        "64:ff9b:1::10.0.0.1",
        "::ffff:127.0.0.1",
        "::ffff:0:10.0.0.1",
        "2001:db8::1",
        "127.0.0.1",
        "10.0.0.1",
        "172.16.0.5",
        "192.168.1.1",
        "169.254.169.254",
        "100.64.0.1",
        "198.18.0.5",
        "0.0.0.0",
        "localhost",
        "api.localhost.",
        "0x7f000001",
        "2130706433",
        "evil.example.com/smuggle",
        "user@evil.example.com",
    ];
    for host in ssrf_hosts {
        let sb = format!(
            r#"{{"outbounds":[{{"type":"trojan","tag":"SSRF-Node","server":"{host}","server_port":443,"password":"pw"}}]}}"#
        );
        assert!(
            import_subscription_auto(&sb).is_err(),
            "SSRF host '{host}' MUST be rejected"
        );
    }

    // 4. Malformed / duplicate-key JSON rejected fail-closed
    let dup_key = r#"{"version":1,"servers":[{"server":"edge.example.com","server":"127.0.0.1","server_port":443,"method":"aes-256-gcm","password":"pw"}]}"#;
    assert!(import_subscription_auto(dup_key).is_err());
    assert!(import_subscription_auto("not a valid subscription at all").is_err());
}
