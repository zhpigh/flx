//! Wave 39 zero-mock state-machine & concurrency regression tests for `ProtocolLadder`.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use flx_core::{
    AdaptiveNodeScorer, LadderConfig, LadderFailureSignal, LadderSelectionOutcome, LadderTierState,
    LadderTransition, OutagePolicy, OutboundNode, OutboundProtocol, ProtocolLadder, ProtocolTier,
    classify_node_tier,
};

fn node(name: &str, proto: OutboundProtocol, opts: &[(&str, &str)]) -> OutboundNode {
    let map: BTreeMap<String, String> = opts
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect();
    OutboundNode::new(
        name,
        proto,
        "198.51.100.10",
        443,
        Some("secret".into()),
        map,
    )
}

fn sample_stack_nodes() -> Vec<OutboundNode> {
    vec![
        node("Hy2-Fast", OutboundProtocol::Hysteria2, &[]),
        node("TUIC-Fast", OutboundProtocol::Tuic, &[]),
        node(
            "VLESS-Reality",
            OutboundProtocol::Vless,
            &[
                ("security", "reality"),
                ("reality", "true"),
                ("fp", "chrome"),
            ],
        ),
        node("AnyTLS-Stealth", OutboundProtocol::AnyTls, &[]),
        node("Trojan-Covert", OutboundProtocol::Trojan, &[]),
        node(
            "VLESS-WS",
            OutboundProtocol::Vless,
            &[("network", "ws"), ("path", "/ws")],
        ),
        node("SS2022-Covert", OutboundProtocol::Shadowsocks2022, &[]),
        node("WG-Fallback", OutboundProtocol::WireGuard, &[]),
        node(
            "Traffic Reset: 29 Days Left",
            OutboundProtocol::Hysteria2,
            &[],
        ),
    ]
}

#[test]
fn tier_classification_maps_all_anti_censorship_echelons() {
    let nodes = sample_stack_nodes();
    assert_eq!(
        classify_node_tier(&nodes[0]),
        ProtocolTier::QuicHighThroughput
    );
    assert_eq!(
        classify_node_tier(&nodes[1]),
        ProtocolTier::QuicHighThroughput
    );
    assert_eq!(classify_node_tier(&nodes[2]), ProtocolTier::StealthTcpUtls);
    assert_eq!(classify_node_tier(&nodes[3]), ProtocolTier::StealthTcpUtls);
    assert_eq!(classify_node_tier(&nodes[4]), ProtocolTier::CovertTunnel);
    assert_eq!(classify_node_tier(&nodes[5]), ProtocolTier::CovertTunnel);
    assert_eq!(classify_node_tier(&nodes[6]), ProtocolTier::CovertTunnel);
    assert_eq!(classify_node_tier(&nodes[7]), ProtocolTier::Fallback);
}

#[test]
fn quic_blocked_demotes_to_reality_and_recovers_after_cooldown_probes() {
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
    let nodes = sample_stack_nodes();
    let t0 = Instant::now();
    scorer.record_success_at("Hy2-Fast", 18, t0);
    scorer.record_success_at("VLESS-Reality", 28, t0);
    scorer.record_success_at("Trojan-Covert", 35, t0);
    scorer.record_success_at("WG-Fallback", 45, t0);

    let sel = |t| {
        ladder.select_outbound_at(
            "global",
            None,
            OutagePolicy::FallbackDefault,
            &nodes,
            &scorer,
            None,
            t,
        )
    };
    let sig = |tier, s, t| ladder.record_signal_at("global", tier, s, t);
    let probe =
        |ok, t| ladder.record_recovery_probe_at("global", ProtocolTier::QuicHighThroughput, ok, t);

    // 1. Initial optimal selection picks QuicHighThroughput (Hy2-Fast)
    let init = sel(t0);
    assert!(matches!(
        init,
        LadderSelectionOutcome::Selected {
            selected_tier: ProtocolTier::QuicHighThroughput,
            degraded: false,
            ..
        }
    ));
    assert_eq!(init.selected_node(), Some("Hy2-Fast"));

    // 2. Real QuicBlocked signal immediately demotes QuicHighThroughput -> StealthTcpUtls
    let tr = sig(
        ProtocolTier::QuicHighThroughput,
        LadderFailureSignal::QuicBlocked,
        t0,
    );
    assert!(matches!(
        tr,
        LadderTransition::Demoted {
            from: ProtocolTier::QuicHighThroughput,
            to: ProtocolTier::StealthTcpUtls,
            signal: LadderFailureSignal::QuicBlocked,
            cooldown_secs: 30,
            all_tiers_degraded: false,
        }
    ));
    let after_quic = sel(t0 + Duration::from_secs(1));
    assert_eq!(after_quic.selected_node(), Some("VLESS-Reality"));
    assert!(matches!(
        after_quic,
        LadderSelectionOutcome::Selected {
            selected_tier: ProtocolTier::StealthTcpUtls,
            degraded: true,
            last_demotion_reason: Some(LadderFailureSignal::QuicBlocked),
            ..
        }
    ));

    // 3. Hysteresis: single DpiReset on StealthTcpUtls does NOT flap tier
    assert_eq!(
        sig(
            ProtocolTier::StealthTcpUtls,
            LadderFailureSignal::DpiReset,
            t0 + Duration::from_secs(2)
        ),
        LadderTransition::HeldByHysteresis {
            tier: ProtocolTier::StealthTcpUtls,
            failure_streak: 1,
            threshold: 2
        }
    );
    ladder.record_success_at(
        "global",
        ProtocolTier::StealthTcpUtls,
        t0 + Duration::from_secs(3),
    );
    assert_eq!(
        sig(
            ProtocolTier::StealthTcpUtls,
            LadderFailureSignal::TlsHandshakeTimeout,
            t0 + Duration::from_secs(4)
        ),
        LadderTransition::HeldByHysteresis {
            tier: ProtocolTier::StealthTcpUtls,
            failure_streak: 1,
            threshold: 2
        }
    );

    // 4. Before cooldown expires, recovery probe is denied
    assert!(!ladder.try_begin_recovery_probe_at(
        "global",
        ProtocolTier::QuicHighThroughput,
        t0 + Duration::from_secs(10)
    ));
    assert!(matches!(
        probe(true, t0 + Duration::from_secs(10)),
        LadderTransition::HeldByCooldown { .. }
    ));

    // 5. After cooldown (30s), single-flight probe gate & 2 consecutive successes promote back
    let t_probe = t0 + Duration::from_secs(31);
    assert!(ladder.try_begin_recovery_probe_at(
        "global",
        ProtocolTier::QuicHighThroughput,
        t_probe
    ));
    assert!(!ladder.try_begin_recovery_probe_at(
        "global",
        ProtocolTier::QuicHighThroughput,
        t_probe
    ));

    // Probe 1 succeeds -> progress (1/2), still holds StealthTcpUtls (anti-flap)
    assert_eq!(
        probe(true, t_probe + Duration::from_secs(1)),
        LadderTransition::ProbeProgress {
            tier: ProtocolTier::QuicHighThroughput,
            recovery_streak: 1,
            required: 2
        }
    );
    assert_eq!(
        sel(t_probe + Duration::from_secs(1)).selected_node(),
        Some("VLESS-Reality")
    );

    // Probe 2 succeeds -> promotes back to QuicHighThroughput!
    assert!(ladder.try_begin_recovery_probe_at(
        "global",
        ProtocolTier::QuicHighThroughput,
        t_probe + Duration::from_secs(2)
    ));
    assert_eq!(
        probe(true, t_probe + Duration::from_secs(2)),
        LadderTransition::Recovered {
            from: ProtocolTier::StealthTcpUtls,
            to: ProtocolTier::QuicHighThroughput
        }
    );
    let recovered = sel(t_probe + Duration::from_secs(3));
    assert_eq!(recovered.selected_node(), Some("Hy2-Fast"));
    assert!(matches!(
        recovered,
        LadderSelectionOutcome::Selected {
            degraded: false,
            last_demotion_reason: None,
            ..
        }
    ));
}

#[test]
fn strict_hold_pool_never_escapes_and_all_tier_failure_is_safe() {
    let ladder = ProtocolLadder::new();
    let scorer = AdaptiveNodeScorer::new();
    let nodes = sample_stack_nodes();
    let t0 = Instant::now();
    for n in &nodes {
        scorer.record_success_at(&n.name, 25, t0);
    }

    let pool = vec!["Hy2-Fast".to_string(), "VLESS-Reality".to_string()];

    // QUIC blocked inside strict pool -> switches to VLESS-Reality inside pool
    ladder.record_signal_at(
        "work_pool",
        ProtocolTier::QuicHighThroughput,
        LadderFailureSignal::QuicBlocked,
        t0,
    );
    let in_pool = ladder.select_outbound_at(
        "work_pool",
        Some(&pool),
        OutagePolicy::StrictHold,
        &nodes,
        &scorer,
        Some("Trojan-Covert"),
        t0 + Duration::from_secs(1),
    );
    assert_eq!(in_pool.selected_node(), Some("VLESS-Reality"));
    assert!(matches!(
        in_pool,
        LadderSelectionOutcome::Selected {
            constrained_to_pool: true,
            ..
        }
    ));

    // Quarantine EVERY node in the pool -> StrictHold MUST NOT escape to Trojan-Covert or WG-Fallback!
    for _ in 0..5 {
        scorer.record_failure_at("Hy2-Fast", t0 + Duration::from_secs(2));
        scorer.record_failure_at("VLESS-Reality", t0 + Duration::from_secs(2));
    }
    let strict_out = ladder.select_outbound_at(
        "work_pool",
        Some(&pool),
        OutagePolicy::StrictHold,
        &nodes,
        &scorer,
        Some("Trojan-Covert"),
        t0 + Duration::from_secs(3),
    );
    assert_eq!(strict_out.selected_node(), None);
    assert!(matches!(
        strict_out,
        LadderSelectionOutcome::StrictHoldPoolExhausted {
            strict_hold: true,
            escaped_pool: false,
            ..
        }
    ));

    // Under FallbackDefault policy, same exhausted pool falls back to healthy default_outbound
    let fb_out = ladder.select_outbound_at(
        "work_pool",
        Some(&pool),
        OutagePolicy::FallbackDefault,
        &nodes,
        &scorer,
        Some("Trojan-Covert"),
        t0 + Duration::from_secs(3),
    );
    assert_eq!(fb_out.selected_node(), Some("Trojan-Covert"));

    // All-tier failure on global scope: every tier cooled -> safe fallback to Fallback/CovertTunnel
    let t1 = t0 + Duration::from_secs(5);
    let fresh_scorer = AdaptiveNodeScorer::new();
    for tier in ProtocolTier::ALL {
        ladder.record_signal_at(
            "all_fail",
            tier,
            LadderFailureSignal::ConsecutiveTimeout,
            t1,
        );
        ladder.record_signal_at(
            "all_fail",
            tier,
            LadderFailureSignal::ConsecutiveTimeout,
            t1,
        );
    }
    let snap = ladder.status_snapshot_at(
        "all_fail",
        None,
        None,
        &nodes,
        &fresh_scorer,
        None,
        t1 + Duration::from_secs(1),
    );
    assert!(snap.all_tiers_degraded);
    assert!(snap.degraded);
    assert_eq!(snap.selected_node.as_deref(), Some("WG-Fallback"));
    assert!(
        snap.tiers
            .iter()
            .all(|t| t.state == LadderTierState::Cooldown)
    );
}

#[test]
fn concurrent_multithread_stress_preserves_invariants_and_bounds() {
    let ladder = Arc::new(ProtocolLadder::new());
    let scorer = Arc::new(AdaptiveNodeScorer::new());
    let nodes = Arc::new(sample_stack_nodes());
    let mut handles = Vec::new();

    for tid in 0..8usize {
        let l = Arc::clone(&ladder);
        let s = Arc::clone(&scorer);
        let ns = Arc::clone(&nodes);
        handles.push(std::thread::spawn(move || {
            let base = Instant::now();
            for step in 0..40u64 {
                let scope = format!("scope-{}", (tid * 13 + step as usize) % 72);
                let now = base + Duration::from_secs(step * 5);
                let tier = ProtocolTier::ALL[(step as usize + tid) % 4];
                let sig = match step % 4 {
                    0 => LadderFailureSignal::QuicBlocked,
                    1 => LadderFailureSignal::DpiReset,
                    2 => LadderFailureSignal::TlsHandshakeTimeout,
                    _ => LadderFailureSignal::ConsecutiveTimeout,
                };
                let _ = l.record_signal_at(&scope, tier, sig, now);
                if l.try_begin_recovery_probe_at(&scope, tier, now + Duration::from_secs(60)) {
                    let _ = l.record_recovery_probe_at(
                        &scope,
                        tier,
                        step % 2 == 0,
                        now + Duration::from_secs(61),
                    );
                }
                let snap = l.status_snapshot_at(&scope, None, None, &ns, &s, None, now);
                assert_eq!(snap.tiers.len(), 4);
                assert_ne!(
                    snap.selected_node.as_deref(),
                    Some("Traffic Reset: 29 Days Left")
                );
            }
        }));
    }
    for h in handles {
        h.join().expect("worker thread must not panic");
    }
    assert!(!ladder.is_poisoned());
}
