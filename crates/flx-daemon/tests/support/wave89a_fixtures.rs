//! Clash / Mihomo YAML fixtures & loop negative-control corpus for Wave 89A E2E tests.

use std::net::SocketAddr;

pub const SECRET_QUERY_TOKEN: &str = "W89A_SUPER_SECRET_TOKEN_999";

pub const PROXY_PROVIDER_V1: &str = "\
proxies:
  - { name: \"prov-hk-v1\", type: vless, server: 198.51.100.11, port: 443, uuid: 11111111-1111-1111-1111-111111111111 }
  - { name: \"dirty-zero-port\", type: trojan, server: 198.51.100.12, port: 0, password: SECRET_BAD_PORT }
  - { name: \"dirty-ssrf\", type: trojan, server: 169.254.169.254, port: 443, password: SECRET_SSRF }
  - { name: \"dirty-proto\", type: bogus_proto, server: 198.51.100.13, port: 443 }
  - { name: \"https://leak.example/?token=W89A_NODE_SECRET\", type: trojan, server: 198.51.100.14, port: 0, password: pw }
";

pub const PROXY_PROVIDER_V2: &str = "\
proxies:
  - { name: \"prov-hk-v1\", type: vless, server: 198.51.100.11, port: 443, uuid: 11111111-1111-1111-1111-111111111111 }
  - { name: \"prov-tw-v2\", type: trojan, server: 198.51.100.22, port: 443, password: SECRET_TW_V2 }
";

pub const RULES_PROVIDER_V1: &str = "payload:\n  - '+.ad-v1.test'\n";
pub const RULES_PROVIDER_V2: &str = "payload:\n  - '+.ad-v1.test'\n  - '+.ad-v2.test'\n";

pub const BAD_DIALER_CONFIGS: &[&str] = &[
    "proxies:\n  - { name: 'A', type: socks5, server: 198.51.100.1, port: 1080, dialer-proxy: 'A' }\n",
    "proxies:\n  - { name: 'A', type: socks5, server: 198.51.100.1, port: 1080, dialer-proxy: 'B' }\n  - { name: 'B', type: socks5, server: 198.51.100.2, port: 1080, dialer-proxy: 'A' }\n",
    "proxies:\n  - { name: 'A', type: socks5, server: 198.51.100.1, port: 1080, dialer-proxy: 'G' }\nproxy-groups:\n  - { name: 'G', type: select, proxies: [A] }\n",
    "proxies:\n  - { name: 'A', type: socks5, server: 198.51.100.1, port: 1080, dialer-proxy: 'ghost' }\n",
    "proxies:\n  - { name: 'h5', type: socks5, server: 198.51.100.5, port: 1080 }\n  - { name: 'h4', type: socks5, server: 198.51.100.4, port: 1080, dialer-proxy: 'h5' }\n  - { name: 'h3', type: socks5, server: 198.51.100.3, port: 1080, dialer-proxy: 'h4' }\n  - { name: 'h2', type: socks5, server: 198.51.100.2, port: 1080, dialer-proxy: 'h3' }\n  - { name: 'h1', type: socks5, server: 198.51.100.1, port: 1080, dialer-proxy: 'h2' }\n  - { name: 'exit', type: vless, server: 198.51.100.9, port: 443, uuid: u1, dialer-proxy: 'h1' }\n",
];

pub fn provider_clash_yaml(srv_addr: SocketAddr) -> String {
    format!(
        r#"
proxies:
  - {{ name: "base-jp", type: vless, server: 198.51.100.1, port: 443, uuid: 22222222-2222-2222-2222-222222222222 }}
proxy-groups:
  - name: "AUTO"
    type: url-test
    interval: 120
    tolerance: 50
    proxies: [base-jp]
    use: [airport-main]
proxy-providers:
  airport-main:
    type: http
    url: "http://{srv_addr}/proxies.yaml?token={SECRET_QUERY_TOKEN}"
    path: ./providers/airport-main.yaml
    interval: 60
    health-check:
      enable: true
      url: https://www.gstatic.com/generate_204
      interval: 300
rule-providers:
  ads-block:
    type: http
    behavior: domain
    url: "http://{srv_addr}/rules.yaml?token={SECRET_QUERY_TOKEN}"
    path: ./rules/ads-block.yaml
    interval: 60
rules:
  - RULE-SET,ads-block,REJECT
  - MATCH,base-jp
"#
    )
}

pub fn multihop_clash_yaml(hop1_port: u16, hop2_port: u16, echo_port: u16) -> String {
    format!(
        r#"
proxies:
  - {{ name: "hop-entry", type: socks5, server: localhost, port: {hop1_port} }}
  - {{ name: "hop-relay", type: http, server: "::1", port: {hop2_port}, dialer-proxy: "hop-entry" }}
  - {{ name: "exit-app", type: vless, server: 127.0.0.1, port: {echo_port}, uuid: 11111111-2222-3333-4444-555555555555, dialer-proxy: "hop-relay" }}
"#
    )
}

pub fn probe_groups_clash_yaml(p1: u16, p2: u16, p3: u16) -> String {
    format!(
        r#"
proxies:
  - {{ name: "node-a", type: trojan, server: 127.0.0.1, port: {p1}, password: pw1 }}
  - {{ name: "node-b", type: trojan, server: 127.0.0.1, port: {p2}, password: pw2 }}
  - {{ name: "node-c", type: trojan, server: 127.0.0.1, port: {p3}, password: pw3 }}
proxy-groups:
  - {{ name: "AUTO", type: url-test, url: "https://www.gstatic.com/generate_204", interval: 60, tolerance: 50, proxies: [node-a, node-b, node-c] }}
  - {{ name: "FB", type: fallback, interval: 60, proxies: [node-a, node-b, node-c] }}
  - {{ name: "LB-RR", type: load-balance, strategy: round-robin, proxies: [node-a, node-b, node-c] }}
  - {{ name: "LB-CH", type: load-balance, strategy: consistent-hashing, proxies: [node-a, node-b, node-c] }}
"#
    )
}
