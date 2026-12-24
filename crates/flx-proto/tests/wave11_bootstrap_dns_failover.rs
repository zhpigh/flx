//! Wave 11A Zero-Dependency RFC-1035 UDP Bootstrap DNS & Multi-Candidate TLS Failover Tests:
//! 1. Public-domain scope filter & SSRF/rebinding IP filter redlines.
//! 2. Real local UDP RFC-1035 DNS responder: CNAME + A + AAAA parsing, compression loop guard,
//!    and rejection of loopback/unspecified/link-local/IPv4-mapped-loopback IPs.
//! 3. Primary candidate IP TLS ClientHello EOF -> automatic failover to 2nd Bootstrap DNS IP ->
//!    full `PinnedCertVerifier` + `AnyTlsSession` handshake + 120s preferred-IP cache hit on redial.
//! 4. Negative control: tampered leaf-cert pin fails closed across ALL candidate IPs (never relaxes).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use flx_core::outbound::{BoxFuture, BoxedStream};
use flx_core::{Outbound, OutboundError, TargetAddr, Transport};
use flx_proto::transport::{
    BootstrapResolver, DNS_TYPE_A, DNS_TYPE_AAAA, DNS_TYPE_CNAME, MAX_BOOTSTRAP_CANDIDATES,
    TlsConfig, TlsTransport, encode_dns_query, is_public_domain, is_safe_bootstrap_ip,
    parse_dns_response, query_udp_dns,
};
use flx_proto::{
    AnyTlsConfig, AnyTlsOutbound, AnyTlsPaddingScheme, AnyTlsServer, sha256_cert_fingerprint_hex,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};

const BAD_TEST_IP: IpAddr = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 10));
const GOOD_TEST_IP: IpAddr = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 20));

#[derive(Debug)]
struct MappedTestTransport {
    bad_target: SocketAddr,
    good_target: SocketAddr,
    bad_hits: Arc<AtomicUsize>,
    good_hits: Arc<AtomicUsize>,
}

impl Transport for MappedTestTransport {
    fn dial<'a>(
        &'a self,
        addr: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        Box::pin(async move {
            let TargetAddr::Socket(sa) = addr else {
                return Err(OutboundError::HandshakeFailed(
                    "MappedTestTransport expects resolved SocketAddr".into(),
                ));
            };
            let real = if sa.ip() == BAD_TEST_IP {
                self.bad_hits.fetch_add(1, Ordering::SeqCst);
                self.bad_target
            } else if sa.ip() == GOOD_TEST_IP {
                self.good_hits.fetch_add(1, Ordering::SeqCst);
                self.good_target
            } else {
                return Err(OutboundError::HandshakeFailed(format!(
                    "unexpected candidate IP dialed: {}",
                    sa.ip()
                )));
            };
            let tcp = TcpStream::connect(real).await?;
            Ok(Box::new(tcp) as BoxedStream)
        })
    }
}

async fn spawn_echo_server() -> SocketAddr {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                while let Ok(n) = sock.read(&mut buf).await {
                    if n == 0 || sock.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    addr
}

/// Accepts TCP, reads ClientHello bytes, and immediately closes with EOF (simulates polluted IEPL IP).
async fn spawn_tls_eof_server() -> SocketAddr {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 256];
                let _ = sock.read(&mut buf).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    addr
}

/// Build an RFC-1035 DNS response echoing the question + CNAME + provided A/AAAA answer IPs.
fn build_mock_dns_response(query: &[u8], include_cname: bool, ips: &[IpAddr]) -> Vec<u8> {
    let q_end = query.len();
    let ancount = ips.len() + usize::from(include_cname);
    let mut resp = Vec::with_capacity(q_end + ancount * 32);
    resp.extend_from_slice(&query[0..2]); // echo TXID
    resp.extend_from_slice(&0x8180u16.to_be_bytes()); // QR=1, RD=1, RA=1, NOERROR
    resp.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT=1
    resp.extend_from_slice(&(ancount as u16).to_be_bytes());
    resp.extend_from_slice(&0u16.to_be_bytes()); // NSCOUNT=0
    resp.extend_from_slice(&0u16.to_be_bytes()); // ARCOUNT=0
    resp.extend_from_slice(&query[12..q_end]); // echo Question section

    if include_cname {
        // CNAME: pointer to QNAME at offset 12 -> "edge.iepl.example"
        resp.extend_from_slice(&[0xc0, 0x0c]);
        resp.extend_from_slice(&DNS_TYPE_CNAME.to_be_bytes());
        resp.extend_from_slice(&1u16.to_be_bytes()); // IN
        resp.extend_from_slice(&60u32.to_be_bytes()); // TTL
        let cname_rdata: &[u8] = b"\x04edge\x04iepl\x07example\x00";
        resp.extend_from_slice(&(cname_rdata.len() as u16).to_be_bytes());
        resp.extend_from_slice(cname_rdata);
    }

    for ip in ips {
        resp.extend_from_slice(&[0xc0, 0x0c]); // compressed name pointer to offset 12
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

async fn spawn_mock_udp_dns(a_ips: Vec<IpAddr>, aaaa_ips: Vec<IpAddr>) -> SocketAddr {
    let sock = UdpSocket::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = sock.local_addr().unwrap();
    tokio::spawn(async move {
        let mut buf = [0u8; 1500];
        while let Ok((n, peer)) = sock.recv_from(&mut buf).await {
            if n < 16 {
                continue;
            }
            let qtype = u16::from_be_bytes([buf[n - 4], buf[n - 3]]);
            let reply = if qtype == DNS_TYPE_AAAA {
                build_mock_dns_response(&buf[..n], false, &aaaa_ips)
            } else {
                build_mock_dns_response(&buf[..n], true, &a_ips)
            };
            let _ = sock.send_to(&reply, peer).await;
        }
    });
    addr
}

#[test]
fn public_domain_and_ssrf_ip_filters_enforce_redlines() {
    assert!(is_public_domain("iepl-hk.provider.com"));
    assert!(is_public_domain("relay.example.net."));
    for skip in [
        "",
        "localhost",
        "sub.localhost",
        "printer.local",
        "api.internal",
        "nas.home.arpa",
        "edge.invalid",
        "singlelabel",
        "127.0.0.1",
        "209.240.29.145",
        "::1",
    ] {
        assert!(!is_public_domain(skip), "must skip `{skip}`");
    }

    assert!(is_safe_bootstrap_ip("209.240.29.145".parse().unwrap()));
    assert!(is_safe_bootstrap_ip(GOOD_TEST_IP));
    assert!(is_safe_bootstrap_ip(
        "2606:4700:4700::1111".parse().unwrap()
    ));
    const BLOCKED_IPS: &str = "0.0.0.0 0.12.34.56 10.0.0.1 100.64.0.1 100.127.255.254 \
        127.0.0.1 127.42.0.1 169.254.169.254 172.16.0.1 172.31.255.254 192.168.1.1 \
        198.18.0.1 198.19.255.254 224.0.0.1 240.0.0.1 255.255.255.255 ::1 :: \
        fc00::1 fd12:3456::1 fe80::1 fec0::1 feff::1 ff02::1 2001:db8::42 \
        ::ffff:0.0.0.0 ::ffff:10.0.0.1 ::ffff:100.64.0.1 ::ffff:127.0.0.1 \
        ::ffff:169.254.169.254 ::ffff:192.168.1.1 ::ffff:198.18.0.1 ::ffff:240.0.0.1";
    for raw in BLOCKED_IPS.split_whitespace() {
        let ip: IpAddr = raw.parse().unwrap();
        assert!(!is_safe_bootstrap_ip(ip), "must reject unsafe IP `{raw}`");
    }
}

#[tokio::test]
async fn rfc1035_udp_dns_parses_cname_a_aaaa_rejects_ssrf_and_guards_loops() {
    let v6_good = IpAddr::V6("2606:4700:4700::1001".parse::<Ipv6Addr>().unwrap());
    let parse_list =
        |s: &str| -> Vec<IpAddr> { s.split_whitespace().map(|x| x.parse().unwrap()).collect() };
    let mut a_ips = parse_list(
        "127.0.0.1 0.5.0.1 10.0.0.5 100.64.1.2 169.254.169.254 172.16.8.1 192.168.1.1 198.18.0.9 240.0.0.1",
    );
    a_ips.extend([BAD_TEST_IP, GOOD_TEST_IP]);
    let mut aaaa_ips = parse_list("::1 fc00::1 fec0::1 ::ffff:10.0.0.1 ::ffff:198.18.0.1");
    aaaa_ips.push(v6_good);
    let dns_addr = spawn_mock_udp_dns(a_ips, aaaa_ips).await;

    let a_res = query_udp_dns(
        dns_addr,
        "relay.example.com",
        DNS_TYPE_A,
        Duration::from_secs(1),
    )
    .await;
    assert_eq!(a_res, vec![BAD_TEST_IP, GOOD_TEST_IP]);

    let aaaa_res = query_udp_dns(
        dns_addr,
        "relay.example.com",
        DNS_TYPE_AAAA,
        Duration::from_secs(1),
    )
    .await;
    assert_eq!(aaaa_res, vec![v6_good]);

    // Compression pointer self-loop (0xC0 0x0C at offset 12) MUST fail cleanly without hanging!
    let mut loop_pkt = encode_dns_query("a.b", DNS_TYPE_A, 0x1234).unwrap();
    loop_pkt[2] = 0x81; // QR=1
    loop_pkt[12] = 0xc0;
    loop_pkt[13] = 0x0c;
    assert!(parse_dns_response(&loop_pkt, 0x1234).is_err());
    // TXID mismatch MUST be rejected.
    assert!(parse_dns_response(&loop_pkt, 0x9999).is_err());
}

#[tokio::test]
async fn primary_ip_tls_eof_fails_over_to_second_bootstrap_ip_and_caches_winner() {
    let echo = spawn_echo_server().await;
    let eof_addr = spawn_tls_eof_server().await;
    let cert = rcgen::generate_simple_self_signed(vec!["edge-origin.invalid".to_string()]).unwrap();
    let cert_der = cert.cert.der().to_vec();
    let key_der = cert.signing_key.serialize_der();
    let valid_fp = sha256_cert_fingerprint_hex(&cert_der);

    let srv = AnyTlsServer::bind(
        ([127, 0, 0, 1], 0).into(),
        "iepl-anytls-pw",
        cert_der,
        key_der,
        vec![b"h2".to_vec()],
    )
    .await
    .unwrap();

    // Mock UDP DNS returns loopback SSRF + poisoned primary IP (TLS EOF) + healthy secondary IP.
    let dns_addr = spawn_mock_udp_dns(
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST), BAD_TEST_IP, GOOD_TEST_IP],
        vec![],
    )
    .await;
    let resolver = Arc::new(
        BootstrapResolver::with_servers(vec![dns_addr])
            .with_timeouts(Duration::from_millis(800), Duration::from_secs(2)),
    );

    let bad_hits = Arc::new(AtomicUsize::new(0));
    let good_hits = Arc::new(AtomicUsize::new(0));
    let mapped = Arc::new(MappedTestTransport {
        bad_target: eof_addr,
        good_target: srv.listen_addr,
        bad_hits: Arc::clone(&bad_hits),
        good_hits: Arc::clone(&good_hits),
    });

    let tls_cfg = TlsConfig::new("ixigua.com")
        .with_alpn(vec![b"h2".to_vec()])
        .with_cert_sha256_pin(&valid_fp);
    let anytls_cfg = AnyTlsConfig {
        server: TargetAddr::Domain("iepl-hk.test-relay.example".to_string(), 443),
        password: "iepl-anytls-pw".to_string(),
        tls: tls_cfg.clone(),
        idle_session_check_interval: Duration::from_secs(30),
        idle_session_timeout: Duration::from_secs(30),
        min_idle_session: 0,
        client_fingerprint: Some("chrome".to_string()),
        padding: AnyTlsPaddingScheme::default(),
    };

    // Dial #1: primary candidate hits TLS EOF -> auto-switches to 2nd candidate -> AnyTLS succeeds!
    let tls_transport_1 = Arc::new(
        TlsTransport::new(Arc::clone(&mapped) as Arc<dyn Transport>, tls_cfg.clone())
            .with_bootstrap_resolver(Arc::clone(&resolver)),
    );
    let out1 = AnyTlsOutbound::with_transport("HK-IEPL-1", anytls_cfg.clone(), tls_transport_1);
    let mut s1 = out1.connect(&TargetAddr::Socket(echo)).await.unwrap();
    s1.write_all(b"iepl-failover-ok").await.unwrap();
    let mut r1 = [0u8; 16];
    s1.read_exact(&mut r1).await.unwrap();
    assert_eq!(&r1, b"iepl-failover-ok");
    assert_eq!(bad_hits.load(Ordering::SeqCst), 1);
    assert_eq!(good_hits.load(Ordering::SeqCst), 1);
    assert_eq!(
        resolver.preferred_ip("iepl-hk.test-relay.example"),
        Some(GOOD_TEST_IP)
    );

    // Dial #2 (fresh outbound sharing 120s cache): dials cached winner directly with 0 EOF attempts!
    let tls_transport_2 = Arc::new(
        TlsTransport::new(Arc::clone(&mapped) as Arc<dyn Transport>, tls_cfg)
            .with_bootstrap_resolver(Arc::clone(&resolver)),
    );
    let out2 = AnyTlsOutbound::with_transport("HK-IEPL-2", anytls_cfg.clone(), tls_transport_2);
    let mut s2 = out2.connect(&TargetAddr::Socket(echo)).await.unwrap();
    s2.write_all(b"cached-winner-ok").await.unwrap();
    let mut r2 = [0u8; 16];
    s2.read_exact(&mut r2).await.unwrap();
    assert_eq!(&r2, b"cached-winner-ok");
    assert_eq!(bad_hits.load(Ordering::SeqCst), 1);
    assert_eq!(good_hits.load(Ordering::SeqCst), 2);

    // Negative control: tampered 1-byte fingerprint MUST still fail closed across all candidates!
    let mut bad_fp = valid_fp;
    bad_fp.replace_range(0..2, if bad_fp.starts_with("00") { "ff" } else { "00" });
    let bad_tls_cfg = TlsConfig::new("ixigua.com")
        .with_alpn(vec![b"h2".to_vec()])
        .with_cert_sha256_pin(&bad_fp);
    let bad_transport = Arc::new(
        TlsTransport::new(mapped as Arc<dyn Transport>, bad_tls_cfg)
            .with_bootstrap_resolver(Arc::clone(&resolver)),
    );
    let out_bad = AnyTlsOutbound::with_transport("HK-BadPin", anytls_cfg, bad_transport);
    assert!(out_bad.connect(&TargetAddr::Socket(echo)).await.is_err());
    assert_eq!(srv.stats.auth_ok.load(Ordering::Relaxed), 2);

    srv.shutdown().await;
}

#[tokio::test]
async fn hostile_dns_with_many_fake_ips_is_capped_at_max_bootstrap_candidates() {
    let eof_addr = spawn_tls_eof_server().await;
    let fake_ips: Vec<IpAddr> = (1u8..=20)
        .map(|last| IpAddr::V4(Ipv4Addr::new(198, 51, 100, last)))
        .collect();
    let dns_addr = spawn_mock_udp_dns(fake_ips, vec![]).await;
    let resolver = Arc::new(
        BootstrapResolver::with_servers(vec![dns_addr])
            .with_timeouts(Duration::from_millis(800), Duration::from_secs(2)),
    );

    #[derive(Debug)]
    struct CountingEofTransport(SocketAddr, Arc<AtomicUsize>);
    impl Transport for CountingEofTransport {
        fn dial<'a>(
            &'a self,
            _addr: &'a TargetAddr,
        ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
            Box::pin(async move {
                self.1.fetch_add(1, Ordering::SeqCst);
                Ok(Box::new(TcpStream::connect(self.0).await?) as BoxedStream)
            })
        }
    }

    let attempts = Arc::new(AtomicUsize::new(0));
    let transport = TlsTransport::new(
        Arc::new(CountingEofTransport(eof_addr, Arc::clone(&attempts))),
        TlsConfig::new("ixigua.com"),
    )
    .with_bootstrap_resolver(resolver);
    let res = transport
        .dial(&TargetAddr::Domain("flood.test-relay.example".into(), 443))
        .await;
    assert!(res.is_err());
    assert_eq!(attempts.load(Ordering::SeqCst), MAX_BOOTSTRAP_CANDIDATES);
}
