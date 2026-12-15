//! Regression tests for `nodes.test_latency` + `BootstrapResolver` concurrent TCP failover:
//! 1. Domain with 1 blackhole/poisoned IP + 1 reachable IP (plus SSRF-blocked IPs from DNS):
//!    `probe_nodes_latency_*` automatically bypasses the blackhole IP, measures true low RTT,
//!    pre-warms shared multi-port domains with 1 DNS query, and hits the 120s cache on redial.
//! 2. All candidates unreachable (blackhole timeout, refused port, or SSRF-only DNS response):
//!    honestly returns `reachable: false, rtt_ms: None` without caching bad IPs.
//! 3. Direct loopback literals (`127.0.0.1`) and `localhost` continue to probe cleanly while
//!    external DNS SSRF filtering remains strictly enforced.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use flx_core::outbound::{BoxFuture, BoxedStream};
use flx_core::{OutboundError, OutboundNode, OutboundProtocol, TargetAddr, Transport};
use flx_daemon::{
    MAX_LATENCY_CONCURRENCY, probe_nodes_latency_with_resolver, probe_nodes_latency_with_transport,
};
use flx_proto::transport::{BootstrapResolver, DNS_TYPE_A, DNS_TYPE_AAAA};
use tokio::net::{TcpListener, TcpStream, UdpSocket};

const BAD_BLACKHOLE_IP: IpAddr = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 10));
const BAD_BLACKHOLE_IP_2: IpAddr = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 11));
const GOOD_IEPL_IP: IpAddr = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 20));

#[derive(Debug)]
struct MappedLatencyTransport {
    good_target: Option<SocketAddr>,
    bad_target: Option<SocketAddr>,
    bad_hits: Arc<AtomicUsize>,
    good_hits: Arc<AtomicUsize>,
    ssrf_leak_hits: Arc<AtomicUsize>,
}

impl Transport for MappedLatencyTransport {
    fn dial<'a>(
        &'a self,
        addr: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            let TargetAddr::Socket(sa) = addr else {
                return Err(OutboundError::HandshakeFailed(
                    "expected resolved SocketAddr".into(),
                ));
            };
            if sa.ip() == BAD_BLACKHOLE_IP || sa.ip() == BAD_BLACKHOLE_IP_2 {
                self.bad_hits.fetch_add(1, Ordering::SeqCst);
                if let Some(target) = self.bad_target {
                    let tcp = TcpStream::connect(target).await?;
                    return Ok(Box::new(tcp) as BoxedStream);
                }
                // Simulate GFW-poisoned blackhole IP that silently drops SYN packets.
                std::future::pending::<()>().await;
                unreachable!()
            }
            if sa.ip() == GOOD_IEPL_IP
                && let Some(target) = self.good_target
            {
                self.good_hits.fetch_add(1, Ordering::SeqCst);
                let tcp = TcpStream::connect(target).await?;
                return Ok(Box::new(tcp) as BoxedStream);
            }
            self.ssrf_leak_hits.fetch_add(1, Ordering::SeqCst);
            Err(OutboundError::HandshakeFailed(format!(
                "unexpected or SSRF-leaked IP dialed: {}",
                sa.ip()
            )))
        })
    }
}

async fn spawn_live_tcp_listener() -> SocketAddr {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { while let Ok((_sock, _)) = listener.accept().await {} });
    addr
}

async fn closed_loopback_addr() -> SocketAddr {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    addr
}

fn build_dns_response(query: &[u8], ips: &[IpAddr]) -> Vec<u8> {
    let q_end = query.len();
    let mut resp = Vec::with_capacity(q_end + ips.len() * 28);
    resp.extend_from_slice(&query[0..2]);
    resp.extend_from_slice(&0x8180u16.to_be_bytes());
    resp.extend_from_slice(&1u16.to_be_bytes());
    resp.extend_from_slice(&(ips.len() as u16).to_be_bytes());
    resp.extend_from_slice(&0u16.to_be_bytes());
    resp.extend_from_slice(&0u16.to_be_bytes());
    resp.extend_from_slice(&query[12..q_end]);
    for ip in ips {
        resp.extend_from_slice(&[0xc0, 0x0c]);
        match ip {
            IpAddr::V4(v4) => {
                resp.extend_from_slice(&DNS_TYPE_A.to_be_bytes());
                resp.extend_from_slice(&1u16.to_be_bytes());
                resp.extend_from_slice(&60u32.to_be_bytes());
                resp.extend_from_slice(&4u16.to_be_bytes());
                resp.extend_from_slice(&v4.octets());
            }
            IpAddr::V6(v6) => {
                resp.extend_from_slice(&DNS_TYPE_AAAA.to_be_bytes());
                resp.extend_from_slice(&1u16.to_be_bytes());
                resp.extend_from_slice(&60u32.to_be_bytes());
                resp.extend_from_slice(&16u16.to_be_bytes());
                resp.extend_from_slice(&v6.octets());
            }
        }
    }
    resp
}

async fn spawn_counting_udp_dns(a_ips: Vec<IpAddr>) -> (SocketAddr, Arc<AtomicUsize>) {
    let sock = UdpSocket::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = sock.local_addr().unwrap();
    let queries = Arc::new(AtomicUsize::new(0));
    let q_clone = Arc::clone(&queries);
    tokio::spawn(async move {
        let mut buf = [0u8; 1500];
        while let Ok((n, peer)) = sock.recv_from(&mut buf).await {
            if n < 16 {
                continue;
            }
            q_clone.fetch_add(1, Ordering::SeqCst);
            let qtype = u16::from_be_bytes([buf[n - 4], buf[n - 3]]);
            let reply = if qtype == DNS_TYPE_A {
                build_dns_response(&buf[..n], &a_ips)
            } else {
                build_dns_response(&buf[..n], &[])
            };
            let _ = sock.send_to(&reply, peer).await;
        }
    });
    (addr, queries)
}

fn make_node(name: &str, host: &str, port: u16) -> OutboundNode {
    OutboundNode::new(
        name,
        OutboundProtocol::Vless,
        host,
        port,
        None,
        BTreeMap::new(),
    )
}

#[tokio::test]
async fn latency_probe_bypasses_unreachable_ip_records_low_rtt_and_hits_120s_cache() {
    assert_eq!(MAX_LATENCY_CONCURRENCY, 16);
    let live_addr = spawn_live_tcp_listener().await;

    // External DNS injects SSRF IPs (127.0.0.1, Fake-IP 198.18.0.5) + blackhole IP + real IEPL IP.
    let (dns_addr, dns_queries) = spawn_counting_udp_dns(vec![
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V4(Ipv4Addr::new(198, 18, 0, 5)),
        BAD_BLACKHOLE_IP,
        GOOD_IEPL_IP,
    ])
    .await;

    let resolver = Arc::new(
        BootstrapResolver::with_servers(vec![dns_addr])
            .with_timeouts(Duration::from_millis(400), Duration::from_secs(2)),
    );
    let bad_hits = Arc::new(AtomicUsize::new(0));
    let good_hits = Arc::new(AtomicUsize::new(0));
    let ssrf_leak_hits = Arc::new(AtomicUsize::new(0));
    let transport = Arc::new(MappedLatencyTransport {
        good_target: Some(live_addr),
        bad_target: None,
        bad_hits: Arc::clone(&bad_hits),
        good_hits: Arc::clone(&good_hits),
        ssrf_leak_hits: Arc::clone(&ssrf_leak_hits),
    });

    // 3 multi-port nodes sharing the exact same IEPL domain (mirrors Hong Kong 01..03).
    let batch1 = vec![
        make_node("HK-IEPL-01", "iepl-hk.test-relay.example", 20001),
        make_node("HK-IEPL-02", "iepl-hk.test-relay.example", 20002),
        make_node("HK-IEPL-03", "iepl-hk.test-relay.example", 20003),
    ];

    let started = Instant::now();
    let res1 = probe_nodes_latency_with_transport(
        batch1,
        2000,
        Arc::clone(&resolver),
        Arc::clone(&transport) as Arc<dyn Transport>,
    )
    .await;
    let elapsed = started.elapsed();

    assert_eq!(res1.len(), 3);
    for r in &res1 {
        assert!(r.reachable, "node {} should bypass blackhole IP", r.name);
        assert!(
            r.rtt_ms.is_some_and(|ms| ms < 250),
            "node {} RTT should be low, got {:?}",
            r.name,
            r.rtt_ms
        );
        assert!(r.error.is_none());
    }
    assert!(
        elapsed < Duration::from_millis(1200),
        "must not stall on 2000ms blackhole timeout (elapsed={elapsed:?})"
    );
    assert_eq!(ssrf_leak_hits.load(Ordering::SeqCst), 0);
    assert_eq!(
        dns_queries.load(Ordering::SeqCst),
        1,
        "shared IEPL domain must only query Bootstrap DNS once"
    );
    assert_eq!(
        resolver.preferred_ip("iepl-hk.test-relay.example"),
        Some(GOOD_IEPL_IP)
    );

    // Second probe on the same domain must hit the 120s preferred-IP cache directly:
    // 0 additional bad-IP hits and 0 additional DNS queries.
    let bad_before = bad_hits.load(Ordering::SeqCst);
    let good_before = good_hits.load(Ordering::SeqCst);
    let dns_before = dns_queries.load(Ordering::SeqCst);

    let batch2 = vec![make_node("HK-IEPL-04", "iepl-hk.test-relay.example", 20004)];
    let res2 = probe_nodes_latency_with_transport(
        batch2,
        2000,
        Arc::clone(&resolver),
        transport as Arc<dyn Transport>,
    )
    .await;
    assert_eq!(res2.len(), 1);
    assert!(res2[0].reachable);
    assert!(res2[0].rtt_ms.is_some_and(|ms| ms < 200));
    assert_eq!(bad_hits.load(Ordering::SeqCst), bad_before);
    assert_eq!(dns_queries.load(Ordering::SeqCst), dns_before);
    assert_eq!(good_hits.load(Ordering::SeqCst), good_before + 1);
}

#[tokio::test]
async fn latency_probe_all_unreachable_returns_honest_false_and_none_rtt() {
    let closed_addr = closed_loopback_addr().await;
    let (dns_addr, _) = spawn_counting_udp_dns(vec![BAD_BLACKHOLE_IP, BAD_BLACKHOLE_IP_2]).await;

    // Case 1: all candidates blackhole / time out.
    let resolver_timeout = Arc::new(
        BootstrapResolver::with_servers(vec![dns_addr])
            .with_timeouts(Duration::from_millis(300), Duration::from_secs(1)),
    );
    let blackhole_transport = Arc::new(MappedLatencyTransport {
        good_target: None,
        bad_target: None,
        bad_hits: Arc::new(AtomicUsize::new(0)),
        good_hits: Arc::new(AtomicUsize::new(0)),
        ssrf_leak_hits: Arc::new(AtomicUsize::new(0)),
    });
    let res_timeout = probe_nodes_latency_with_transport(
        vec![make_node("Dead-Timeout", "dead-bh.test-relay.example", 443)],
        250,
        Arc::clone(&resolver_timeout),
        blackhole_transport as Arc<dyn Transport>,
    )
    .await;
    assert_eq!(res_timeout.len(), 1);
    assert!(!res_timeout[0].reachable);
    assert_eq!(res_timeout[0].rtt_ms, None);
    assert_eq!(res_timeout[0].error.as_deref(), Some("timeout"));
    assert_eq!(
        resolver_timeout.preferred_ip("dead-bh.test-relay.example"),
        None
    );

    // Case 2: all candidates actively refuse TCP connect.
    let resolver_refused = Arc::new(
        BootstrapResolver::with_servers(vec![dns_addr])
            .with_timeouts(Duration::from_millis(300), Duration::from_secs(1)),
    );
    let refused_transport = Arc::new(MappedLatencyTransport {
        good_target: None,
        bad_target: Some(closed_addr),
        bad_hits: Arc::new(AtomicUsize::new(0)),
        good_hits: Arc::new(AtomicUsize::new(0)),
        ssrf_leak_hits: Arc::new(AtomicUsize::new(0)),
    });
    let res_refused = probe_nodes_latency_with_transport(
        vec![make_node(
            "Dead-Refused",
            "dead-ref.test-relay.example",
            443,
        )],
        1000,
        Arc::clone(&resolver_refused),
        refused_transport as Arc<dyn Transport>,
    )
    .await;
    assert_eq!(res_refused.len(), 1);
    assert!(!res_refused[0].reachable);
    assert_eq!(res_refused[0].rtt_ms, None);
    assert!(res_refused[0].error.is_some());
    assert_eq!(
        resolver_refused.preferred_ip("dead-ref.test-relay.example"),
        None
    );
}

#[tokio::test]
async fn latency_probe_preserves_loopback_literal_localhost_and_ssrf_guard() {
    let live_addr = spawn_live_tcp_listener().await;
    let closed_addr = closed_loopback_addr().await;

    // External DNS returning ONLY unsafe SSRF IPs must yield 0 candidates for public domains.
    let (ssrf_dns_addr, ssrf_dns_queries) = spawn_counting_udp_dns(vec![
        IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1)),
        IpAddr::V4(Ipv4Addr::new(192, 168, 1, 1)),
        IpAddr::V4(Ipv4Addr::new(198, 18, 0, 1)),
    ])
    .await;
    let resolver = Arc::new(
        BootstrapResolver::with_servers(vec![ssrf_dns_addr])
            .with_timeouts(Duration::from_millis(300), Duration::from_secs(1)),
    );

    // Direct loopback literal and localhost MUST work without querying external Bootstrap DNS.
    let local_res = probe_nodes_latency_with_resolver(
        vec![
            OutboundNode::new(
                "direct",
                OutboundProtocol::Direct,
                "",
                0,
                None,
                BTreeMap::new(),
            ),
            make_node("Loopback-Literal", "127.0.0.1", live_addr.port()),
            make_node("Loopback-Localhost", "localhost", live_addr.port()),
            make_node("Loopback-Closed", "127.0.0.1", closed_addr.port()),
        ],
        1000,
        Arc::clone(&resolver),
    )
    .await;
    assert_eq!(ssrf_dns_queries.load(Ordering::SeqCst), 0);

    let by_name = |n: &str| local_res.iter().find(|r| r.name == n).unwrap();
    assert!(by_name("direct").reachable && by_name("direct").rtt_ms == Some(0));
    assert!(by_name("Loopback-Literal").reachable);
    assert!(
        by_name("Loopback-Literal")
            .rtt_ms
            .is_some_and(|ms| ms < 200)
    );
    assert!(by_name("Loopback-Localhost").reachable);
    assert!(
        by_name("Loopback-Localhost")
            .rtt_ms
            .is_some_and(|ms| ms < 200)
    );
    assert!(!by_name("Loopback-Closed").reachable);
    assert_eq!(by_name("Loopback-Closed").rtt_ms, None);

    // Public domain resolving exclusively to private/Fake-IP/loopback via external DNS is blocked.
    let blocked = resolver
        .resolve_candidates("ssrf-only.test-relay.example", 443)
        .await;
    assert!(
        blocked.is_empty(),
        "SSRF-only DNS response must yield 0 candidates"
    );
    let ssrf_probe = probe_nodes_latency_with_resolver(
        vec![make_node("SSRF-Node", "ssrf-only.test-relay.example", 443)],
        500,
        Arc::clone(&resolver),
    )
    .await;
    assert!(!ssrf_probe[0].reachable);
    assert_eq!(ssrf_probe[0].rtt_ms, None);
    assert!(ssrf_probe[0].error.is_some());
}
