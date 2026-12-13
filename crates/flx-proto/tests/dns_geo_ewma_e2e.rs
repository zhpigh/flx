use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::{Duration, Instant};

use flx_proto::transport::TlsConfig;
use flx_proto::{
    CompactGeoDb, DnsClient, DnsRecordType, DnsUpstream, EwmaConfig, EwmaFailoverGroup,
    LocalDnsServer, probe_tcp_and_record,
};
use tokio::net::TcpListener;

fn generate_self_signed_localhost() -> (Vec<u8>, Vec<u8>) {
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
    (cert.cert.der().to_vec(), cert.signing_key.serialize_der())
}

#[tokio::test]
async fn encrypted_dns_do53_dot_doh_and_doq_real_loopback_e2e() {
    let (cert_der, key_der) = generate_self_signed_localhost();
    let mut records = HashMap::new();
    records.insert(
        "flx.example".to_string(),
        vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
    );
    records.insert(
        "v6.flx.example".to_string(),
        vec![IpAddr::V6(Ipv6Addr::new(
            0x2606, 0x2800, 0x220, 1, 0, 0, 0, 1,
        ))],
    );

    // 1. Do53 (UDP)
    let do53 = LocalDnsServer::bind_do53_udp(([127, 0, 0, 1], 0).into(), records.clone())
        .await
        .unwrap();
    let ans53 = DnsClient::new(DnsUpstream::Do53Udp(do53.listen_addr))
        .resolve("flx.example", DnsRecordType::A)
        .await
        .unwrap();
    assert_eq!(ans53[0].ip, IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34)));
    do53.shutdown().await;

    // 2. DoT (DNS over TLS)
    let dot = LocalDnsServer::bind_dot(
        ([127, 0, 0, 1], 0).into(),
        records.clone(),
        cert_der.clone(),
        key_der.clone(),
    )
    .await
    .unwrap();
    let dot_tls = TlsConfig::new("localhost")
        .with_alpn(vec![b"dot".to_vec()])
        .with_root_cert_der(cert_der.clone());
    let ans_dot = DnsClient::new(DnsUpstream::DoT {
        addr: dot.listen_addr,
        tls: dot_tls,
    })
    .resolve("flx.example", DnsRecordType::A)
    .await
    .unwrap();
    assert_eq!(ans_dot[0].ip, IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34)));
    dot.shutdown().await;

    // 3. DoH (DNS over HTTPS)
    let doh = LocalDnsServer::bind_doh(
        ([127, 0, 0, 1], 0).into(),
        records.clone(),
        cert_der.clone(),
        key_der.clone(),
    )
    .await
    .unwrap();
    let doh_tls = TlsConfig::new("localhost")
        .with_alpn(vec![b"http/1.1".to_vec()])
        .with_root_cert_der(cert_der.clone());
    let ans_doh = DnsClient::new(DnsUpstream::DoH {
        addr: doh.listen_addr,
        host: "localhost".to_string(),
        path: "/dns-query".to_string(),
        tls: doh_tls,
    })
    .resolve("v6.flx.example", DnsRecordType::AAAA)
    .await
    .unwrap();
    assert_eq!(
        ans_doh[0].ip,
        IpAddr::V6(Ipv6Addr::new(0x2606, 0x2800, 0x220, 1, 0, 0, 0, 1))
    );
    doh.shutdown().await;

    // 4. DoQ (DNS over QUIC via quinn)
    let doq = LocalDnsServer::bind_doq(
        ([127, 0, 0, 1], 0).into(),
        records,
        cert_der.clone(),
        key_der,
    )
    .await
    .unwrap();
    let doq_tls = TlsConfig::new("localhost")
        .with_alpn(vec![b"doq".to_vec()])
        .with_root_cert_der(cert_der);
    let ans_doq = DnsClient::new(DnsUpstream::DoQ {
        addr: doq.listen_addr,
        tls: doq_tls,
    })
    .resolve("flx.example", DnsRecordType::A)
    .await
    .unwrap();
    assert_eq!(ans_doq[0].ip, IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34)));
    doq.shutdown().await;
}

#[test]
fn compact_flxgeo_binary_bundle_under_200kb_and_exact_lookups() {
    let db = CompactGeoDb::builtin_compact_bundle();
    let raw = db.to_bytes();
    assert!(
        raw.len() < 200 * 1024,
        "compact geo bundle exceeded 200 KB: {} bytes",
        raw.len()
    );

    let loaded = CompactGeoDb::from_bytes(&raw).unwrap();
    assert_eq!(
        loaded.lookup_ip(IpAddr::V4(Ipv4Addr::new(223, 5, 5, 5))),
        Some("CN")
    );
    assert_eq!(
        loaded.lookup_ip(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1))),
        Some("US")
    );
    assert_eq!(
        loaded.lookup_ip(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10))),
        Some("PRIVATE")
    );
    assert_eq!(
        loaded.lookup_ip(IpAddr::V6(Ipv6Addr::new(0x2400, 0x3200, 0, 0, 0, 0, 0, 1))),
        Some("CN")
    );
    assert_eq!(loaded.lookup_domain("api.openai.com"), Some("AI"));
    assert_eq!(loaded.lookup_domain("sub.qq.com"), Some("CN"));
    assert_eq!(loaded.lookup_domain("docs.github.com"), Some("GLOBAL"));
    assert_eq!(loaded.lookup_domain("unknown.invalid"), None);
}

#[tokio::test]
async fn ewma_failover_anti_flap_hysteresis_and_live_tcp_probe() {
    let cfg = EwmaConfig {
        alpha: 0.5,
        loss_penalty_ms: 800.0,
        jitter_weight: 1.0,
        switch_hysteresis_ratio: 0.25,
        min_switch_interval_ms: 5_000,
        max_consecutive_failures: 2,
    };
    let mut group = EwmaFailoverGroup::new(cfg, ["node-a".into(), "node-b".into()]);
    let t0 = Instant::now();

    // Baseline: node-a = 100ms, node-b = 90ms (only 10% better -> MUST NOT flap under 25% hysteresis!)
    group.record_success("node-a", 100.0, t0);
    group.record_success("node-b", 90.0, t0 + Duration::from_millis(10));
    assert_eq!(group.active_node(), Some("node-a"));
    assert_eq!(group.switch_count(), 0);

    // Now node-a fails -> switches to healthy node-b and stays stable without flapping back during cooldown!
    let s1 = group.record_failure("node-a", t0 + Duration::from_millis(20));
    let s2 = group.record_failure("node-a", t0 + Duration::from_millis(30));
    assert!(s1.as_deref() == Some("node-b") || s2.as_deref() == Some("node-b"));
    assert_eq!(group.active_node(), Some("node-b"));
    assert_eq!(group.switch_count(), 1);

    // Even if node-b now fails consecutively INSIDE the 5s cooldown, emergency failover switches back immediately
    group.record_success("node-a", 40.0, t0 + Duration::from_millis(40));
    assert_eq!(group.active_node(), Some("node-b")); // Still inside 5s dwell cooldown -> no flap!
    group.record_failure("node-b", t0 + Duration::from_millis(50));
    let emergency = group.record_failure("node-b", t0 + Duration::from_millis(60));
    assert_eq!(emergency.as_deref(), Some("node-a"));
    assert_eq!(group.active_node(), Some("node-a"));
    assert_eq!(group.switch_count(), 2);

    // Live TCP probe against a real local listener records valid TTFB
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let accept_task = tokio::spawn(async move {
        let _ = listener.accept().await;
    });
    let ttfb = probe_tcp_and_record(
        &mut group,
        "local-probe",
        "127.0.0.1",
        addr.port(),
        Duration::from_secs(2),
    )
    .await;
    assert!(ttfb.is_some());
    accept_task.await.unwrap();
}
