//! Zero-mock regression tests for Fake-IP (`198.18.0.0/15`) DNS bypass, strict SSRF
//! enforcement, real TLS/AnyTLS handshake RTT measurement, and `probe_epoch` persistence.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::{
    OutboundNode, OutboundProtocol, ProbeLatency, ResolvedProbeTarget, classify_resolved_node_addrs,
};
use flx_daemon::{
    DaemonClient, DaemonConfig, DaemonHandle, probe_nodes_latency_core,
    probe_nodes_latency_handshake_with_resolver, start_daemon,
};
use flx_i18n::ResponseCode;
use flx_proto::{AnyTlsServer, BootstrapResolver};
use serde_json::json;
use tokio::net::{TcpListener, TcpStream};

async fn spawn_daemon(tag: &str) -> (PathBuf, DaemonHandle, DaemonClient) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = PathBuf::from(format!(
        "/tmp/flx-v1-probe-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("flx.sock");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock, handle.token.clone(), Some("en".to_string()));
    (dir, handle, client)
}

async fn spawn_delayed_tls_server(
    sni: &str,
    handshake_delay: Duration,
) -> (SocketAddr, AnyTlsServer) {
    let cert = rcgen::generate_simple_self_signed(vec![sni.to_string()]).unwrap();
    let cert_der = cert.cert.der().to_vec();
    let key_der = cert.signing_key.serialize_der();
    let srv = AnyTlsServer::bind_with_upstream_override(
        "127.0.0.1:0".parse().unwrap(),
        "secret",
        cert_der,
        key_der,
        vec![b"h2".to_vec()],
        None,
    )
    .await
    .unwrap();
    let backend = srv.listen_addr;

    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut client, _)) = listener.accept().await {
            tokio::spawn(async move {
                tokio::time::sleep(handshake_delay).await;
                if let Ok(mut upstream) = TcpStream::connect(backend).await {
                    let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
                }
            });
        }
    });
    (addr, srv)
}

/// Simulates a local Fake-IP TUN (like Clash Verge) that sends TCP SYN-ACK in <1 ms
/// even when the remote server is completely dead and never replies to TLS ClientHello.
async fn spawn_tcp_blackhole_server() -> SocketAddr {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let _keep_open = stream;
                tokio::time::sleep(Duration::from_secs(10)).await;
            });
        }
    });
    addr
}

#[tokio::test]
async fn fakeip_public_hostname_allowed_while_literal_fakeip_and_ssrf_stay_strictly_blocked() {
    let fake_sa = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(198, 18, 0, 80)), 15026);
    let real_sa = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(77, 67, 126, 132)), 15026);
    let priv_sa = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)), 15026);
    let meta_sa = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254)), 80);
    let loop_sa = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 15026);

    // 1. Valid public domain resolving to Fake-IP 198.18.x.x is transparently allowed (not SSRF).
    let ok_fake = classify_resolved_node_addrs(
        "0cb2d8b0-704d-421d-8f31-fbe652804ab9.uvvztzfbir.sbs",
        &[fake_sa],
        false,
    );
    assert_eq!(ok_fake, Ok(ResolvedProbeTarget::FakeIpTransparent(fake_sa)));

    // 2. When real global IP is also present, prefer Direct global IP over Fake-IP.
    let ok_real = classify_resolved_node_addrs(
        "0cb2d8b0-704d-421d-8f31-fbe652804ab9.uvvztzfbir.sbs",
        &[fake_sa, real_sa],
        false,
    );
    assert_eq!(ok_real, Ok(ResolvedProbeTarget::Direct(real_sa)));

    // 3. Mixed Fake-IP + private/metadata/loopback IP MUST still fail closed as SSRF.
    for poisoned in [
        vec![fake_sa, priv_sa],
        vec![fake_sa, meta_sa],
        vec![fake_sa, loop_sa],
    ] {
        assert_eq!(
            classify_resolved_node_addrs("relay.example.com", &poisoned, false),
            Err(Some("ssrf_dns_resolved_non_global"))
        );
    }

    // 4. Local/internal/single-label hostnames resolving to Fake-IP remain strictly blocked.
    for bad_host in ["router.local", "api.internal", "svc.localhost", "intranet"] {
        assert_eq!(
            classify_resolved_node_addrs(bad_host, &[fake_sa], false),
            Err(Some("ssrf_dns_resolved_non_global")),
            "expected SSRF block for {bad_host}"
        );
    }

    // 5. Literal Fake-IP, loopback, RFC1918, and cloud metadata IPs remain strictly blocked.
    let blocked_literals = [
        ("Lit-FakeIP-18", "198.18.0.1"),
        ("Lit-FakeIP-19", "198.19.255.254"),
        ("Lit-Loopback", "127.0.0.1"),
        ("Lit-RFC1918", "10.0.0.1"),
        ("Lit-Metadata", "169.254.169.254"),
    ];
    let nodes: Vec<OutboundNode> = blocked_literals
        .iter()
        .map(|(name, host)| {
            OutboundNode::new(
                *name,
                OutboundProtocol::AnyTls,
                *host,
                443,
                Some("pw".into()),
                BTreeMap::new(),
            )
        })
        .collect();
    let (res, core_res) = probe_nodes_latency_core(nodes, 400).await;
    assert_eq!(res.len(), blocked_literals.len());
    for (r, c) in res.iter().zip(core_res.iter()) {
        assert!(!r.reachable, "literal {} must be blocked", r.name);
        assert_eq!(r.rtt_ms, None);
        assert_eq!(r.latency, ProbeLatency::Untested);
        assert_eq!(r.error.as_deref(), Some("ssrf_host_rejected"));
        assert_eq!(c.skip_reason.as_deref(), Some("ssrf_host_rejected"));
    }
}

#[tokio::test]
async fn real_anytls_and_tls_handshake_probe_measures_true_rtt_and_detects_dead_tun_blackhole() {
    let (tls_addr, _tls_srv) =
        spawn_delayed_tls_server("swdist.apple.com", Duration::from_millis(35)).await;
    let blackhole_addr = spawn_tcp_blackhole_server().await;

    let mut tls_opts = BTreeMap::new();
    tls_opts.insert("sni".into(), "swdist.apple.com".into());
    tls_opts.insert("skip-cert-verify".into(), "true".into());
    tls_opts.insert("alpn".into(), "h2".into());

    let mut vless_tls_opts = tls_opts.clone();
    vless_tls_opts.insert("security".into(), "tls".into());

    let resolver = Arc::new(BootstrapResolver::with_servers(vec![]));
    let nodes = vec![
        OutboundNode::new(
            "AnyTLS-Live",
            OutboundProtocol::AnyTls,
            "127.0.0.1",
            tls_addr.port(),
            Some("secret".into()),
            tls_opts.clone(),
        ),
        OutboundNode::new(
            "AnyTLS-DeadTunAck",
            OutboundProtocol::AnyTls,
            "127.0.0.1",
            blackhole_addr.port(),
            Some("secret".into()),
            tls_opts.clone(),
        ),
        OutboundNode::new(
            "Trojan-Live",
            OutboundProtocol::Trojan,
            "127.0.0.1",
            tls_addr.port(),
            Some("secret".into()),
            tls_opts,
        ),
        OutboundNode::new(
            "VLESS-TLS-Live",
            OutboundProtocol::Vless,
            "127.0.0.1",
            tls_addr.port(),
            Some("550e8400-e29b-41d4-a716-446655440000".into()),
            vless_tls_opts,
        ),
    ];

    let (results, _) =
        probe_nodes_latency_handshake_with_resolver(nodes, 300, true, resolver).await;
    let by_name = |name: &str| results.iter().find(|r| r.name == name).unwrap();

    for live in ["AnyTLS-Live", "Trojan-Live", "VLESS-TLS-Live"] {
        let r = by_name(live);
        assert!(r.reachable, "{live} must succeed TLS handshake: {r:?}");
        let ms = r.rtt_ms.expect("live TLS node must have rtt_ms");
        assert!(
            ms >= 30,
            "{live} must measure real >=35ms TLS handshake delay, got {ms}ms"
        );
    }

    // Dead server that only sends TCP SYN-ACK (simulating Clash Verge TUN) MUST time out!
    let dead = by_name("AnyTLS-DeadTunAck");
    assert!(
        !dead.reachable,
        "dead AnyTLS behind TCP-only SYN-ACK must NOT appear reachable: {dead:?}"
    );
    assert_eq!(dead.rtt_ms, None);
    assert_eq!(dead.latency, ProbeLatency::Timeout);

    // Full daemon RPC persistence check: nodes.test_latency -> probe_epoch + nodes.list sync.
    let (dir, handle, client) = spawn_daemon("tls-rpc").await;
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);

    let clash_yaml = format!(
        "proxies:\n\
         \x20 - {{ name: \"HK-AnyTLS-01\", type: anytls, server: 127.0.0.1, port: {}, password: pw, sni: swdist.apple.com, skip-cert-verify: true, alpn: [h2] }}\n\
         \x20 - {{ name: \"HK-AnyTLS-Dead\", type: anytls, server: 127.0.0.1, port: {}, password: pw, sni: swdist.apple.com, skip-cert-verify: true }}\n",
        tls_addr.port(),
        blackhole_addr.port()
    );
    let imp = client
        .call(
            "nodes.import",
            json!({ "payload": clash_yaml, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(imp.code, ResponseCode::Ok, "imp={imp:?}");

    let st_before = client.call("status", json!({})).await;
    assert_eq!(st_before.facts["probe_epoch"], json!(0));

    let lat = client
        .call(
            "nodes.test_latency",
            json!({ "names": ["HK-AnyTLS-01", "HK-AnyTLS-Dead"], "timeout_ms": 300 }),
        )
        .await;
    assert_eq!(lat.code, ResponseCode::Ok, "lat={lat:?}");
    assert_eq!(lat.facts["reachable_count"], json!(1));
    assert_eq!(lat.facts["timeout_count"], json!(1));
    assert_eq!(lat.facts["probe_epoch"], json!(1));

    let st_after = client.call("status", json!({})).await;
    assert_eq!(st_after.facts["probe_epoch"], json!(1));

    let list = client.call("nodes.list", json!({})).await;
    let listed = list.facts["nodes"].as_array().unwrap();
    let live_node = listed.iter().find(|n| n["name"] == "HK-AnyTLS-01").unwrap();
    assert!(live_node["last_rtt_ms"].as_u64().unwrap() >= 30);
    assert_eq!(live_node["probe_latency"]["status"], json!("reachable_ms"));
    let dead_node = listed
        .iter()
        .find(|n| n["name"] == "HK-AnyTLS-Dead")
        .unwrap();
    assert!(dead_node["last_rtt_ms"].is_null());
    assert_eq!(dead_node["probe_latency"]["status"], json!("timeout"));

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
