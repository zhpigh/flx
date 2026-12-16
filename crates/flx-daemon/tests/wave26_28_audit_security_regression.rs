//! Wave 26–28 security audit zero-mock negative regression suite (`flx-daemon`):
//! - P0-1: Trailing-dot FQDN `curl --resolve` pinning normalization + IPv4-compat/NAT64 SSRF blocks
//! - P1-1: Intermediate directory symlink escape refusal in `proxy-providers` & `rule-providers`

use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::config::clash_providers::{
    ClashProxyProvider, ClashRuleProvider, ProviderSourceType, RuleProviderBehavior,
};
use flx_daemon::{
    fetch_and_cache_proxy_provider, fetch_and_cache_rule_provider, fetch_bytes_hardened,
};
use flx_i18n::ResponseCode;
use flx_proto::BootstrapResolver;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket};

fn make_temp_dir(tag: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("flx-sec-d-{tag}-{}-{nanos}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Real local UDP DNS responder returning a single A record (`127.0.0.1`) for any A query.
async fn spawn_udp_dns_a_server(answer_ip: Ipv4Addr) -> SocketAddr {
    let sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let addr = sock.local_addr().unwrap();
    tokio::spawn(async move {
        let mut buf = [0u8; 512];
        for _ in 0..8 {
            let Ok((n, peer)) = sock.recv_from(&mut buf).await else {
                break;
            };
            if n < 12 {
                continue;
            }
            // Find end of QNAME
            let mut pos = 12usize;
            while pos < n && buf[pos] != 0 {
                pos += 1 + (buf[pos] as usize);
            }
            if pos + 5 > n {
                continue;
            }
            let q_end = pos + 5;
            let qtype = u16::from_be_bytes([buf[pos + 1], buf[pos + 2]]);
            let mut resp = Vec::with_capacity(q_end + 16);
            resp.extend_from_slice(&buf[0..2]); // TxID
            resp.extend_from_slice(&[0x81, 0x80]); // QR=1, RD=1, RA=1, NOERROR
            resp.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT=1
            let ancount: u16 = if qtype == 1 { 1 } else { 0 };
            resp.extend_from_slice(&ancount.to_be_bytes());
            resp.extend_from_slice(&0u16.to_be_bytes());
            resp.extend_from_slice(&0u16.to_be_bytes());
            resp.extend_from_slice(&buf[12..q_end]);
            if qtype == 1 {
                resp.extend_from_slice(&[0xC0, 0x0C]); // ptr to QNAME
                resp.extend_from_slice(&1u16.to_be_bytes()); // TYPE A
                resp.extend_from_slice(&1u16.to_be_bytes()); // CLASS IN
                resp.extend_from_slice(&60u32.to_be_bytes()); // TTL
                resp.extend_from_slice(&4u16.to_be_bytes()); // RDLENGTH
                resp.extend_from_slice(&answer_ip.octets());
            }
            let _ = sock.send_to(&resp, peer).await;
        }
    });
    addr
}

async fn spawn_http_ok(body: Arc<Vec<u8>>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        for _ in 0..4 {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let body = Arc::clone(&body);
            tokio::spawn(async move {
                let mut req = [0u8; 1024];
                let _ = tokio::time::timeout(Duration::from_secs(2), sock.read(&mut req)).await;
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = sock.write_all(hdr.as_bytes()).await;
                let _ = sock.write_all(&body).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    addr
}

#[tokio::test]
async fn p0_1_trailing_dot_url_normalizes_for_curl_resolve_and_blocks_ssrf() {
    let resolver_default = BootstrapResolver::global();

    // 1. Trailing-dot localhost and IPv4-compat/NAT64 IPv6 literals MUST be blocked when allow_loopback=false
    for bad_url in [
        "http://localhost./sub",
        "http://sub.localhost./sub",
        "http://127.0.0.1./sub",
        "http://[::127.0.0.1]/sub",
        "http://[::169.254.169.254]/latest/meta-data/",
        "http://[64:ff9b::127.0.0.1]/sub",
        "http://[64:ff9b:1::10.0.0.1]/sub",
        "http://bad..host.example/sub",
    ] {
        let err = fetch_bytes_hardened(bad_url, 4096, 3, false, &resolver_default)
            .await
            .unwrap_err();
        assert_eq!(
            err.code,
            ResponseCode::InvalidArgument,
            "SSRF/trailing-dot/NAT64 URL MUST be rejected: {bad_url}"
        );
    }

    // 2. Real zero-mock curl --resolve pinning test with trailing-dot FQDN:
    //    `pinned.audit.invalid.` does NOT exist in OS DNS; curl ONLY succeeds if the URL
    //    passed to `curl -K -` had its trailing dot stripped to match `--resolve pinned.audit.invalid:<port>:127.0.0.1`.
    let dns_addr = spawn_udp_dns_a_server(Ipv4Addr::new(198, 51, 100, 1)).await;
    let http_addr = spawn_http_ok(Arc::new(b"pinned-ok".to_vec())).await;
    let custom_resolver = BootstrapResolver::with_servers(vec![dns_addr]);
    custom_resolver.record_success("pinned.audit.invalid", IpAddr::V4(Ipv4Addr::LOCALHOST));
    let url_with_dot = format!("http://pinned.audit.invalid.:{}/sub", http_addr.port());
    let fetched = fetch_bytes_hardened(&url_with_dot, 4096, 5, true, &custom_resolver)
        .await
        .expect("normalized trailing-dot URL must match curl --resolve pin");
    assert_eq!(fetched.initial_host, "pinned.audit.invalid");
    assert_eq!(fetched.body, b"pinned-ok");
    assert_eq!(http_addr.ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
}

#[cfg(unix)]
#[tokio::test]
async fn p1_1_provider_intermediate_dir_symlink_escape_rejected_on_read_and_write() {
    use std::os::unix::fs::symlink;

    let cache_dir = make_temp_dir("prov-cache");
    let outside_dir = make_temp_dir("prov-outside");
    let secret_file = outside_dir.join("secret-rules.yaml");
    fs::write(&secret_file, "payload:\n  - 'leaked.example'\n").unwrap();

    // Plant intermediate directory symlink inside cache_dir pointing outside sandbox!
    let link_sub = cache_dir.join("sub");
    symlink(&outside_dir, &link_sub).unwrap();

    let resolver = BootstrapResolver::global();

    // 1. Negative control: `type: file` read through intermediate symlink MUST be rejected
    let file_rp = ClashRuleProvider {
        name: "symlink-read".into(),
        source_type: ProviderSourceType::File,
        behavior: RuleProviderBehavior::Domain,
        url: None,
        path: Some("sub/secret-rules.yaml".into()),
        interval_secs: 3600,
    };
    assert!(
        fetch_and_cache_rule_provider(&file_rp, "DIRECT", &cache_dir, 3, false, &resolver)
            .await
            .is_err(),
        "file provider MUST refuse intermediate directory symlink escape"
    );

    // 2. Negative control: `type: http` cache write through intermediate symlink MUST be rejected
    let http_addr = spawn_http_ok(Arc::new(
        b"proxies:\n  - { name: 'n1', type: vless, server: 198.51.100.1, port: 443, uuid: 11111111-1111-1111-1111-111111111111 }\n"
            .to_vec(),
    ))
    .await;
    let http_pp = ClashProxyProvider {
        name: "symlink-write".into(),
        source_type: ProviderSourceType::Http,
        url: Some(format!("http://{http_addr}/p.yaml")),
        path: Some("sub/escaped.yaml".into()),
        interval_secs: 3600,
        health_check_url: None,
        health_check_interval_secs: None,
    };
    assert!(
        fetch_and_cache_proxy_provider(&http_pp, &cache_dir, 3, true, &resolver)
            .await
            .is_err(),
        "http provider MUST refuse writing cache through intermediate directory symlink"
    );
    assert!(
        !outside_dir.join("escaped.yaml").exists(),
        "no file may be written outside sandbox"
    );

    let _ = fs::remove_dir_all(&cache_dir);
    let _ = fs::remove_dir_all(&outside_dir);
}
