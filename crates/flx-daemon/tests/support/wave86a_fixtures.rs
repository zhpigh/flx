//! 6-protocol multi-format fixtures (VLESS+Reality, Hysteria2, TUIC, SS2022, Trojan, WireGuard)
//! with dirty/SSRF/secret entries and lossless + redaction assertions for Wave 86A E2E.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_core::{OutboundNode, OutboundProtocol};
use flx_proto::default_dialer_registry;
use serde_json::{Value, json};

pub const SECRET_SUB_TOK: &str = "W86A_SUB_TOKEN_991188";
pub const SECRET_DIRTY_PW: &str = "W86A_DIRTY_PW_774422";
pub const SECRET_HY2_OBFS: &str = "W86A_HY2_OBFS_SECRET_42";
pub const REALITY_PBK: &str = "QkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkI";
pub const REALITY_SID: &str = "a1b2c3d4";
pub const SS2022_PSK: &str = "EREREREREREREREREREREQ==";
pub const WG_PRIV_KEY: &str = "IiIiIiIiIiIiIiIiIiIiIiIiIiIiIiIiIiIiIiIiIiI=";
pub const WG_PEER_PUB: &str = "MzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzMzM=";
pub const WG_PSK: &str = "VVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVVU=";

pub fn pct_encode_url(raw: &str) -> String {
    raw.replace('%', "%25")
        .replace(':', "%3A")
        .replace('/', "%2F")
        .replace('?', "%3F")
        .replace('=', "%3D")
        .replace('&', "%26")
}

pub fn build_all6_clash_yaml(prefix: &str) -> String {
    format!(
        "proxies:\n\
         \x20 - name: {prefix}-vless\n\
         \x20   type: vless\n\
         \x20   server: 198.51.100.11\n\
         \x20   port: 443\n\
         \x20   uuid: 550e8400-e29b-41d4-a716-446655440000\n\
         \x20   flow: xtls-rprx-vision\n\
         \x20   servername: cdn.reality.example\n\
         \x20   client-fingerprint: chrome\n\
         \x20   reality-opts:\n\
         \x20     public-key: {REALITY_PBK}\n\
         \x20     short-id: {REALITY_SID}\n\
         \x20 - name: {prefix}-hy2\n\
         \x20   type: hysteria2\n\
         \x20   server: 198.51.100.12\n\
         \x20   port: 8443\n\
         \x20   password: hy2-pass-w86\n\
         \x20   sni: hy2.edge.example\n\
         \x20   obfs: salamander\n\
         \x20   obfs-password: {SECRET_HY2_OBFS}\n\
         \x20   up: 100\n\
         \x20   down: 200\n\
         \x20 - name: {prefix}-tuic\n\
         \x20   type: tuic\n\
         \x20   server: 198.51.100.13\n\
         \x20   port: 8444\n\
         \x20   uuid: 6ba7b810-9dad-11d1-80b4-00c04fd430c8\n\
         \x20   password: tuic-pass-w86\n\
         \x20   sni: tuic.edge.example\n\
         \x20   congestion-controller: bbr\n\
         \x20   udp-relay-mode: native\n\
         \x20   alpn:\n\
         \x20     - h3\n\
         \x20 - name: {prefix}-ss2022\n\
         \x20   type: ss\n\
         \x20   server: 198.51.100.14\n\
         \x20   port: 8388\n\
         \x20   cipher: 2022-blake3-aes-128-gcm\n\
         \x20   password: \"{SS2022_PSK}\"\n\
         \x20 - name: {prefix}-trojan\n\
         \x20   type: trojan\n\
         \x20   server: 198.51.100.15\n\
         \x20   port: 443\n\
         \x20   password: trojan-pass-w86\n\
         \x20   sni: trojan.edge.example\n\
         \x20   alpn:\n\
         \x20     - h2\n\
         \x20     - http/1.1\n\
         \x20 - name: {prefix}-wg\n\
         \x20   type: wireguard\n\
         \x20   server: 198.51.100.16\n\
         \x20   port: 51820\n\
         \x20   ip: 10.77.0.2/32\n\
         \x20   private-key: \"{WG_PRIV_KEY}\"\n\
         \x20   public-key: \"{WG_PEER_PUB}\"\n\
         \x20   preshared-key: \"{WG_PSK}\"\n\
         \x20   mtu: 1420\n\
         \x20 - name: \"https://leak.test/?token={SECRET_DIRTY_PW}\"\n\
         \x20   type: bogus_unknown_proto\n\
         \x20   server: 198.51.100.99\n\
         \x20   port: 443\n\
         \x20   password: {SECRET_DIRTY_PW}\n\
         \x20 - name: \"ssrf-meta-node\"\n\
         \x20   type: trojan\n\
         \x20   server: 169.254.169.254\n\
         \x20   port: 443\n\
         \x20   password: {SECRET_DIRTY_PW}\n"
    )
}

pub fn build_all6_singbox_json(prefix: &str) -> String {
    json!({
        "outbounds": [
            {
                "tag": format!("{prefix}-vless"), "type": "vless",
                "server": "198.51.100.21", "server_port": 443,
                "uuid": "550e8400-e29b-41d4-a716-446655440000", "flow": "xtls-rprx-vision",
                "tls": {
                    "enabled": true, "server_name": "cdn.reality.example",
                    "utls": { "fingerprint": "chrome" },
                    "reality": { "enabled": true, "public_key": REALITY_PBK, "short_id": REALITY_SID }
                }
            },
            {
                "tag": format!("{prefix}-hy2"), "type": "hysteria2",
                "server": "198.51.100.22", "server_port": 8443, "password": "hy2-pass-w86",
                "up_mbps": 100, "down_mbps": 200,
                "obfs": { "type": "salamander", "password": SECRET_HY2_OBFS },
                "tls": { "enabled": true, "server_name": "hy2.edge.example" }
            },
            {
                "tag": format!("{prefix}-tuic"), "type": "tuic",
                "server": "198.51.100.23", "server_port": 8444,
                "uuid": "6ba7b810-9dad-11d1-80b4-00c04fd430c8", "password": "tuic-pass-w86",
                "congestion_control": "bbr", "udp_relay_mode": "native",
                "tls": { "enabled": true, "server_name": "tuic.edge.example", "alpn": ["h3"] }
            },
            {
                "tag": format!("{prefix}-ss2022"), "type": "shadowsocks",
                "server": "198.51.100.24", "server_port": 8388,
                "method": "2022-blake3-aes-128-gcm", "password": SS2022_PSK
            },
            {
                "tag": format!("{prefix}-trojan"), "type": "trojan",
                "server": "198.51.100.25", "server_port": 443, "password": "trojan-pass-w86",
                "tls": { "enabled": true, "server_name": "trojan.edge.example", "alpn": ["h2", "http/1.1"] }
            },
            {
                "tag": format!("{prefix}-wg"), "type": "wireguard",
                "server": "198.51.100.26", "server_port": 51820,
                "local_address": ["10.77.0.2/32"], "private_key": WG_PRIV_KEY,
                "peer_public_key": WG_PEER_PUB, "pre_shared_key": WG_PSK, "mtu": 1420
            },
            {
                "tag": format!("bad-port?token={SECRET_DIRTY_PW}"), "type": "trojan",
                "server": "198.51.100.99", "server_port": 0, "password": SECRET_DIRTY_PW
            },
            {
                "tag": "ssrf-sb-entry", "type": "vless",
                "server": "169.254.169.254", "server_port": 443,
                "uuid": "550e8400-e29b-41d4-a716-446655440000"
            }
        ]
    })
    .to_string()
}

pub fn build_all6_uri_lines(prefix: &str) -> String {
    let ss_user = STANDARD.encode(format!("2022-blake3-aes-128-gcm:{SS2022_PSK}"));
    let wg_priv = WG_PRIV_KEY.replace('=', "%3D");
    let wg_pub = WG_PEER_PUB.replace('=', "%3D");
    let wg_psk = WG_PSK.replace('=', "%3D");
    format!(
        "vless://550e8400-e29b-41d4-a716-446655440000@198.51.100.31:443?security=reality&sni=cdn.reality.example&fp=chrome&pbk={REALITY_PBK}&sid={REALITY_SID}&flow=xtls-rprx-vision#{prefix}-vless\n\
         hysteria2://hy2-pass-w86@198.51.100.32:8443?sni=hy2.edge.example&obfs=salamander&obfs-password={SECRET_HY2_OBFS}#{prefix}-hy2\n\
         tuic://6ba7b810-9dad-11d1-80b4-00c04fd430c8:tuic-pass-w86@198.51.100.33:8444?sni=tuic.edge.example&congestion_control=bbr&udp_relay_mode=native&alpn=h3#{prefix}-tuic\n\
         ss://{ss_user}@198.51.100.34:8388#{prefix}-ss2022\n\
         trojan://trojan-pass-w86@198.51.100.35:443?sni=trojan.edge.example&alpn=h2,http/1.1#{prefix}-trojan\n\
         wireguard://{wg_priv}@198.51.100.36:51820?publickey={wg_pub}&pre_shared_key={wg_psk}&address=10.77.0.2/32&mtu=1420#{prefix}-wg\n\
         evilproto://{SECRET_DIRTY_PW}@198.51.100.99:443?token={SECRET_DIRTY_PW}#dirty-scheme\n\
         trojan://{SECRET_DIRTY_PW}@169.254.169.254:443?sni=meta.internal#dirty-ssrf\n"
    )
}

pub fn assert_all6_nodes_intact(nodes: &[OutboundNode], prefix: &str) {
    let reg = default_dialer_registry();
    let get = |s: &str| {
        let name = format!("{prefix}-{s}");
        nodes
            .iter()
            .find(|n| n.name == name)
            .unwrap_or_else(|| panic!("missing imported node {name}"))
    };
    fn opt<'a>(n: &'a OutboundNode, k: &str) -> Option<&'a str> {
        n.transport_options.get(k).map(String::as_str)
    }

    let vless = get("vless");
    assert_eq!(vless.protocol, OutboundProtocol::Vless);
    assert_eq!(opt(vless, "sni"), Some("cdn.reality.example"));
    assert_eq!(opt(vless, "pbk"), Some(REALITY_PBK));
    assert_eq!(opt(vless, "sid"), Some(REALITY_SID));
    assert_eq!(opt(vless, "flow"), Some("xtls-rprx-vision"));
    assert_eq!(opt(vless, "reality"), Some("true"));

    let hy2 = get("hy2");
    assert_eq!(hy2.protocol, OutboundProtocol::Hysteria2);
    assert_eq!(opt(hy2, "sni"), Some("hy2.edge.example"));
    assert_eq!(opt(hy2, "obfs"), Some("salamander"));
    assert_eq!(opt(hy2, "obfs_password"), Some(SECRET_HY2_OBFS));

    let tuic = get("tuic");
    assert_eq!(tuic.protocol, OutboundProtocol::Tuic);
    assert_eq!(opt(tuic, "sni"), Some("tuic.edge.example"));
    assert_eq!(opt(tuic, "congestion_control"), Some("bbr"));
    assert_eq!(opt(tuic, "udp_relay_mode"), Some("native"));

    let ss2022 = get("ss2022");
    assert_eq!(ss2022.protocol, OutboundProtocol::Shadowsocks2022);
    assert_eq!(opt(ss2022, "cipher"), Some("2022-blake3-aes-128-gcm"));
    assert_eq!(ss2022.credential_ref.as_deref(), Some(SS2022_PSK));

    let trojan = get("trojan");
    assert_eq!(trojan.protocol, OutboundProtocol::Trojan);
    assert_eq!(opt(trojan, "sni"), Some("trojan.edge.example"));
    assert_eq!(opt(trojan, "tls"), Some("true"));

    let wg = get("wg");
    assert_eq!(wg.protocol, OutboundProtocol::WireGuard);
    assert_eq!(wg.credential_ref.as_deref(), Some(WG_PRIV_KEY));
    assert_eq!(opt(wg, "peer_public_key"), Some(WG_PEER_PUB));
    assert_eq!(opt(wg, "preshared_key"), Some(WG_PSK));
    assert_eq!(opt(wg, "local_address"), Some("10.77.0.2/32"));
    assert_eq!(opt(wg, "mtu"), Some("1420"));

    for n in [vless, hy2, tuic, ss2022, trojan, wg] {
        let dialer = reg
            .resolve_for_node(n)
            .unwrap_or_else(|| panic!("no dialer registered for {}", n.name));
        let built = dialer.build(n);
        assert!(
            built.is_ok(),
            "dialer build failed for {}: {:?}",
            n.name,
            built.err()
        );
    }
}

pub fn assert_zero_secret_leak(val: &Value) {
    let raw = serde_json::to_string(val).unwrap();
    for secret in [
        SECRET_SUB_TOK,
        SECRET_DIRTY_PW,
        SECRET_HY2_OBFS,
        SS2022_PSK,
        WG_PRIV_KEY,
        WG_PSK,
    ] {
        assert!(!raw.contains(secret), "secret '{secret}' leaked in output");
    }
}
