//! Mandatory 6-Fault-Injection End-to-End Self-Healing Drill + Happy Eyeballs v2 + PMTU + Proxy-over-Proxy.
//!
//! Real local loopback fault simulators (zero mocks):
//! 1. UDP drop / blackhole -> escalates to verified TCP+TLS candidate with bidirectional echo proof
//! 2. DPI first-packet RST / timeout -> escalates to fragmented TCP/TLS or 443 relay with bidirectional proof
//! 3. ISP throughput throttling -> detects sub-threshold rate, escalates to unthrottled channel
//! 4. DNS pollution / bad resolution -> detects bogon/dead primary DNS, auto-switches to clean DNS
//! 5. Captive Portal HTTP 302 hijack -> enters isolated `CaptivePortalAuth` (Kill Switch stays armed!),
//!    then restores `HealthyVerified` automatically once portal auth passes
//! 6. Primary relay outage -> auto-failover to secondary 443 / decentralized relay with bidirectional proof
//!
//! Plus: Happy Eyeballs v2 (RFC 8305), PMTU blackhole clamping (`1420 -> 1280`), and Proxy-over-Proxy CONNECT.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use flx_capture::KillSwitch;
use flx_heal::{
    EscalationCandidate, EscalationTier, FailureRootCause, HealRequest, HealState, SelfHealEngine,
    happy_eyeballs_race,
};
use flx_proto::dns_wire::{DnsRecordType, decode_dns_query, encode_dns_response};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream, UdpSocket};

async fn spawn_healthy_tcp_echo() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 8192];
                while let Ok(n) = s.read(&mut buf).await {
                    if n == 0 {
                        break;
                    }
                    if s.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    addr
}

async fn spawn_udp_blackhole() -> SocketAddr {
    let sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let addr = sock.local_addr().unwrap();
    tokio::spawn(async move {
        let mut buf = [0u8; 2048];
        // Intentionally drop all incoming UDP packets (simulating UDP firewall/blackhole)
        while sock.recv_from(&mut buf).await.is_ok() {}
    });
    addr
}

async fn spawn_dpi_rst_server() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                // Read first packet and immediately drop/reset without replying (stateless DPI RST)
                let _ = s.read(&mut buf).await;
                drop(s);
            });
        }
    });
    addr
}

async fn spawn_throttled_tcp_echo(delay_per_chunk: Duration) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                if let Ok(n) = s.read(&mut buf).await
                    && n > 0
                {
                    // Simulate ISP throttling: delay response so effective kbps falls below threshold
                    tokio::time::sleep(delay_per_chunk).await;
                    let _ = s.write_all(&buf[..n]).await;
                }
            });
        }
    });
    addr
}

async fn spawn_dns_responder(answer_ip: Ipv4Addr) -> SocketAddr {
    let sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let addr = sock.local_addr().unwrap();
    tokio::spawn(async move {
        let mut buf = [0u8; 1500];
        while let Ok((n, from)) = sock.recv_from(&mut buf).await {
            if let Ok((id, qname, qtype)) = decode_dns_query(&buf[..n])
                && qtype == DnsRecordType::A as u16
                && let Ok(resp) =
                    encode_dns_response(id, &qname, qtype, &[IpAddr::V4(answer_ip)], 60)
            {
                let _ = sock.send_to(&resp, from).await;
            }
        }
    });
    addr
}

async fn spawn_http_connect_proxy() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut cli, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut hdr = Vec::new();
                let mut b = [0u8; 1];
                while hdr.len() < 4096 {
                    if cli.read(&mut b).await.unwrap_or(0) == 0 {
                        return;
                    }
                    hdr.push(b[0]);
                    if hdr.ends_with(b"\r\n\r\n") {
                        break;
                    }
                }
                let text = String::from_utf8_lossy(&hdr);
                let target = text
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("");
                if let Ok(mut upstream) = TcpStream::connect(target).await {
                    let _ = cli
                        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                        .await;
                    let _ = tokio::io::copy_bidirectional(&mut cli, &mut upstream).await;
                }
            });
        }
    });
    addr
}

#[tokio::test]
async fn fault_1_udp_blocked_and_fault_2_dpi_rst_auto_escalate_to_verified_channel() {
    let udp_drop = spawn_udp_blackhole().await;
    let dpi_rst = spawn_dpi_rst_server().await;
    let healthy_tls = spawn_healthy_tcp_echo().await;

    let mut engine = SelfHealEngine::default();
    let mut req = HealRequest::simple(
        "api.example.com:443",
        vec![
            EscalationCandidate::udp_quic("hy2-primary", "hysteria2", udp_drop),
            EscalationCandidate::tcp_tls("vless-plain", "vless_reality", dpi_rst, None),
            EscalationCandidate::tcp_tls(
                "vless-frag",
                "tls_clienthello_frag",
                healthy_tls,
                Some(64),
            ),
        ],
    );
    req.probe_timeout = Duration::from_millis(120);

    let report = engine.run_heal(&req, None).await;
    assert_eq!(report.state, HealState::HealthyVerified);
    assert!(
        report
            .detected_causes
            .contains(&FailureRootCause::UdpBlocked)
    );
    assert!(
        report
            .detected_causes
            .contains(&FailureRootCause::DpiFirstPacketRst)
    );
    assert_eq!(report.winning_candidate.as_deref(), Some("vless-frag"));
    assert_eq!(report.winning_tier, Some(EscalationTier::TcpTls));
    assert_eq!(report.verified_bidirectional_bytes, 4096);
}

#[tokio::test]
async fn fault_3_isp_throttled_escalates_to_fast_verified_channel() {
    // 4096 bytes delayed by 220ms => ~148 kbps < 500 kbps floor -> classified as IspThrottled
    let slow_server = spawn_throttled_tcp_echo(Duration::from_millis(220)).await;
    let fast_server = spawn_healthy_tcp_echo().await;

    let mut engine = SelfHealEngine::default();
    let mut req = HealRequest::simple(
        "stream.example.com:443",
        vec![
            EscalationCandidate::tcp_tls("isp-throttled-path", "anytls", slow_server, None),
            EscalationCandidate::relay_443("fast-443-wss", "wss_443", fast_server, false),
        ],
    );
    req.min_throughput_kbps = 500;
    req.probe_timeout = Duration::from_millis(600);

    let report = engine.run_heal(&req, None).await;
    assert_eq!(report.state, HealState::HealthyVerified);
    assert!(
        report
            .detected_causes
            .contains(&FailureRootCause::IspThrottled)
    );
    assert_eq!(report.winning_candidate.as_deref(), Some("fast-443-wss"));
    assert_eq!(report.winning_tier, Some(EscalationTier::Relay443));
    assert!(report.verified_throughput_kbps.unwrap_or(0) >= 500);
    assert_eq!(report.verified_bidirectional_bytes, 4096);
}

#[tokio::test]
async fn fault_4_dns_poisoned_auto_heals_via_clean_resolver() {
    let real_target = spawn_healthy_tcp_echo().await;
    // Poisoned DNS returns RFC 5737 bogon IP 198.51.100.77; clean DNS returns 127.0.0.1!
    let poisoned_dns = spawn_dns_responder(Ipv4Addr::new(198, 51, 100, 77)).await;
    let clean_dns = spawn_dns_responder(Ipv4Addr::LOCALHOST).await;

    let mut engine = SelfHealEngine::default();
    let mut req = HealRequest::simple("clean.example.com", vec![]);
    req.probe_timeout = Duration::from_millis(300);
    req.dns_heal = Some((
        "clean.example.com".to_string(),
        real_target.port(),
        poisoned_dns,
        clean_dns,
    ));

    let report = engine.run_heal(&req, None).await;
    assert_eq!(report.state, HealState::HealthyVerified);
    assert!(
        report
            .detected_causes
            .contains(&FailureRootCause::DnsPoisoned)
    );
    assert_eq!(
        report.winning_candidate.as_deref(),
        Some("dns-healed-direct")
    );
    assert_eq!(report.verified_bidirectional_bytes, 4096);
}

#[tokio::test]
async fn fault_5_captive_portal_302_isolated_auth_keeps_kill_switch_armed_then_recovers() {
    let portal_active = Arc::new(AtomicBool::new(true));
    let portal_flag = Arc::clone(&portal_active);
    let portal_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let portal_addr = portal_listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = portal_listener.accept().await {
            let active = portal_flag.load(Ordering::SeqCst);
            tokio::spawn(async move {
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf).await;
                if active {
                    let _ = s
                        .write_all(
                            b"HTTP/1.1 302 Found\r\nLocation: http://wifi.hotel.local/login\r\nContent-Length: 0\r\n\r\n",
                        )
                        .await;
                } else {
                    let _ = s.write_all(b"HTTP/1.1 204 No Content\r\n\r\n").await;
                }
            });
        }
    });

    let healthy_tunnel = spawn_healthy_tcp_echo().await;
    let ks = KillSwitch::new(true, false);
    let mut engine = SelfHealEngine::default();

    let mut req = HealRequest::simple(
        "connectivitycheck.gstatic.com",
        vec![EscalationCandidate::direct("direct-tunnel", healthy_tunnel)],
    );
    req.captive_portal_probe = Some((portal_addr, "connectivitycheck.gstatic.com".to_string()));
    req.probe_timeout = Duration::from_millis(500);

    // Phase A: Hotel Wi-Fi injects HTTP 302 -> enters isolated CaptivePortalAuth WITHOUT disarming Kill Switch!
    let rep1 = engine.run_heal(&req, Some(&ks)).await;
    assert_eq!(rep1.state, HealState::CaptivePortalAuth);
    assert!(
        rep1.detected_causes
            .contains(&FailureRootCause::CaptivePortalDetected)
    );
    assert_eq!(
        rep1.captive_portal_url.as_deref(),
        Some("http://wifi.hotel.local/login")
    );
    assert!(rep1.kill_switch_kept_armed);
    assert!(
        ks.status().armed,
        "Kill Switch MUST remain armed during portal auth"
    );

    // Phase B: User completes portal login (now returns 204) -> probe verifies HealthyVerified,
    // and SelfHealEngine MUST NOT bypass ControlPlane by mutating KillSwitch directly (P1-1)!
    portal_active.store(false, Ordering::SeqCst);
    let rep2 = engine.run_heal(&req, Some(&ks)).await;
    assert_eq!(rep2.state, HealState::HealthyVerified);
    assert_eq!(rep2.verified_bidirectional_bytes, 4096);
    assert!(
        !ks.status().tunnel_healthy,
        "SelfHealEngine must never mutate KillSwitch directly outside ControlPlane"
    );
}

#[tokio::test]
async fn fault_6_primary_relay_down_failover_plus_pmtu_happy_eyeballs_and_proxy_chain() {
    // Allocate and immediately drop a TCP listener so the port refuses connections (Primary Relay Down)
    let dead_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dead_primary_relay = dead_listener.local_addr().unwrap();
    drop(dead_listener);

    let secondary_relay = spawn_healthy_tcp_echo().await;
    let proxy_addr = spawn_http_connect_proxy().await;

    // PMTU blackhole UDP responder: drops datagrams > 1280 bytes, echoes <= 1280 bytes
    let pmtu_sock = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let pmtu_addr = pmtu_sock.local_addr().unwrap();
    tokio::spawn(async move {
        let mut buf = [0u8; 2048];
        while let Ok((n, from)) = pmtu_sock.recv_from(&mut buf).await {
            if n <= 1252 {
                let _ = pmtu_sock.send_to(&buf[..n], from).await;
            }
        }
    });

    // 1. Primary relay outage + PMTU blackhole clamp (1420 -> 1280) + secondary 443 relay failover
    let mut engine = SelfHealEngine::default();
    let mut req = HealRequest::simple(
        "relay.example.com:443",
        vec![
            EscalationCandidate::relay_443("primary-derp", "derp_443", dead_primary_relay, true),
            EscalationCandidate::relay_443(
                "secondary-decentralized-relay",
                "decentralized_relay_443",
                secondary_relay,
                false,
            ),
        ],
    );
    req.probe_timeout = Duration::from_millis(120);
    req.pmtu_probe = Some((pmtu_addr, 1420));

    let rep = engine.run_heal(&req, None).await;
    assert_eq!(rep.state, HealState::HealthyVerified);
    assert!(
        rep.detected_causes
            .contains(&FailureRootCause::PrimaryRelayDown)
    );
    assert!(
        rep.detected_causes
            .contains(&FailureRootCause::PmtuBlackhole)
    );
    assert_eq!(rep.effective_mtu, Some(1280));
    assert_eq!(rep.effective_mss, Some(1240));
    assert_eq!(
        rep.winning_candidate.as_deref(),
        Some("secondary-decentralized-relay")
    );
    assert_eq!(rep.verified_bidirectional_bytes, 4096);

    // 2. Enterprise / Campus Proxy-over-Proxy HTTP CONNECT chain
    let proxy_req = HealRequest::simple(
        "corp-target",
        vec![EscalationCandidate::http_connect_chain(
            "campus-proxy-chain",
            proxy_addr,
            "127.0.0.1",
            secondary_relay.port(),
        )],
    );
    let proxy_rep = engine.run_heal(&proxy_req, None).await;
    assert_eq!(proxy_rep.state, HealState::HealthyVerified);
    assert_eq!(
        proxy_rep.winning_protocol.as_deref(),
        Some("http_connect_proxy_chain")
    );
    assert_eq!(proxy_rep.verified_bidirectional_bytes, 4096);

    // 3. Happy Eyeballs v2 (RFC 8305) concurrent IPv6/IPv4 race
    let dead_v4 = dead_primary_relay;
    let (winner, _stream, _ms) = happy_eyeballs_race(
        &[dead_v4, secondary_relay],
        Duration::from_millis(20),
        Duration::from_millis(500),
    )
    .await
    .expect("Happy Eyeballs selects live listener");
    assert_eq!(winner, secondary_relay);
}
