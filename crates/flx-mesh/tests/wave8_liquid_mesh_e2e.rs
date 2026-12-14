//! Wave 8A Liquid Mesh real E2E tests (zero mocks: real loopback TCP multi-hop cascades,
//! sub-second failover, per-destination independent egress & QoS lane separation).

use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Instant;

use flx_core::QosClass;
use flx_mesh::{
    EgressAdvertisement, EgressTruth, LinkMetrics, LiquidMedium, LiquidMeshEngine, LiquidPeerNode,
    LiquidRouteKind, ShareEgressPolicy, TargetProbeMetric, UpstreamProxyCandidate,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

async fn spawn_target_service(tag: &'static str) -> (SocketAddr, oneshot::Sender<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind target");
    let addr = listener.local_addr().unwrap();
    let (stop_tx, mut stop_rx) = oneshot::channel();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = &mut stop_rx => break,
                res = listener.accept() => {
                    let Ok((mut sock, _)) = res else { break };
                    tokio::spawn(async move {
                        let mut buf = [0u8; 256];
                        if let Ok(n) = sock.read(&mut buf).await && n > 0 {
                            let req = String::from_utf8_lossy(&buf[..n]);
                            let _ = sock.write_all(format!("TARGET[{tag}]:{req}").as_bytes()).await;
                        }
                    });
                }
            }
        }
    });
    (addr, stop_tx)
}

/// Real loopback cascade hop node: reads `NEXT <peer_id...>\n` or `EGRESS\n` and proxies
/// bidirectionally while preserving any buffered payload bytes inside `BufReader`.
async fn spawn_cascade_node(
    routes: HashMap<String, SocketAddr>,
    egress_target: Option<SocketAddr>,
) -> (SocketAddr, oneshot::Sender<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind hop");
    let addr = listener.local_addr().unwrap();
    let (stop_tx, mut stop_rx) = oneshot::channel();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = &mut stop_rx => break,
                res = listener.accept() => {
                    let Ok((sock, _)) = res else { break };
                    let routes_c = routes.clone();
                    tokio::spawn(async move {
                        let mut reader = BufReader::new(sock);
                        let mut first_line = String::new();
                        if reader.read_line(&mut first_line).await.unwrap_or(0) == 0 {
                            return;
                        }
                        if let Some(rest) = first_line.trim().strip_prefix("NEXT ") {
                            let mut parts = rest.splitn(2, ' ');
                            let next_hop = parts.next().unwrap_or("");
                            let remainder = parts.next().unwrap_or("");
                            let Some(&addr) = routes_c.get(next_hop) else { return };
                            let Ok(mut upstream) = TcpStream::connect(addr).await else { return };
                            let hdr = if remainder.is_empty() {
                                "EGRESS\n".to_string()
                            } else {
                                format!("NEXT {remainder}\n")
                            };
                            let _ = upstream.write_all(hdr.as_bytes()).await;
                            let _ = tokio::io::copy_bidirectional(&mut reader, &mut upstream).await;
                        } else if first_line.trim() == "EGRESS"
                            && let Some(taddr) = egress_target
                            && let Ok(mut upstream) = TcpStream::connect(taddr).await
                        {
                            let _ = tokio::io::copy_bidirectional(&mut reader, &mut upstream).await;
                        }
                    });
                }
            }
        }
    });
    (addr, stop_tx)
}

async fn dial_liquid_cascade(
    hops: &[String],
    addrs: &HashMap<String, SocketAddr>,
    payload: &[u8],
) -> String {
    assert!(hops.len() >= 2, "cascade requires at least 2 nodes");
    let mut stream = TcpStream::connect(addrs[&hops[1]])
        .await
        .expect("connect first cascade hop");
    let hdr = if hops.len() > 2 {
        format!("NEXT {}\n", hops[2..].join(" "))
    } else {
        "EGRESS\n".to_string()
    };
    stream.write_all(hdr.as_bytes()).await.unwrap();
    stream.write_all(payload).await.unwrap();
    stream.shutdown().await.unwrap();
    let mut out = String::new();
    stream.read_to_string(&mut out).await.unwrap();
    out
}

fn verified_peer(node_id: &str, can_reach: bool, rtt: u32, jit: u32, bw: u32) -> LiquidPeerNode {
    LiquidPeerNode {
        node_id: node_id.to_string(),
        pubkey_verified: true,
        egress: EgressAdvertisement {
            can_reach_internet: can_reach,
            egress_truth: if can_reach {
                EgressTruth::Verified
            } else {
                EgressTruth::Unreachable
            },
            share_egress: ShareEgressPolicy::Auto,
            default_rtt_ms: rtt,
            default_jitter_ms: jit,
            default_throughput_kbps: bw,
            ..EgressAdvertisement::default()
        },
    }
}

fn probe(
    pat: &str,
    rtt: u32,
    jit: u32,
    loss: u16,
    bw: u32,
    truth: EgressTruth,
) -> TargetProbeMetric {
    TargetProbeMetric {
        target_pattern: pat.into(),
        rtt_ms: rtt,
        jitter_ms: jit,
        loss_bps: loss,
        throughput_kbps: bw,
        truth,
        verified_at_ms: 2_000,
    }
}

#[tokio::test]
async fn e2e_1_multi_hop_cascade_one_online_all_online_and_subsecond_failover() {
    let (target_addr, _stop_target) = spawn_target_service("global-api").await;
    let (addr_c, stop_c) = spawn_cascade_node(HashMap::new(), Some(target_addr)).await;
    let (addr_d, _stop_d) = spawn_cascade_node(HashMap::new(), Some(target_addr)).await;
    let b_routes = HashMap::from([("node-c".into(), addr_c), ("node-d".into(), addr_d)]);
    let (addr_b, _stop_b) = spawn_cascade_node(b_routes, None).await;
    let addrs = HashMap::from([
        ("node-b".into(), addr_b),
        ("node-c".into(), addr_c),
        ("node-d".into(), addr_d),
    ]);

    let mut engine = LiquidMeshEngine::new("node-a");
    engine.set_local_egress(EgressAdvertisement::offline());
    engine.upsert_peer(verified_peer("node-b", false, 0, 0, 0));
    engine.upsert_peer(verified_peer("node-c", true, 18, 2, 150_000));
    engine.upsert_peer(verified_peer("node-d", true, 35, 4, 100_000));

    let mut ab = LinkMetrics::new(4, 1, 0, 500_000, LiquidMedium::LanDirect, 1_000);
    ab.observe_rtt_sample(5, 1_010);
    engine.upsert_bidirectional_edge("node-a", "node-b", ab);
    let p2p = |rtt, jit, bw| LinkMetrics::new(rtt, jit, 0, bw, LiquidMedium::P2pUdp, 1_000);
    engine.upsert_bidirectional_edge("node-b", "node-c", p2p(8, 1, 300_000));
    engine.upsert_bidirectional_edge("node-b", "node-d", p2p(14, 2, 200_000));

    let fwd = engine
        .find_best_peer_path("node-a", "node-c", QosClass::ControlTunnel)
        .unwrap();
    let rev = engine
        .find_best_peer_path("node-c", "node-a", QosClass::ControlTunnel)
        .unwrap();
    assert_eq!(fwd.hops, vec!["node-a", "node-b", "node-c"]);
    assert_eq!(rev.hops, vec!["node-c", "node-b", "node-a"]);

    let d1 = engine
        .route_target("api.global.example", QosClass::ControlTunnel, 1_000)
        .unwrap();
    assert_eq!(d1.selected_kind, LiquidRouteKind::PeerMultiHopCascade);
    assert_eq!(d1.hops, vec!["node-a", "node-b", "node-c"]);
    assert_eq!(d1.end_state_truth, EgressTruth::Verified);
    assert_eq!(
        dial_liquid_cascade(&d1.hops, &addrs, b"hello-via-c").await,
        "TARGET[global-api]:hello-via-c"
    );

    let t_failover = Instant::now();
    let _ = stop_c.send(());
    engine.mark_edge_health("node-b", "node-c", false);
    let d2 = engine
        .route_target("api.global.example", QosClass::ControlTunnel, 1_050)
        .unwrap();
    assert_eq!(d2.selected_kind, LiquidRouteKind::PeerMultiHopCascade);
    assert_eq!(d2.hops, vec!["node-a", "node-b", "node-d"]);
    assert_eq!(d2.end_state_truth, EgressTruth::Verified);
    assert_eq!(
        dial_liquid_cascade(&d2.hops, &addrs, b"hello-via-d").await,
        "TARGET[global-api]:hello-via-d"
    );
    assert!(t_failover.elapsed().as_millis() < 1_000);
}

#[test]
fn e2e_2_per_destination_independent_egress_and_qos_lane_separation() {
    let mut engine = LiquidMeshEngine::new("local-mac");
    engine.set_local_egress(EgressAdvertisement {
        can_reach_internet: true,
        egress_truth: EgressTruth::Verified,
        target_metrics: vec![
            probe("cn-site.example", 12, 1, 0, 200_000, EgressTruth::Verified),
            probe(
                "api-us.example",
                240,
                28,
                250,
                15_000,
                EgressTruth::Verified,
            ),
            probe("media.example", 0, 0, 10_000, 0, EgressTruth::Unreachable),
            probe("eu-only.example", 0, 0, 10_000, 0, EgressTruth::Unreachable),
        ],
        ..EgressAdvertisement::default()
    });

    let mut peer_us = verified_peer("peer-us", true, 35, 2, 8_000);
    peer_us.egress.target_metrics = vec![
        probe("api-us.example", 14, 1, 0, 50_000, EgressTruth::Verified),
        probe("media.example", 12, 1, 0, 8_000, EgressTruth::Verified),
    ];
    engine.upsert_peer(peer_us);
    let m = |rtt, jit, bw, med| LinkMetrics::new(rtt, jit, 0, bw, med, 2_000);
    engine.upsert_bidirectional_edge(
        "local-mac",
        "peer-us",
        m(15, 1, 20_000, LiquidMedium::Ipv6Direct),
    );

    engine.upsert_peer(verified_peer("peer-relay", false, 0, 0, 0));
    let mut peer_fiber = verified_peer("peer-fiber", true, 45, 14, 500_000);
    peer_fiber.egress.target_metrics = vec![probe(
        "media.example",
        40,
        12,
        0,
        500_000,
        EgressTruth::Verified,
    )];
    engine.upsert_peer(peer_fiber);
    engine.upsert_bidirectional_edge(
        "local-mac",
        "peer-relay",
        m(12, 3, 600_000, LiquidMedium::P2pUdp),
    );
    engine.upsert_bidirectional_edge(
        "peer-relay",
        "peer-fiber",
        m(18, 4, 600_000, LiquidMedium::P2pUdp),
    );

    engine.upsert_upstream(UpstreamProxyCandidate {
        name: "Clash-EU-01".into(),
        region_tags: vec!["eu".into()],
        metrics: m(22, 2, 120_000, LiquidMedium::P2pUdp),
        truth: EgressTruth::Verified,
        target_metrics: vec![probe(
            "eu-only.example",
            8,
            1,
            0,
            120_000,
            EgressTruth::Verified,
        )],
    });

    let d_cn = engine
        .route_target("cn-site.example", QosClass::ControlTunnel, 2_000)
        .unwrap();
    assert_eq!(d_cn.selected_kind, LiquidRouteKind::LocalDirect);
    assert_eq!(d_cn.hops, vec!["local-mac"]);

    let d_us = engine
        .route_target("api-us.example", QosClass::ControlTunnel, 2_000)
        .unwrap();
    assert_eq!(d_us.selected_kind, LiquidRouteKind::PeerSingleHopEgress);
    assert_eq!(d_us.hops, vec!["local-mac", "peer-us"]);

    let d_ctrl = engine
        .route_target("media.example", QosClass::ControlTunnel, 2_000)
        .unwrap();
    assert_eq!(d_ctrl.hops, vec!["local-mac", "peer-us"]);

    let d_bulk = engine
        .route_target("media.example", QosClass::ObjectStream, 2_000)
        .unwrap();
    assert_eq!(d_bulk.selected_kind, LiquidRouteKind::PeerMultiHopCascade);
    assert_eq!(d_bulk.hops, vec!["local-mac", "peer-relay", "peer-fiber"]);

    let d_eu = engine
        .route_target("eu-only.example", QosClass::ControlTunnel, 2_000)
        .unwrap();
    assert_eq!(d_eu.selected_kind, LiquidRouteKind::UpstreamProxy);
    assert_eq!(d_eu.hops, vec!["local-mac", "upstream:Clash-EU-01"]);
}
