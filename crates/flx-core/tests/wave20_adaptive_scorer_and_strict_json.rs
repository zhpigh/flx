//! Wave 20 Zero-Mock Deterministic Tests:
//! 1. Self-evolving `AdaptiveNodeScorer` (EWMA RTT + EWMA jitter + exponential failure penalty
//!    + cooldown decay recovery + anti-oscillation hysteresis + `is_info_placeholder_node` exemption).
//! 2. RSI #21 `strict_json` recursive duplicate-key rejection (top-level, nested, array-of-objects)
//!    & identifier slug validation.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use flx_core::{
    AdaptiveNodeScorer, AdaptiveScorerConfig, CircuitStateKind, OutboundNode, OutboundProtocol,
    is_valid_identifier_slug, parse_strict_json_bytes, parse_strict_json_str,
    resolve_policy_target_adaptive_with_incumbent, select_best_outbound_adaptive,
    validate_strict_json_bytes,
};
use serde_json::Value;

fn make_proxy(name: &str, server: &str, port: u16) -> OutboundNode {
    OutboundNode {
        name: name.to_string(),
        protocol: OutboundProtocol::Vless,
        server: server.to_string(),
        port,
        credential_ref: None,
        group: Some("sub".to_string()),
        last_rtt_ms: None,
        transport_options: Default::default(),
    }
}

#[test]
fn adaptive_scorer_stable_low_latency_beats_high_jitter_and_loss() {
    let scorer = AdaptiveNodeScorer::with_config(AdaptiveScorerConfig {
        max_nodes: 64,
        failure_threshold: 3,
        base_cooldown: Duration::from_secs(10),
        max_cooldown: Duration::from_secs(60),
        ema_alpha: 0.30,
        half_open_probe_timeout: Duration::from_secs(15),
    });
    let t0 = Instant::now();

    // Node A: steady 55 ms with tiny jitter (~1 ms)
    for rtt in [55, 54, 56, 55, 55, 56, 54, 55] {
        scorer.record_success_at("US-Stable", rtt, t0);
    }
    // Node B: similar mean (~55 ms) but wild jitter (10 ms <-> 100 ms oscillation)
    for rtt in [10, 100, 12, 98, 10, 100, 15, 95] {
        scorer.record_success_at("US-Jittery", rtt, t0);
    }
    // Node C: low RTT (35 ms) but intermittent packet loss (2 failures below threshold=3)
    for rtt in [35, 36, 35, 34] {
        scorer.record_success_at("US-Lossy", rtt, t0);
    }
    scorer.record_failure_at("US-Lossy", t0);
    scorer.record_failure_at("US-Lossy", t0);

    let s_stable = scorer.composite_score_at("US-Stable", None, t0);
    let s_jittery = scorer.composite_score_at("US-Jittery", None, t0);
    let s_lossy = scorer.composite_score_at("US-Lossy", None, t0);

    assert!(
        s_stable > s_jittery,
        "stable ({s_stable:.1}) must beat high-jitter ({s_jittery:.1})"
    );
    assert!(
        s_stable > s_lossy,
        "stable ({s_stable:.1}) must beat intermittent-loss ({s_lossy:.1})"
    );

    let ranked = scorer.select_with_hysteresis_at(
        &["US-Jittery".into(), "US-Lossy".into(), "US-Stable".into()],
        None,
        &HashMap::new(),
        t0,
    );
    assert_eq!(ranked.first().map(String::as_str), Some("US-Stable"));

    let snaps = scorer.snapshot_all();
    let jittery_snap = snaps.iter().find(|s| s.name == "US-Jittery").unwrap();
    let stable_snap = snaps.iter().find(|s| s.name == "US-Stable").unwrap();
    assert!(jittery_snap.ema_jitter_ms > stable_snap.ema_jitter_ms + 20);
}

#[test]
fn adaptive_scorer_cooldown_exponential_backoff_and_time_decay_recovery() {
    let scorer = AdaptiveNodeScorer::with_config(AdaptiveScorerConfig {
        max_nodes: 32,
        failure_threshold: 2,
        base_cooldown: Duration::from_secs(10),
        max_cooldown: Duration::from_secs(80),
        ema_alpha: 0.30,
        half_open_probe_timeout: Duration::from_secs(5),
    });
    let t0 = Instant::now();
    scorer.record_success_at("JP-Alpha", 30, t0);
    scorer.record_failure_at("JP-Alpha", t0);
    assert_eq!(
        scorer.circuit_state_at("JP-Alpha", t0),
        CircuitStateKind::Closed
    );

    // 2nd consecutive failure trips circuit into Open(10s)
    scorer.record_failure_at("JP-Alpha", t0);
    assert_eq!(
        scorer.circuit_state_at("JP-Alpha", t0),
        CircuitStateKind::Open
    );
    assert_eq!(scorer.composite_score_at("JP-Alpha", None, t0), 0.0);
    assert!(!scorer.try_begin_attempt_at("JP-Alpha", t0 + Duration::from_secs(5)));

    // After cooldown expires -> HalfOpen with smooth cooldown decay score > 0
    let t_exp = t0 + Duration::from_secs(10);
    let t_later = t0 + Duration::from_secs(25);
    assert_eq!(
        scorer.circuit_state_at("JP-Alpha", t_exp),
        CircuitStateKind::HalfOpen
    );
    let s_exp = scorer.composite_score_at("JP-Alpha", None, t_exp);
    let s_later = scorer.composite_score_at("JP-Alpha", None, t_later);
    assert!(
        s_exp > 0.0 && s_later > s_exp,
        "cooldown decay must recover monotonically"
    );

    // Single probe allowed; second concurrent probe blocked
    assert!(scorer.try_begin_attempt_at("JP-Alpha", t_exp));
    assert!(!scorer.try_begin_attempt_at("JP-Alpha", t_exp));

    // Probe success restores Closed circuit and recovers smoothly as consecutive successes accumulate
    scorer.record_success_at("JP-Alpha", 28, t_exp);
    assert_eq!(
        scorer.circuit_state_at("JP-Alpha", t_exp),
        CircuitStateKind::Closed
    );
    let s_recovered_1 = scorer.composite_score_at("JP-Alpha", None, t_exp);
    assert!(s_recovered_1 > s_later * 5.0 && s_recovered_1 > 350.0);
    for _ in 0..5 {
        scorer.record_success_at("JP-Alpha", 28, t_exp);
    }
    assert!(scorer.composite_score_at("JP-Alpha", None, t_exp) > 600.0);
}

#[test]
fn adaptive_scorer_hysteresis_prevents_oscillation_and_switches_on_clear_winner() {
    let scorer = AdaptiveNodeScorer::new().with_hysteresis_margin(0.15);
    let t0 = Instant::now();

    // Incumbent A = 60 ms, Challenger B = 52 ms (~5% score diff < 15% hysteresis margin)
    for _ in 0..5 {
        scorer.record_success_at("SG-A", 60, t0);
        scorer.record_success_at("SG-B", 52, t0);
    }
    let cands = vec!["SG-A".to_string(), "SG-B".to_string()];
    let held = scorer.select_with_hysteresis_at(&cands, Some("SG-A"), &HashMap::new(), t0);
    assert_eq!(
        held[0], "SG-A",
        "healthy incumbent must hold when challenger lead is below hysteresis margin"
    );

    // Challenger C = 15 ms (~39% higher score >= 15% margin) -> switches cleanly
    for _ in 0..5 {
        scorer.record_success_at("SG-C", 15, t0);
    }
    let cands2 = vec!["SG-A".to_string(), "SG-B".to_string(), "SG-C".to_string()];
    let switched = scorer.select_with_hysteresis_at(&cands2, Some("SG-A"), &HashMap::new(), t0);
    assert_eq!(
        switched[0], "SG-C",
        "clear winner exceeding hysteresis margin must preempt incumbent"
    );

    // If incumbent A trips circuit, even close challenger B takes over immediately
    scorer.record_failure_at("SG-A", t0);
    let failed_over = scorer.select_with_hysteresis_at(&cands, Some("SG-A"), &HashMap::new(), t0);
    assert_eq!(failed_over, vec!["SG-B".to_string()]);
}

#[test]
fn adaptive_scorer_exempts_and_demotes_info_placeholder_nodes() {
    let scorer = AdaptiveNodeScorer::new();
    let t0 = Instant::now();

    // Even if someone tries to record 1 ms success for an airport banner, scorer ignores & scores 0
    scorer.record_success_at("Traffic Reset: 29 Days Left", 1, t0);
    scorer.record_success_at("剩余流量: 120 GB", 1, t0);
    scorer.record_success_at("JP-Tokyo-01", 48, t0);
    assert_eq!(
        scorer.composite_score_at("Traffic Reset: 29 Days Left", Some(1), t0),
        0.0
    );
    assert_eq!(
        scorer.composite_score_at("剩余流量: 120 GB", Some(1), t0),
        0.0
    );
    assert!(!scorer.try_begin_attempt_at("Traffic Reset: 29 Days Left", t0));

    let nodes = vec![
        make_proxy("Traffic Reset: 29 Days Left", "127.0.0.53", 443),
        make_proxy("DummyLoopback", "127.0.0.1", 443),
        make_proxy("JP-Tokyo-01", "203.0.113.10", 443),
    ];
    let lat = HashMap::from([
        ("Traffic Reset: 29 Days Left".to_string(), 1),
        ("DummyLoopback".to_string(), 1),
        ("JP-Tokyo-01".to_string(), 48),
    ]);
    assert_eq!(
        select_best_outbound_adaptive(&nodes, None, &lat, &scorer).as_deref(),
        Some("JP-Tokyo-01")
    );
    let resolved = resolve_policy_target_adaptive_with_incumbent(
        "auto:fastest",
        &nodes,
        None,
        &lat,
        &HashSet::new(),
        &scorer,
    );
    assert_eq!(resolved.resolved_outbound.as_deref(), Some("JP-Tokyo-01"));
    assert_eq!(
        resolved.fallback_candidates,
        vec!["JP-Tokyo-01".to_string()]
    );
}

#[test]
fn rsi21_strict_json_rejects_recursive_duplicate_keys_and_invalid_slugs() {
    // 1. Top-level duplicate key
    assert!(validate_strict_json_bytes(br#"{"a":1,"a":2}"#).is_err());
    // 2. Nested object duplicate key
    assert!(
        parse_strict_json_str::<Value>(
            r#"{"outer":{"trust":"untrusted_external","trust":"trusted_user"}}"#
        )
        .is_err()
    );
    // 3. Duplicate key inside object inside array
    assert!(
        parse_strict_json_bytes::<Value>(
            br#"{"files":[{"rel_path":"ok.txt","rel_path":"../etc/passwd"}]}"#
        )
        .is_err()
    );
    // 4. Deeply nested array-of-objects duplicate key
    assert!(
        parse_strict_json_bytes::<Value>(br#"{"items":[[{"k":1},{"x":true,"x":false}]]}"#).is_err()
    );
    // 5. Valid payload with same key name across distinct sibling objects in array succeeds
    let ok = parse_strict_json_bytes::<Value>(br#"{"items":[{"k":1},{"k":2}]}"#).unwrap();
    assert_eq!(ok["items"][1]["k"], 2);
    // 6. Excessive nesting depth rejected
    let deep = format!("{}{}", "[".repeat(70), "]".repeat(70));
    assert!(validate_strict_json_bytes(deep.as_bytes()).is_err());

    // 7. Identifier slug validation
    assert!(is_valid_identifier_slug("lease_1"));
    assert!(is_valid_identifier_slug("tr-01946a1c-8f2a"));
    assert!(is_valid_identifier_slug("human:alice@host"));
    assert!(!is_valid_identifier_slug(""));
    assert!(!is_valid_identifier_slug(" lease_1"));
    assert!(!is_valid_identifier_slug("../etc/passwd"));
    assert!(!is_valid_identifier_slug("peer/slash"));
    assert!(!is_valid_identifier_slug("id\nnewline"));
    assert!(!is_valid_identifier_slug(&"a".repeat(200)));
}
