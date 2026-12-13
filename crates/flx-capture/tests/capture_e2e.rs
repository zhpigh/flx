use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use flx_capture::{
    GuardCheckResult, InMemorySysProxyDriver, InterfaceKind, KillSwitch, KillSwitchDecision,
    L3FastPathRouter, L3RouteDecision, L3TunnelKind, MixedInboundHandle, MixedRoutingState,
    NetworkContext, NftablesTproxyConfig, OsSysProxyDriver, ProxyEndpoint, ProxySnapshot,
    SceneManager, SysProxyManager, TunConfig, TunDevice, VirtualTunDevice,
    generate_nftables_tproxy_rules,
};
use flx_core::outbound::{BoxFuture, BoxedStream, DirectOutbound};
use flx_core::{
    Outbound, OutboundError, OutboundProtocol, RouteQuery, RouteRule, RoutingEngine, RoutingMode,
    RuleExpr, TargetAddr,
};
use flx_proto::build_test_ipv4_packet;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// Test outbound that redirects any domain target to a real local echo TCP server,
/// letting us test domain-based routing and selective connection invalidation over real loopback TCP.
#[derive(Debug)]
struct RedirectToEchoOutbound {
    name: String,
    echo_addr: SocketAddr,
}

impl Outbound for RedirectToEchoOutbound {
    fn name(&self) -> &str {
        &self.name
    }

    fn protocol(&self) -> OutboundProtocol {
        OutboundProtocol::Direct
    }

    fn connect<'a>(
        &'a self,
        _target: &'a TargetAddr,
    ) -> BoxFuture<'a, Result<BoxedStream, OutboundError>> {
        let addr = self.echo_addr;
        Box::pin(async move {
            let s = TcpStream::connect(addr).await?;
            Ok(Box::new(s) as BoxedStream)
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

async fn open_http_connect(proxy: SocketAddr, target_host: &str, target_port: u16) -> TcpStream {
    let mut s = TcpStream::connect(proxy).await.unwrap();
    let req = format!(
        "CONNECT {target_host}:{target_port} HTTP/1.1\r\nHost: {target_host}:{target_port}\r\n\r\n"
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    let mut b = [0u8; 1];
    while !buf.ends_with(b"\r\n\r\n") {
        s.read_exact(&mut b).await.unwrap();
        buf.push(b[0]);
    }
    assert!(String::from_utf8_lossy(&buf).contains(" 200"));
    s
}

async fn open_socks5_domain(proxy: SocketAddr, domain: &str, port: u16) -> TcpStream {
    let mut s = TcpStream::connect(proxy).await.unwrap();
    s.write_all(&[0x05, 0x01, 0x00]).await.unwrap();
    let mut resp = [0u8; 2];
    s.read_exact(&mut resp).await.unwrap();
    assert_eq!(resp, [0x05, 0x00]);
    let mut req = vec![0x05, 0x01, 0x00, 0x03, domain.len() as u8];
    req.extend_from_slice(domain.as_bytes());
    req.extend_from_slice(&port.to_be_bytes());
    s.write_all(&req).await.unwrap();
    let mut rep = [0u8; 10];
    s.read_exact(&mut rep).await.unwrap();
    assert_eq!(rep[1], 0x00);
    s
}

#[tokio::test]
async fn mixed_inbound_real_multi_stream_selective_connection_invalidation_e2e() {
    let echo_addr = spawn_echo_server().await;

    // Rule mode: `stay.local` always routes to `out_a`, default routes to `out_a`.
    let stay_rule = RouteRule {
        id: "rule_stay".to_string(),
        expr: RuleExpr::DomainExact("stay.local".to_string()),
        outbound: "out_a".to_string(),
    };
    let engine_v1 = RoutingEngine::compile(std::slice::from_ref(&stay_rule), "out_a");
    let mut outbounds: HashMap<String, Arc<dyn Outbound>> = HashMap::new();
    outbounds.insert(
        "out_a".to_string(),
        Arc::new(RedirectToEchoOutbound {
            name: "out_a".to_string(),
            echo_addr,
        }),
    );
    outbounds.insert(
        "out_b".to_string(),
        Arc::new(RedirectToEchoOutbound {
            name: "out_b".to_string(),
            echo_addr,
        }),
    );
    outbounds.insert(
        "direct".to_string(),
        Arc::new(DirectOutbound::new("direct")),
    );

    let mixed = MixedInboundHandle::start(
        ([127, 0, 0, 1], 0).into(),
        MixedRoutingState::new(engine_v1, RoutingMode::Rule, "out_a", outbounds),
        KillSwitch::new(true, true),
    )
    .await
    .unwrap();

    // Establish Stream A (HTTP CONNECT -> stay.local) and Stream B (SOCKS5 -> switch.local)
    let mut stream_a = open_http_connect(mixed.listen_addr, "stay.local", 443).await;
    let mut stream_b = open_socks5_domain(mixed.listen_addr, "switch.local", 443).await;

    // Verify both streams pass live bidirectional traffic before route change
    stream_a.write_all(b"ping-A1").await.unwrap();
    let mut got_a1 = [0u8; 7];
    stream_a.read_exact(&mut got_a1).await.unwrap();
    assert_eq!(&got_a1, b"ping-A1");

    stream_b.write_all(b"ping-B1").await.unwrap();
    let mut got_b1 = [0u8; 7];
    stream_b.read_exact(&mut got_b1).await.unwrap();
    assert_eq!(&got_b1, b"ping-B1");
    assert_eq!(mixed.tracker().active_count(), 2);

    // Switch default outbound from `out_a` -> `out_b` while keeping `stay.local -> out_a`!
    // Stream A (`stay.local`) keeps `out_a` (UNCHANGED -> PRESERVED).
    // Stream B (`switch.local`) changes `out_a` -> `out_b` (CHANGED -> IMMEDIATELY INVALIDATED).
    let engine_v2 = RoutingEngine::compile(&[stay_rule], "out_b");
    let report = mixed
        .update_routing_and_reconcile(engine_v2, RoutingMode::Rule, "out_b".to_string(), None)
        .await;
    assert_eq!(report.total_active, 2);
    assert_eq!(report.invalidated_ids.len(), 1);
    assert_eq!(report.preserved_ids.len(), 1);

    // Stream B MUST be disconnected immediately (EOF or error on read)
    let mut probe_b = [0u8; 16];
    let res_b = tokio::time::timeout(Duration::from_secs(2), stream_b.read(&mut probe_b))
        .await
        .unwrap();
    assert!(matches!(res_b, Ok(0) | Err(_)));

    // Stream A MUST continue exchanging data losslessly!
    stream_a.write_all(b"ping-A2-alive").await.unwrap();
    let mut got_a2 = [0u8; 13];
    stream_a.read_exact(&mut got_a2).await.unwrap();
    assert_eq!(&got_a2, b"ping-A2-alive");

    // Also verify plain HTTP proxy request works on the exact same Mixed port
    let http_target = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let http_addr = http_target.local_addr().unwrap();
    let srv_task = tokio::spawn(async move {
        let (mut sock, _) = http_target.accept().await.unwrap();
        let mut req_buf = [0u8; 256];
        let _ = sock.read(&mut req_buf).await;
        let _ = sock
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nOK")
            .await;
    });
    // Switch to Direct mode so plain HTTP hits http_addr directly
    let _ = mixed
        .update_routing_and_reconcile(
            RoutingEngine::compile(&[], "direct"),
            RoutingMode::Direct,
            "direct".to_string(),
            None,
        )
        .await;
    let mut plain_http = TcpStream::connect(mixed.listen_addr).await.unwrap();
    let http_req = format!("GET http://{http_addr}/ping HTTP/1.1\r\nHost: {http_addr}\r\n\r\n");
    plain_http.write_all(http_req.as_bytes()).await.unwrap();
    let mut http_resp = vec![0u8; 64];
    let n = plain_http.read(&mut http_resp).await.unwrap();
    assert!(String::from_utf8_lossy(&http_resp[..n]).ends_with("OK"));
    srv_task.await.unwrap();

    mixed.shutdown().await;
}

#[test]
fn sysproxy_atomic_snapshot_idempotency_guard_and_exact_restore() {
    let original = ProxySnapshot {
        http: Some(ProxyEndpoint {
            host: "corp-proxy.local".to_string(),
            port: 3128,
            bypass: vec!["localhost".to_string()],
        }),
        https: None,
        socks: None,
        captured_at_ms: 1000,
    };
    let driver = Arc::new(InMemorySysProxyDriver::new(original.clone()));

    {
        let mut mgr = SysProxyManager::new(driver.clone(), true);
        let desired = ProxyEndpoint {
            host: "127.0.0.1".to_string(),
            port: 7890,
            bypass: vec!["127.0.0.1".to_string(), "localhost".to_string()],
        };

        // 1. First enable mutates OS proxy and snapshots original
        assert!(mgr.enable_and_snapshot(desired.clone()).unwrap());
        assert_eq!(driver.apply_call_count(), 1);
        assert!(driver.current_snapshot().matches_endpoint(&desired));

        // 2. Second identical enable is idempotent (0 extra apply calls)
        assert!(!mgr.enable_and_snapshot(desired.clone()).unwrap());
        assert_eq!(driver.apply_call_count(), 1);
        assert_eq!(mgr.check_guard().unwrap(), GuardCheckResult::Intact);

        // 3. Simulate external tampering -> Proxy Guard detects and self-heals
        driver.simulate_external_tamper(ProxySnapshot::default());
        assert_eq!(
            mgr.check_guard().unwrap(),
            GuardCheckResult::TamperedAndRestored
        );
        assert_eq!(mgr.tamper_event_count(), 1);
        assert!(driver.current_snapshot().matches_endpoint(&desired));
        // Drop triggers exact restoration!
    }

    assert_eq!(driver.restore_call_count(), 1);
    assert_eq!(driver.current_snapshot(), original);

    // Also verify platform command generator produces non-empty OS commands
    let os_drv = OsSysProxyDriver::default();
    let cmds = os_drv.enable_commands(&ProxyEndpoint {
        host: "127.0.0.1".into(),
        port: 7890,
        bypass: vec!["localhost".into()],
    });
    assert!(!cmds.is_empty());
}

#[tokio::test]
async fn tun_l3_fastpath_nftables_killswitch_and_scene_manager() {
    // 1. VirtualTunDevice packet exchange
    let (mut dev_a, mut dev_b) = VirtualTunDevice::pair(TunConfig::default(), 32);
    let wg_pkt = build_test_ipv4_packet([198, 18, 0, 1], [198, 51, 100, 10], b"l3-wg");
    assert_eq!(dev_a.write_packet(&wg_pkt).unwrap(), wg_pkt.len());
    let recvd = dev_b.read_packet_async().await.unwrap();
    assert_eq!(recvd, wg_pkt);

    // 2. Linux nftables TProxy ruleset generator
    let nft = generate_nftables_tproxy_rules(&NftablesTproxyConfig::default());
    assert!(nft.contains("table inet flx_tproxy"));
    assert!(nft.contains("tproxy to :7893"));
    assert!(nft.contains("127.0.0.0/8"));

    // 3. L3 zero-unpack fast-path router + Kill Switch with Anti-Self-Lockout pin exemption
    let ks = KillSwitch::new(true, true);
    let mut l3 = L3FastPathRouter::new(ks.clone());
    l3.register_l3_endpoint(
        "198.51.100.10:51820".parse().unwrap(),
        "wg-fast".to_string(),
        L3TunnelKind::WireGuard,
    );
    assert_eq!(
        l3.classify_packet(&wg_pkt),
        L3RouteDecision::DirectBypassL3 {
            outbound: "wg-fast".to_string(),
            tunnel_kind: L3TunnelKind::WireGuard,
            dst_ip: IpAddr::V4(Ipv4Addr::new(198, 51, 100, 10)),
        }
    );

    // Non-L3 destination routes to userspace stack
    let normal_pkt = build_test_ipv4_packet([198, 18, 0, 1], [93, 184, 216, 34], b"tcp");
    assert!(matches!(
        l3.classify_packet(&normal_pkt),
        L3RouteDecision::UserspaceStack { .. }
    ));

    // Drop tunnel health -> Kill Switch blocks normal traffic, but ALWAYS allows pinned endpoints!
    ks.set_tunnel_healthy(false);
    assert!(matches!(
        l3.classify_packet(&normal_pkt),
        L3RouteDecision::DropKillSwitch { .. }
    ));
    let pinned_llm = RouteQuery {
        domain: Some("api.openai.com".to_string()),
        ip: None,
    };
    assert!(matches!(
        ks.check_query(&pinned_llm),
        KillSwitchDecision::AllowPinned { .. }
    ));
    let pinned_loopback_pkt = build_test_ipv4_packet([127, 0, 0, 1], [127, 0, 0, 1], b"local");
    assert!(matches!(
        l3.classify_packet(&pinned_loopback_pkt),
        L3RouteDecision::UserspaceStack { .. }
    ));

    // 4. SceneManager automatic environment switching without spurious flaps
    let mut scene = SceneManager::default();
    let t1 = scene.evaluate(NetworkContext {
        ssid: Some("CafeFreeWiFi".to_string()),
        interface: InterfaceKind::Wifi,
        gateway_ip: None,
    });
    assert!(t1.changed);
    assert_eq!(t1.target_mode, RoutingMode::Global);

    // Repeated identical context does not flap
    let t1_repeat = scene.evaluate(NetworkContext {
        ssid: Some("CafeFreeWiFi".to_string()),
        interface: InterfaceKind::Wifi,
        gateway_ip: None,
    });
    assert!(!t1_repeat.changed);

    let t2 = scene.evaluate(NetworkContext {
        ssid: Some("HomeDirect".to_string()),
        interface: InterfaceKind::Wifi,
        gateway_ip: None,
    });
    assert!(t2.changed);
    assert_eq!(t2.target_mode, RoutingMode::Direct);
}
