use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

use crate::config::{OutboundNode, OutboundProtocol};
use crate::routing::adaptive::AdaptiveNodeScorer;
use crate::routing::failover::{
    EwmaAutoFailoverEngine, FailoverConfig, FailoverEvalInput, FailoverNodeMetric,
    MAX_FAILOVER_GROUPS,
};

fn make_node(name: &str, protocol: OutboundProtocol, group: &str) -> OutboundNode {
    OutboundNode {
        name: name.to_string(),
        protocol,
        server: "198.51.100.10".to_string(),
        port: 443,
        credential_ref: Some("secret".to_string()),
        group: Some(group.to_string()),
        transport_options: BTreeMap::new(),
        last_rtt_ms: None,
    }
}

#[test]
fn failover_config_validates_bounds() {
    assert!(FailoverConfig::validate(0, 30_000).is_err());
    assert!(FailoverConfig::validate(11, 30_000).is_err());
    assert!(FailoverConfig::validate(3, 999).is_err());
    assert!(FailoverConfig::validate(3, 300_001).is_err());
    let ok = FailoverConfig::validate(3, 30_000).unwrap();
    assert_eq!(ok.failure_threshold, 3);
    assert_eq!(ok.cooldown_ms, 30_000);
}

#[test]
fn failover_selects_lowest_ewma_dialable_skips_nondialable_and_enforces_cooldown() {
    let nodes = vec![
        make_node("hk-dead", OutboundProtocol::Shadowsocks, "pool-hk"),
        make_node("hk-slow", OutboundProtocol::Trojan, "pool-hk"),
        make_node("hk-fast", OutboundProtocol::Vless, "pool-hk"),
        make_node("hk-snell", OutboundProtocol::Snell, "pool-hk"),
        make_node("us-outside", OutboundProtocol::Shadowsocks, "pool-us"),
    ];
    let pool = vec![
        "hk-dead".to_string(),
        "hk-slow".to_string(),
        "hk-fast".to_string(),
        "hk-snell".to_string(),
    ];
    let scorer = AdaptiveNodeScorer::new();
    let now = Instant::now();
    let mut metrics = HashMap::new();
    metrics.insert(
        "hk-dead".to_string(),
        FailoverNodeMetric {
            ewma_rtt_ms: Some(10),
            consecutive_failures: 3,
            healthy: false,
        },
    );
    metrics.insert(
        "hk-slow".to_string(),
        FailoverNodeMetric {
            ewma_rtt_ms: Some(85),
            consecutive_failures: 0,
            healthy: true,
        },
    );
    metrics.insert(
        "hk-fast".to_string(),
        FailoverNodeMetric {
            ewma_rtt_ms: Some(18),
            consecutive_failures: 0,
            healthy: true,
        },
    );
    metrics.insert(
        "hk-snell".to_string(),
        FailoverNodeMetric {
            ewma_rtt_ms: Some(2),
            consecutive_failures: 0,
            healthy: true,
        },
    );
    metrics.insert(
        "us-outside".to_string(),
        FailoverNodeMetric {
            ewma_rtt_ms: Some(5),
            consecutive_failures: 0,
            healthy: true,
        },
    );

    let engine = EwmaAutoFailoverEngine::default();
    // Below threshold when explicit override is 2 -> stays on hk-dead.
    let hold = engine.evaluate(&FailoverEvalInput {
        group: "pool-hk",
        current_outbound: "hk-dead",
        pool_node_ids: &pool,
        available_nodes: &nodes,
        metrics: &metrics,
        scorer: &scorer,
        consecutive_failures: Some(2),
        strict_hold: true,
        now_ms: 100_000,
        now_instant: now,
        config_override: None,
    });
    assert!(!hold.switched);
    assert_eq!(hold.selected_outbound, "hk-dead");

    // Reaches threshold 3 -> picks hk-fast (18ms), skipping non-dialable hk-snell (2ms) & us-outside.
    let sw = engine.evaluate(&FailoverEvalInput {
        group: "pool-hk",
        current_outbound: "hk-dead",
        pool_node_ids: &pool,
        available_nodes: &nodes,
        metrics: &metrics,
        scorer: &scorer,
        consecutive_failures: Some(3),
        strict_hold: true,
        now_ms: 100_000,
        now_instant: now,
        config_override: None,
    });
    assert!(sw.switched);
    assert_eq!(sw.previous_outbound, "hk-dead");
    assert_eq!(sw.selected_outbound, "hk-fast");
    assert_eq!(sw.selected_ewma_ms, Some(18));
    assert!(sw.strict_hold_preserved);
    assert!(!sw.suppressed_by_cooldown);
    assert_eq!(sw.total_switches, 1);

    // Within 30_000ms cooldown -> suppressed flap!
    let flap = engine.evaluate(&FailoverEvalInput {
        group: "pool-hk",
        current_outbound: "hk-fast",
        pool_node_ids: &pool,
        available_nodes: &nodes,
        metrics: &metrics,
        scorer: &scorer,
        consecutive_failures: Some(4),
        strict_hold: true,
        now_ms: 110_000,
        now_instant: now,
        config_override: None,
    });
    assert!(!flap.switched);
    assert!(flap.suppressed_by_cooldown);
    assert_eq!(flap.selected_outbound, "hk-fast");
    assert_eq!(flap.suppressed_flaps, 1);

    // After cooldown expires -> switches to hk-slow.
    let sw2 = engine.evaluate(&FailoverEvalInput {
        group: "pool-hk",
        current_outbound: "hk-fast",
        pool_node_ids: &pool,
        available_nodes: &nodes,
        metrics: &metrics,
        scorer: &scorer,
        consecutive_failures: Some(3),
        strict_hold: true,
        now_ms: 135_000,
        now_instant: now,
        config_override: None,
    });
    assert!(sw2.switched);
    assert_eq!(sw2.selected_outbound, "hk-slow");
    assert_eq!(sw2.total_switches, 2);
}

#[test]
fn failover_strict_hold_exhausted_never_escapes_pool_and_table_is_bounded() {
    let nodes = vec![
        make_node("hk-1", OutboundProtocol::Shadowsocks, "pool-hk"),
        make_node("hk-2", OutboundProtocol::Trojan, "pool-hk"),
        make_node("us-healthy", OutboundProtocol::Shadowsocks, "pool-us"),
    ];
    let pool = vec!["hk-1".to_string(), "hk-2".to_string()];
    let scorer = AdaptiveNodeScorer::new();
    let now = Instant::now();
    let mut metrics = HashMap::new();
    metrics.insert(
        "hk-1".to_string(),
        FailoverNodeMetric {
            ewma_rtt_ms: None,
            consecutive_failures: 5,
            healthy: false,
        },
    );
    metrics.insert(
        "hk-2".to_string(),
        FailoverNodeMetric {
            ewma_rtt_ms: None,
            consecutive_failures: 4,
            healthy: false,
        },
    );
    metrics.insert(
        "us-healthy".to_string(),
        FailoverNodeMetric {
            ewma_rtt_ms: Some(12),
            consecutive_failures: 0,
            healthy: true,
        },
    );

    let engine = EwmaAutoFailoverEngine::default();
    let res = engine.evaluate(&FailoverEvalInput {
        group: "pool-hk",
        current_outbound: "hk-1",
        pool_node_ids: &pool,
        available_nodes: &nodes,
        metrics: &metrics,
        scorer: &scorer,
        consecutive_failures: Some(5),
        strict_hold: true,
        now_ms: 200_000,
        now_instant: now,
        config_override: None,
    });
    assert!(!res.switched);
    assert!(res.pool_exhausted);
    assert!(res.strict_hold_preserved);
    assert_eq!(res.selected_outbound, "hk-1");
    assert_eq!(res.reason, "pool_exhausted");

    // Verify bounded MAX_FAILOVER_GROUPS LRU cap.
    for i in 0..(MAX_FAILOVER_GROUPS + 10) {
        let g = format!("grp-{i}");
        let _ = engine.evaluate(&FailoverEvalInput {
            group: &g,
            current_outbound: "hk-1",
            pool_node_ids: &pool,
            available_nodes: &nodes,
            metrics: &metrics,
            scorer: &scorer,
            consecutive_failures: Some(1),
            strict_hold: false,
            now_ms: 200_000 + i as u64,
            now_instant: now,
            config_override: None,
        });
    }
    assert!(engine.status_snapshot(None).groups.len() <= MAX_FAILOVER_GROUPS);
}

#[test]
fn failover_preview_is_side_effect_free_and_config_override_is_non_persistent() {
    let nodes = vec![
        make_node("hk-dead", OutboundProtocol::Shadowsocks, "pool-hk"),
        make_node("hk-fast", OutboundProtocol::Vless, "pool-hk"),
    ];
    let pool = vec!["hk-dead".to_string(), "hk-fast".to_string()];
    let scorer = AdaptiveNodeScorer::new();
    let now = Instant::now();
    let mut metrics = HashMap::new();
    metrics.insert(
        "hk-fast".to_string(),
        FailoverNodeMetric {
            ewma_rtt_ms: Some(15),
            consecutive_failures: 0,
            healthy: true,
        },
    );

    let engine = EwmaAutoFailoverEngine::default();
    let base_cfg = engine.config();
    let override_cfg = FailoverConfig::validate(1, 1_500).unwrap();

    let preview = engine.preview_evaluate(&FailoverEvalInput {
        group: "pool-hk",
        current_outbound: "hk-dead",
        pool_node_ids: &pool,
        available_nodes: &nodes,
        metrics: &metrics,
        scorer: &scorer,
        consecutive_failures: Some(1),
        strict_hold: true,
        now_ms: 500_000,
        now_instant: now,
        config_override: Some(override_cfg),
    });
    assert!(preview.switched);
    assert_eq!(preview.selected_outbound, "hk-fast");
    assert_eq!(preview.failure_threshold, 1);
    assert_eq!(preview.cooldown_ms, 1_500);
    // Preview MUST NOT mutate persistent config or tracked group state.
    assert_eq!(engine.config(), base_cfg);
    assert!(!engine.has_group("pool-hk"));
    assert_eq!(engine.status_snapshot(None).total_switches, 0);

    // Explicit commit records the switch while STILL preserving persistent global config.
    let committed = engine.commit_evaluation(&preview);
    assert!(committed.switched);
    assert_eq!(committed.total_switches, 1);
    assert_eq!(engine.config(), base_cfg);
    assert_eq!(
        engine.group_active_outbound("pool-hk").as_deref(),
        Some("hk-fast")
    );
}

#[test]
fn failover_skips_loopback_when_public_nodes_exist_and_allows_pure_loopback_pool() {
    let mut lb_fast = make_node("lb-fake", OutboundProtocol::Vless, "pool-mix");
    lb_fast.server = "127.0.0.1".to_string();
    let nodes = vec![
        make_node("pub-dead", OutboundProtocol::Vless, "pool-mix"),
        make_node("pub-ok", OutboundProtocol::Vless, "pool-mix"),
        lb_fast,
    ];
    let pool = vec!["pub-dead".into(), "pub-ok".into(), "lb-fake".into()];
    let mut metrics = HashMap::new();
    metrics.insert(
        "pub-ok".into(),
        FailoverNodeMetric {
            ewma_rtt_ms: Some(45),
            consecutive_failures: 0,
            healthy: true,
        },
    );
    metrics.insert(
        "lb-fake".into(),
        FailoverNodeMetric {
            ewma_rtt_ms: Some(1),
            consecutive_failures: 0,
            healthy: true,
        },
    );
    let engine = EwmaAutoFailoverEngine::default();
    let scorer = AdaptiveNodeScorer::new();
    let res = engine.evaluate(&FailoverEvalInput {
        group: "pool-mix",
        current_outbound: "pub-dead",
        pool_node_ids: &pool,
        available_nodes: &nodes,
        metrics: &metrics,
        scorer: &scorer,
        consecutive_failures: Some(3),
        strict_hold: true,
        now_ms: 900_000,
        now_instant: Instant::now(),
        config_override: None,
    });
    assert!(res.switched);
    assert_eq!(res.selected_outbound, "pub-ok");
}
