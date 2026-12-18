//! Wave 82A zero-mock anti-censorship `ProtocolLadder` DPI fault-injection,
//! cooldown hysteresis, probe-gated recovery, and `StrictHold` iron-law tests.
//!
//! Covers `Direct`, `Hysteria2`, `TUIC`, `AmneziaWG`, `VLESS+Reality`, `XHTTP`, `AnyTLS`,
//! `Relay443`, and all 4 DPI fault modes: UDP throttling/blackhole, TCP RST injection,
//! TLS SNI reset, and active probe blocking.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use flx_core::{
    AdaptiveNodeScorer, LadderConfig, LadderFailureSignal, LadderSelectionOutcome, LadderTierState,
    LadderTransition, OutagePolicy, OutboundNode, OutboundProtocol, ProtocolLadder, ProtocolTier,
    classify_node_tier,
};

fn mk_node(name: &str, proto: OutboundProtocol, port: u16, opts: &[(&str, &str)]) -> OutboundNode {
    let map: BTreeMap<String, String> = opts
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect();
    OutboundNode::new(
        name,
        proto,
        "198.51.100.44",
        port,
        Some("w82a-sec".into()),
        map,
    )
}

fn full_anti_censorship_stack() -> Vec<OutboundNode> {
    vec![
        mk_node("direct", OutboundProtocol::Direct, 443, &[]),
        mk_node("Plain-Direct", OutboundProtocol::Direct, 80, &[]),
        mk_node("Hy2-Edge", OutboundProtocol::Hysteria2, 443, &[]),
        mk_node("TUIC-Edge", OutboundProtocol::Tuic, 443, &[]),
        mk_node(
            "AmneziaWG-Obfs",
            OutboundProtocol::WireGuard,
            51820,
            &[("jc", "4"), ("jmin", "40"), ("jmax", "70"), ("s1", "18")],
        ),
        mk_node(
            "VLESS-Reality",
            OutboundProtocol::Vless,
            443,
            &[
                ("security", "reality"),
                ("reality", "true"),
                ("fp", "chrome"),
            ],
        ),
        mk_node("AnyTLS-Stealth", OutboundProtocol::AnyTls, 443, &[]),
        mk_node(
            "VLESS-XHTTP",
            OutboundProtocol::Vless,
            443,
            &[
                ("network", "xhttp"),
                ("xhttp_path", "/stream"),
                ("xhttp_mode", "auto"),
            ],
        ),
        mk_node(
            "VLESS-SplitHttp",
            OutboundProtocol::Vless,
            443,
            &[("type", "splithttp")],
        ),
        mk_node("Relay443-Connect", OutboundProtocol::HttpConnect, 443, &[]),
        mk_node("WG-Plain", OutboundProtocol::WireGuard, 51820, &[]),
    ]
}

#[test]
fn wave82a_full_stack_classification_and_direct_exclusion() {
    let nodes = full_anti_censorship_stack();
    assert_eq!(
        classify_node_tier(&nodes[2]),
        ProtocolTier::QuicHighThroughput
    );
    assert_eq!(
        classify_node_tier(&nodes[3]),
        ProtocolTier::QuicHighThroughput
    );
    assert_eq!(
        classify_node_tier(&nodes[4]),
        ProtocolTier::QuicHighThroughput
    );
    assert_eq!(classify_node_tier(&nodes[5]), ProtocolTier::StealthTcpUtls);
    assert_eq!(classify_node_tier(&nodes[6]), ProtocolTier::StealthTcpUtls);
    assert_eq!(classify_node_tier(&nodes[7]), ProtocolTier::CovertTunnel);
    assert_eq!(classify_node_tier(&nodes[8]), ProtocolTier::CovertTunnel);
    assert_eq!(classify_node_tier(&nodes[9]), ProtocolTier::Fallback);
    assert_eq!(classify_node_tier(&nodes[10]), ProtocolTier::Fallback);

    // Direct nodes MUST never be selected as proxy tiers even with lowest RTT.
    let ladder = ProtocolLadder::new();
    let scorer = AdaptiveNodeScorer::new();
    let t0 = Instant::now();
    for (n, rtt) in [("direct", 1), ("Plain-Direct", 1), ("Hy2-Edge", 25)] {
        scorer.record_success_at(n, rtt, t0);
    }
    let snap = ladder.status_snapshot_at("global", None, None, &nodes, &scorer, None, t0);
    assert_eq!(snap.selected_node.as_deref(), Some("Hy2-Edge"));
    for tier in &snap.tiers {
        assert!(
            !tier
                .available_nodes
                .iter()
                .any(|n| n == "direct" || n == "Plain-Direct")
        );
    }
}

#[test]
fn wave82a_dpi_fault_cascade_hysteresis_cooldown_and_smooth_recovery() {
    let cfg = LadderConfig {
        demote_threshold: 2,
        quic_block_weight: 2,
        recovery_probes_required: 2,
        base_cooldown: Duration::from_secs(30),
        max_cooldown: Duration::from_secs(120),
        min_dwell_time: Duration::from_secs(15),
        max_scopes: 16,
    };
    let ladder = ProtocolLadder::with_config(cfg);
    let scorer = AdaptiveNodeScorer::new();
    let nodes = full_anti_censorship_stack();
    let t0 = Instant::now();
    for (n, rtt) in [
        ("Hy2-Edge", 14),
        ("TUIC-Edge", 18),
        ("AmneziaWG-Obfs", 20),
        ("VLESS-Reality", 24),
        ("AnyTLS-Stealth", 28),
        ("VLESS-XHTTP", 36),
        ("Relay443-Connect", 48),
    ] {
        scorer.record_success_at(n, rtt, t0);
    }
    let sec = |s| t0 + Duration::from_secs(s);
    let sel = |s| {
        ladder.select_outbound_at(
            "dpi",
            None,
            OutagePolicy::StrictHold,
            &nodes,
            &scorer,
            Some("direct"),
            sec(s),
        )
    };
    let sig = |tier, f, s| ladder.record_signal_at("dpi", tier, f, sec(s));
    let begin = |tier, s| ladder.try_begin_recovery_probe_at("dpi", tier, sec(s));
    let probe = |tier, ok, s| ladder.record_recovery_probe_at("dpi", tier, ok, sec(s));

    // 1. Optimal tier starts at QuicHighThroughput (Hy2-Edge).
    assert_eq!(sel(0).selected_node(), Some("Hy2-Edge"));

    // 2. UDP throttling/blackhole fast-demotes QuicHighThroughput -> StealthTcpUtls.
    assert_eq!(
        sig(
            ProtocolTier::QuicHighThroughput,
            LadderFailureSignal::UdpThrottledOrBlackhole,
            0
        ),
        LadderTransition::Demoted {
            from: ProtocolTier::QuicHighThroughput,
            to: ProtocolTier::StealthTcpUtls,
            signal: LadderFailureSignal::UdpThrottledOrBlackhole,
            cooldown_secs: 30,
            all_tiers_degraded: false,
        }
    );
    assert_eq!(sel(1).selected_node(), Some("VLESS-Reality"));

    // 3. Single TCP RST injection held by hysteresis; success resets streak (no flap).
    assert_eq!(
        sig(
            ProtocolTier::StealthTcpUtls,
            LadderFailureSignal::DpiReset,
            2
        ),
        LadderTransition::HeldByHysteresis {
            tier: ProtocolTier::StealthTcpUtls,
            failure_streak: 1,
            threshold: 2,
        }
    );
    ladder.record_success_at("dpi", ProtocolTier::StealthTcpUtls, sec(3));

    // 4. Two consecutive TLS SNI resets demote StealthTcpUtls -> CovertTunnel (XHTTP).
    assert_eq!(
        sig(
            ProtocolTier::StealthTcpUtls,
            LadderFailureSignal::TlsSniReset,
            5
        ),
        LadderTransition::HeldByHysteresis {
            tier: ProtocolTier::StealthTcpUtls,
            failure_streak: 1,
            threshold: 2,
        }
    );
    assert_eq!(
        sig(
            ProtocolTier::StealthTcpUtls,
            LadderFailureSignal::TlsSniReset,
            6
        ),
        LadderTransition::Demoted {
            from: ProtocolTier::StealthTcpUtls,
            to: ProtocolTier::CovertTunnel,
            signal: LadderFailureSignal::TlsSniReset,
            cooldown_secs: 30,
            all_tiers_degraded: false,
        }
    );
    assert_eq!(sel(7).selected_node(), Some("VLESS-XHTTP"));

    // 5. Confirmed ActiveProbeBlocked immediately quarantines CovertTunnel -> Fallback (Relay443).
    assert_eq!(
        sig(
            ProtocolTier::CovertTunnel,
            LadderFailureSignal::ActiveProbeBlocked,
            8
        ),
        LadderTransition::Demoted {
            from: ProtocolTier::CovertTunnel,
            to: ProtocolTier::Fallback,
            signal: LadderFailureSignal::ActiveProbeBlocked,
            cooldown_secs: 30,
            all_tiers_degraded: false,
        }
    );
    assert_eq!(sel(9).selected_node(), Some("Relay443-Connect"));

    // 6. Anti-ping-pong: probe denied in cooldown; failed probe doubles backoff (30s -> 60s).
    assert!(!begin(ProtocolTier::QuicHighThroughput, 20));
    assert!(begin(ProtocolTier::QuicHighThroughput, 31));
    assert_eq!(
        probe(ProtocolTier::QuicHighThroughput, false, 32),
        LadderTransition::ProbeFailed {
            tier: ProtocolTier::QuicHighThroughput,
            cooldown_secs: 60
        }
    );
    assert_eq!(sel(33).selected_node(), Some("Relay443-Connect"));

    // 7. Smooth tier-by-tier recovery after cooldown & dwell: Fallback -> StealthTcpUtls -> Quic.
    assert!(begin(ProtocolTier::StealthTcpUtls, 40));
    assert_eq!(
        probe(ProtocolTier::StealthTcpUtls, true, 41),
        LadderTransition::ProbeProgress {
            tier: ProtocolTier::StealthTcpUtls,
            recovery_streak: 1,
            required: 2
        }
    );
    assert!(begin(ProtocolTier::StealthTcpUtls, 42));
    assert_eq!(
        probe(ProtocolTier::StealthTcpUtls, true, 42),
        LadderTransition::Recovered {
            from: ProtocolTier::Fallback,
            to: ProtocolTier::StealthTcpUtls
        }
    );
    assert_eq!(sel(43).selected_node(), Some("VLESS-Reality"));

    assert!(begin(ProtocolTier::QuicHighThroughput, 95));
    assert_eq!(
        probe(ProtocolTier::QuicHighThroughput, true, 96),
        LadderTransition::ProbeProgress {
            tier: ProtocolTier::QuicHighThroughput,
            recovery_streak: 1,
            required: 2
        }
    );
    assert!(begin(ProtocolTier::QuicHighThroughput, 97));
    assert_eq!(
        probe(ProtocolTier::QuicHighThroughput, true, 97),
        LadderTransition::Recovered {
            from: ProtocolTier::StealthTcpUtls,
            to: ProtocolTier::QuicHighThroughput
        }
    );

    let snap = ladder.status_snapshot_at(
        "dpi",
        None,
        Some(OutagePolicy::StrictHold),
        &nodes,
        &scorer,
        Some("direct"),
        sec(98),
    );
    assert_eq!(
        (snap.active_tier, snap.selected_node.as_deref()),
        (ProtocolTier::QuicHighThroughput, Some("Hy2-Edge"))
    );
    assert!(!snap.degraded && !snap.all_tiers_degraded && snap.last_demotion_reason.is_none());
    assert_eq!((snap.demotions_count, snap.recoveries_count), (3, 2));
}

#[test]
fn wave82a_strict_hold_iron_law_never_silently_falls_back_to_direct() {
    let ladder = ProtocolLadder::new();
    let scorer = AdaptiveNodeScorer::new();
    let nodes = full_anti_censorship_stack();
    let t0 = Instant::now();
    for n in &nodes {
        scorer.record_success_at(&n.name, 15, t0);
    }
    let pool: Vec<String> = ["Hy2-Edge", "VLESS-Reality", "direct", "Plain-Direct"]
        .into_iter()
        .map(String::from)
        .collect();

    for tier in [
        ProtocolTier::QuicHighThroughput,
        ProtocolTier::StealthTcpUtls,
    ] {
        ladder.record_signal_at(
            "corp-strict",
            tier,
            LadderFailureSignal::ActiveProbeBlocked,
            t0,
        );
    }
    for _ in 0..6 {
        scorer.record_failure_at("Hy2-Edge", t0 + Duration::from_secs(1));
        scorer.record_failure_at("VLESS-Reality", t0 + Duration::from_secs(1));
    }

    // 1. Constrained StrictHold pool MUST fail closed (never escape to Relay443 or Direct).
    let out = ladder.select_outbound_at(
        "corp-strict",
        Some(&pool),
        OutagePolicy::StrictHold,
        &nodes,
        &scorer,
        Some("direct"),
        t0 + Duration::from_secs(2),
    );
    assert_eq!(out.selected_node(), None);
    assert!(matches!(
        out,
        LadderSelectionOutcome::StrictHoldPoolExhausted {
            strict_hold: true,
            escaped_pool: false,
            ..
        }
    ));

    // 2. Unconstrained StrictHold with all proxy nodes quarantined MUST NOT fall back to Direct.
    for n in &nodes {
        if !matches!(
            n.protocol,
            OutboundProtocol::Direct | OutboundProtocol::Reject
        ) {
            for _ in 0..6 {
                scorer.record_failure_at(&n.name, t0 + Duration::from_secs(2));
            }
        }
    }
    let global = ladder.select_outbound_at(
        "global-strict",
        None,
        OutagePolicy::StrictHold,
        &nodes,
        &scorer,
        Some("direct"),
        t0 + Duration::from_secs(3),
    );
    assert_eq!(global.selected_node(), None);
    assert!(matches!(
        global,
        LadderSelectionOutcome::AllUnavailable { .. }
    ));

    let view = ladder.status_snapshot_at(
        "corp-strict",
        Some(&pool),
        Some(OutagePolicy::StrictHold),
        &nodes,
        &scorer,
        Some("direct"),
        t0 + Duration::from_secs(3),
    );
    assert!(view.strict_hold_enforced && view.selected_node.is_none());
    for t in [
        ProtocolTier::QuicHighThroughput,
        ProtocolTier::StealthTcpUtls,
    ] {
        assert_eq!(view.tiers[t.index()].state, LadderTierState::Cooldown);
    }
}
