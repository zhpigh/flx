//! Wave 22 Zero-Mock Negative-Control Regression Suite (flx-core):
//! - P1-1: AutoQuarantine all-quarantined last-resort probe fallback (earliest cooldown, tie-breakers,
//!   placeholder exclusion, zero direct downgrade, zero cross-region drift, bounded single probe)
//! - P1-2: reset_for_network_recovery clears quarantine_reason, quarantine_strikes, ema_jitter_ms;
//!   HalfOpen probe recovery resets jitter baseline without 2x re-quarantine
//! - P1-3: DnsHealthWatchdog IPv4-mapped IPv6 unwrap, CGNAT/0.0.0.0/8/240/4/fec0::/10 bogon block,
//!   and UnifiedDnsEngine overseas encrypted fallback (zero plaintext domestic UDP downgrade)
//! - P2-3: DnsWatchdogConfig >= 1s cooldown clamping, empty bootstrap fallback, ProbingRecovery
//!   fallback_switches increment, and AutoQuarantine circuit_open_count vs quarantined_count
//! - P2-6: IsolatedProxyManager propagates shutdown_rx to terminate open idle client connections

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use flx_core::outbound::DirectOutbound;
use flx_core::{
    AdaptiveNodeScorer, AdaptiveScorerConfig, AutoQuarantineConfig, CircuitStateKind,
    DnsAnomalyKind, DnsHealthState, DnsHealthWatchdog, DnsWatchdogConfig, IsolatedProxyManager,
    OutboundNode, OutboundProtocol, QuarantineReason, UnifiedDnsConfig, UnifiedDnsEngine,
    resolve_policy_target_adaptive, select_best_outbound_adaptive,
    summarize_subscription_health_at,
};
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;

fn proxy_node(name: &str, group: &str, rtt: u64) -> OutboundNode {
    OutboundNode {
        name: name.to_string(),
        protocol: OutboundProtocol::Vless,
        server: "203.0.113.10".to_string(),
        port: 443,
        credential_ref: None,
        group: Some(group.to_string()),
        last_rtt_ms: Some(rtt),
        transport_options: Default::default(),
    }
}

#[test]
fn p1_1_all_quarantined_selects_earliest_cooldown_last_resort_no_placeholder_no_drift() {
    let scorer = AdaptiveNodeScorer::with_config(AdaptiveScorerConfig {
        max_nodes: 32,
        failure_threshold: 2,
        base_cooldown: Duration::from_secs(10),
        max_cooldown: Duration::from_secs(60),
        ema_alpha: 0.30,
        half_open_probe_timeout: Duration::from_secs(15),
    })
    .with_quarantine_config(AutoQuarantineConfig {
        consecutive_failure_threshold: 3,
        max_jitter_ms: 150.0,
        base_cooldown: Duration::from_secs(60),
        max_cooldown: Duration::from_secs(600),
    });

    let t0 = Instant::now();
    // Quarantine JP-Early at t0 (cooldown = t0 + 60s), JP-Late at t0 + 5s (cooldown = t0 + 65s)
    for _ in 0..3 {
        scorer.record_failure_at("JP-Early", t0);
    }
    for _ in 0..3 {
        scorer.record_failure_at("JP-Late", t0 + Duration::from_secs(5));
    }
    assert!(scorer.is_quarantined_at("JP-Early", t0 + Duration::from_secs(10)));
    assert!(scorer.is_quarantined_at("JP-Late", t0 + Duration::from_secs(10)));

    let cands = vec![
        "Traffic Reset: 10 Days Left".to_string(),
        "JP-Late".to_string(),
        "JP-Early".to_string(),
    ];
    let lat = HashMap::from([("JP-Late".to_string(), 10), ("JP-Early".to_string(), 80)]);

    // Must NOT return empty list; picks earliest cooldown (JP-Early), excludes placeholder
    let picked = scorer.select_with_hysteresis_at(&cands, None, &lat, t0 + Duration::from_secs(10));
    assert_eq!(picked, vec!["JP-Early".to_string()]);

    // Bounded single probe: first try_begin_attempt succeeds, second concurrent probe blocked
    assert!(scorer.try_begin_attempt_at("JP-Early", t0 + Duration::from_secs(10)));
    assert!(!scorer.try_begin_attempt_at("JP-Early", t0 + Duration::from_secs(10)));

    // Calling select again while probe is in flight MUST NOT unlock JP-Late
    let picked_again =
        scorer.select_with_hysteresis_at(&cands, None, &lat, t0 + Duration::from_secs(10));
    assert_eq!(picked_again, vec!["JP-Early".to_string()]);
    assert_eq!(
        scorer.circuit_state_at("JP-Late", t0 + Duration::from_secs(10)),
        CircuitStateKind::Open
    );

    // Placeholder-only candidate list MUST still return empty (fail-closed)
    let only_banners = vec!["Traffic Reset: 10 Days Left".to_string()];
    assert!(
        scorer
            .select_with_hysteresis_at(&only_banners, None, &lat, t0 + Duration::from_secs(10))
            .is_empty()
    );

    // Tie-breaking check: same cooldown_until -> fewest strikes -> lowest fallback_rtt -> name
    let scorer2 = AdaptiveNodeScorer::new().with_quarantine_config(AutoQuarantineConfig {
        consecutive_failure_threshold: 1,
        max_jitter_ms: 200.0,
        base_cooldown: Duration::from_secs(60),
        max_cooldown: Duration::from_secs(600),
    });
    scorer2.record_failure_at("SG-B", t0); // 1 strike, cooldown = t0 + 60s
    scorer2.record_failure_at("SG-A", t0); // 1 strike, cooldown = t0 + 60s
    let lat2 = HashMap::from([("SG-B".to_string(), 25), ("SG-A".to_string(), 90)]);
    let tie_pick = scorer2.select_with_hysteresis_at(
        &["SG-A".into(), "SG-B".into()],
        None,
        &lat2,
        t0 + Duration::from_secs(1),
    );
    assert_eq!(tie_pick, vec!["SG-B".to_string()]);

    // Anti-drift: auto:JP with all JP quarantined & US healthy stays strictly in JP (never US/direct)
    let nodes = vec![
        proxy_node("JP-Early", "sub-a", 80),
        proxy_node("US-Healthy", "sub-a", 20),
    ];
    let scorer3 = AdaptiveNodeScorer::new();
    for _ in 0..3 {
        scorer3.record_failure_at("JP-Early", t0);
    }
    scorer3.record_success_at("US-Healthy", 20, t0);
    let out = resolve_policy_target_adaptive("auto:JP", &nodes, &lat, &HashSet::new(), &scorer3);
    assert_eq!(out.resolved_outbound.as_deref(), Some("JP-Early"));
    assert!(!out.fail_closed);
    assert_eq!(
        select_best_outbound_adaptive(&[proxy_node("JP-Early", "sub-a", 80)], None, &lat, &scorer3)
            .as_deref(),
        Some("JP-Early")
    );
}

#[test]
fn p1_2_network_recovery_clears_jitter_strikes_reason_without_re_quarantine() {
    let scorer = AdaptiveNodeScorer::new().with_quarantine_config(AutoQuarantineConfig {
        consecutive_failure_threshold: 3,
        max_jitter_ms: 100.0,
        base_cooldown: Duration::from_secs(60),
        max_cooldown: Duration::from_secs(600),
    });
    let t0 = Instant::now();
    for rtt in [20u64, 900, 15, 950, 20, 920] {
        scorer.record_success_at("JP-1", rtt, t0);
    }
    assert!(scorer.is_quarantined_at("JP-1", t0));
    assert_eq!(
        scorer.quarantine_reason("JP-1"),
        Some(QuarantineReason::HighJitter)
    );

    let reset_count = scorer.reset_for_network_recovery();
    assert_eq!(reset_count, 1);
    assert_eq!(scorer.quarantine_reason("JP-1"), None);
    assert!(!scorer.is_quarantined_at("JP-1", t0));

    // First clean probe after network recovery MUST restore Closed and NEVER 2x re-quarantine
    let t1 = t0 + Duration::from_secs(1);
    scorer.record_success_at("JP-1", 20, t1);
    assert!(!scorer.is_quarantined_at("JP-1", t1));
    assert_eq!(scorer.quarantine_reason("JP-1"), None);
    assert_eq!(
        scorer.circuit_state_at("JP-1", t1),
        CircuitStateKind::Closed
    );
}

#[test]
fn p1_3_and_p2_3_dns_watchdog_ipv4_mapped_bogon_overseas_encryption_and_edge_cases() {
    // Zero cooldown clamped to >= 1s; empty bootstrap falls back safely to primary
    let wd = DnsHealthWatchdog::new(DnsWatchdogConfig {
        failure_threshold: 1,
        recovery_success_threshold: 1,
        fallback_cooldown: Duration::ZERO,
        bootstrap_upstreams: vec![],
        overseas_bootstrap_upstreams: vec![
            "223.5.5.5:53".into(), // plaintext MUST be ignored for overseas fallback
            "https://9.9.9.9/dns-query".into(),
            "tls://1.1.1.1:853".into(),
        ],
        ..DnsWatchdogConfig::default()
    });
    let t0 = Instant::now();

    // IPv4-mapped IPv6 Fake-IP (::ffff:198.18.0.42) -> FakeIpLoopback
    let mapped_fake: IpAddr = "::ffff:198.18.0.42".parse().unwrap();
    assert_eq!(
        wd.observe_upstream_answer_at(mapped_fake, true, t0),
        Err(DnsAnomalyKind::FakeIpLoopback)
    );
    // Clamped >= 1s cooldown keeps state in FallbackBootstrap at t0 (not immediately ProbingRecovery)
    assert_eq!(wd.snapshot_at(t0).state, DnsHealthState::FallbackBootstrap);
    assert_eq!(wd.snapshot_at(t0).fallback_switches, 1);

    // Empty domestic bootstrap falls back to primary instead of returning []
    let primary_cn = vec!["114.114.114.114:53".to_string()];
    assert_eq!(wd.effective_upstreams_at(&primary_cn, t0), primary_cn);

    // Overseas fallback strictly returns encrypted upstreams only (filters out plaintext 223.5.5.5:53)
    let primary_os = vec!["https://1.1.1.1/dns-query".to_string()];
    assert_eq!(
        wd.effective_overseas_upstreams_at(&primary_os, t0),
        vec![
            "https://9.9.9.9/dns-query".to_string(),
            "tls://1.1.1.1:853".to_string()
        ]
    );

    // IPv4-mapped loopback/private + CGNAT 100.64/10 + 0.0.0.0/8 + 240/4 + IPv6 fec0::/10
    for bogon in [
        "::ffff:127.0.0.1",
        "::ffff:10.0.0.1",
        "100.64.0.1",
        "100.127.255.254",
        "0.1.2.3",
        "240.0.0.1",
        "fec0::1",
    ] {
        let ip: IpAddr = bogon.parse().unwrap();
        assert_eq!(
            wd.inspect_answer(ip, true),
            Some(DnsAnomalyKind::PoisonedAnswer),
            "expected bogon {bogon} to be rejected"
        );
    }
    // Public IPv4 & IPv6 remain allowed
    assert_eq!(
        wd.inspect_answer(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)), true),
        None
    );
    assert_eq!(
        wd.inspect_answer(
            IpAddr::V6("2606:4700:4700::1111".parse::<Ipv6Addr>().unwrap()),
            true
        ),
        None
    );

    // After 1s clamped cooldown -> ProbingRecovery; failing recovery probe MUST increment fallback_switches
    let t1 = t0 + Duration::from_secs(1);
    assert_eq!(wd.snapshot_at(t1).state, DnsHealthState::ProbingRecovery);
    wd.record_upstream_timeout_at(t1);
    assert_eq!(wd.snapshot_at(t1).state, DnsHealthState::FallbackBootstrap);
    assert_eq!(wd.snapshot_at(t1).fallback_switches, 2);

    // UnifiedDnsEngine domestic vs overseas fallback strictly separated
    let engine = UnifiedDnsEngine::new(UnifiedDnsConfig::default());
    engine.watchdog().record_upstream_timeout();
    engine.watchdog().record_upstream_timeout();
    let overseas = engine.resolve("google.com").unwrap();
    assert_eq!(
        overseas.upstream_servers,
        engine.config().overseas_fallback_upstreams
    );
    assert!(
        !overseas
            .upstream_servers
            .iter()
            .any(|u| u.contains("223.5.5.5"))
    );
}

#[test]
fn p2_3_auto_quarantine_summary_distinguishes_circuit_open_from_quarantined() {
    let scorer = AdaptiveNodeScorer::with_config(AdaptiveScorerConfig {
        max_nodes: 16,
        failure_threshold: 1,
        base_cooldown: Duration::from_secs(15),
        max_cooldown: Duration::from_secs(60),
        ema_alpha: 0.30,
        half_open_probe_timeout: Duration::from_secs(10),
    })
    .with_quarantine_config(AutoQuarantineConfig {
        consecutive_failure_threshold: 3,
        max_jitter_ms: 200.0,
        base_cooldown: Duration::from_secs(60),
        max_cooldown: Duration::from_secs(600),
    });
    let t0 = Instant::now();
    let nodes = vec![
        proxy_node("US-Healthy", "sub-a", 30),
        proxy_node("US-CircuitOpen", "sub-a", 40),
        proxy_node("US-Quarantined", "sub-a", 50),
    ];
    scorer.record_success_at("US-Healthy", 30, t0);
    scorer.record_failure_at("US-CircuitOpen", t0); // 1 failure -> Circuit Open, NOT quarantined
    for _ in 0..3 {
        scorer.record_failure_at("US-Quarantined", t0); // 3 failures -> Quarantined
    }

    let summary = summarize_subscription_health_at(&scorer, &nodes, t0);
    assert_eq!(summary.total_nodes, 3);
    assert_eq!(summary.healthy_count, 1);
    assert_eq!(summary.circuit_open_count, 1);
    assert_eq!(summary.quarantined_count, 1);
    assert_eq!(summary.groups[0].circuit_open_count, 1);
    assert_eq!(summary.groups[0].quarantined_nodes, vec!["US-Quarantined"]);
}

#[tokio::test]
async fn p2_6_isolated_proxy_shutdown_terminates_idle_client_connection() {
    let mgr = IsolatedProxyManager::new();
    let info = mgr
        .create(
            "iso-p26".into(),
            Arc::new(DirectOutbound::new("direct")),
            "ai:test".into(),
            "p2-6 shutdown test".into(),
            Duration::from_secs(30),
        )
        .await
        .unwrap();

    let mut client = TcpStream::connect(&info.listen_addr).await.unwrap();
    tokio::time::sleep(Duration::from_millis(30)).await;
    // Revoke while client is idle/open -> server task must close connection promptly
    assert!(mgr.revoke("iso-p26").await);

    let mut buf = [0u8; 8];
    let res = tokio::time::timeout(Duration::from_secs(2), client.read(&mut buf))
        .await
        .expect("idle isolated proxy client must close promptly on revoke");
    assert!(
        matches!(res, Ok(0))
            || matches!(
                res,
                Err(ref e) if matches!(e.kind(), std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::BrokenPipe)
            ),
        "expected EOF/ConnectionReset on revoke, got {res:?}"
    );
}
