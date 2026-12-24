mod wave31_multi_exit_sec;

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use flx_core::{
    AdaptiveNodeScorer, AdaptiveScorerConfig, AutoQuarantineConfig, BorrowedCircleSummary,
    CircleIsolationContext, ClientPlane, CrossCircleDecision, EPHEMERAL_POOL_GROUP_ID,
    GroupSelectionOutcome, MultiExitBinding, MultiExitPlanner, MultiExitQuery, OutagePolicy,
    OutboundGroupSpec, OutboundGroupStore, OutboundGroupStrategy, OutboundNode, OutboundProtocol,
    SourceSelector, TargetRef,
};

fn node(name: &str) -> OutboundNode {
    OutboundNode {
        name: name.to_string(),
        protocol: OutboundProtocol::Shadowsocks,
        server: "203.0.113.10".to_string(),
        port: 443,
        credential_ref: Some("secret".to_string()),
        group: Some("sub-a".to_string()),
        transport_options: BTreeMap::new(),
        last_rtt_ms: None,
    }
}

fn group_spec(
    id: &str,
    name: &str,
    nodes: &[&str],
    strategy: OutboundGroupStrategy,
    bindings: &[&str],
) -> OutboundGroupSpec {
    OutboundGroupSpec {
        group_id: id.to_string(),
        name: name.to_string(),
        enabled: true,
        node_ids: nodes.iter().map(|s| (*s).to_string()).collect(),
        strategy,
        outage_policy: OutagePolicy::StrictHold,
        bindings: bindings.iter().map(|s| (*s).to_string()).collect(),
    }
}

fn scorer_fast_trip() -> AdaptiveNodeScorer {
    AdaptiveNodeScorer::with_config(AdaptiveScorerConfig {
        failure_threshold: 2,
        base_cooldown: Duration::from_secs(60),
        max_cooldown: Duration::from_secs(300),
        ..AdaptiveScorerConfig::default()
    })
    .with_quarantine_config(AutoQuarantineConfig {
        consecutive_failure_threshold: 2,
        max_jitter_ms: 150.0,
        base_cooldown: Duration::from_secs(60),
        max_cooldown: Duration::from_secs(300),
    })
}

#[test]
fn constrained_3_node_pool_never_drifts_to_4th_node_and_strict_hold_prevents_ip_leak() {
    let nodes = vec![node("n1"), node("n2"), node("n3"), node("n4-superfast")];
    let scorer = scorer_fast_trip();
    let now = Instant::now();

    // n4 is 10x faster than n1/n2/n3, yet MUST NEVER be chosen by a pool containing only n1..n3.
    scorer.record_success_at("n4-superfast", 5, now);
    scorer.record_success_at("n1", 120, now);
    scorer.record_success_at("n2", 60, now);
    scorer.record_success_at("n3", 90, now);

    let mut latency = HashMap::new();
    latency.insert("n4-superfast".to_string(), 5);
    latency.insert("n1".to_string(), 120);
    latency.insert("n2".to_string(), 60);
    latency.insert("n3".to_string(), 90);

    let mut store = OutboundGroupStore::new();
    store
        .select_ephemeral_pool(
            vec!["n1".into(), "n2".into(), "n3".into()],
            OutboundGroupStrategy::Fastest,
            OutagePolicy::StrictHold,
            true,
        )
        .unwrap();

    // Fastest picks n2 strictly inside {n1, n2, n3}, never n4-superfast.
    let res = store
        .select_node_at(
            EPHEMERAL_POOL_GROUP_ID,
            &scorer,
            &nodes,
            &latency,
            Some("n4-superfast"),
            None,
            now,
        )
        .unwrap();
    assert_eq!(res.selected_node(), Some("n2"));
    assert!(matches!(
        res,
        GroupSelectionOutcome::Selected {
            constrained_to_pool: true,
            pool_size: 3,
            healthy_in_pool: 3,
            ..
        }
    ));

    // Quarantine/trip n1 and n2: MUST pick n3, still NEVER n4-superfast!
    let pick_pool = |s: &OutboundGroupStore| {
        s.select_node_at(
            EPHEMERAL_POOL_GROUP_ID,
            &scorer,
            &nodes,
            &latency,
            Some("n4-superfast"),
            None,
            now,
        )
        .unwrap()
    };
    for bad in ["n1", "n2"] {
        scorer.record_failure_at(bad, now);
        scorer.record_failure_at(bad, now);
    }
    assert_eq!(pick_pool(&store).selected_node(), Some("n3"));

    // Now trip n3 as well -> ALL 3 pool nodes unavailable!
    scorer.record_failure_at("n3", now);
    scorer.record_failure_at("n3", now);
    let outage = pick_pool(&store);
    assert!(outage.is_all_unavailable());
    assert_eq!(outage.selected_node(), None);
    assert_eq!(
        outage,
        GroupSelectionOutcome::GroupAllUnavailable {
            group_id: EPHEMERAL_POOL_GROUP_ID.to_string(),
            group_name: "Selected Pool".to_string(),
            attempted_nodes: vec!["n1".into(), "n2".into(), "n3".into()],
            strict_hold: true,
            can_switch_to_default: true,
        }
    );

    // Planner also fails closed on StrictHold outage (no silent leak to n4-superfast).
    let planner = MultiExitPlanner::new();
    let dec = planner.evaluate_at(
        &MultiExitQuery {
            domain: Some("api.openai.com".to_string()),
            ..MultiExitQuery::default()
        },
        &store,
        &scorer,
        &nodes,
        &latency,
        Some("n4-superfast"),
        now,
    );
    assert!(dec.blocked);
    assert_eq!(dec.resolved_outbound, None);
    assert_eq!(
        dec.block_reason.as_deref(),
        Some("group_all_unavailable_strict_hold")
    );

    // Explicitly opting into FallbackDefault allows controlled fallback to default outbound.
    store
        .select_ephemeral_pool(
            vec!["n1".into(), "n2".into(), "n3".into()],
            OutboundGroupStrategy::Fastest,
            OutagePolicy::FallbackDefault,
            true,
        )
        .unwrap();
    let fb = pick_pool(&store);
    assert_eq!(fb.selected_node(), Some("n4-superfast"));
    assert!(matches!(
        fb,
        GroupSelectionOutcome::FallbackToDefault { .. }
    ));
}

#[test]
fn two_concurrent_custom_groups_route_mn_without_interference_and_toggle_preserves_state() {
    let nodes = vec![
        node("us-1"),
        node("us-2"),
        node("jp-1"),
        node("jp-2"),
        node("sg-default"),
    ];
    let scorer = scorer_fast_trip();
    let now = Instant::now();
    scorer.record_success_at("us-1", 110, now);
    scorer.record_success_at("us-2", 45, now);
    scorer.record_success_at("jp-1", 40, now);
    scorer.record_success_at("jp-2", 75, now);
    let latency = HashMap::new();

    let mut store = OutboundGroupStore::new();
    store
        .upsert_group(group_spec(
            "ai-line",
            "AI Line",
            &["us-1", "us-2"],
            OutboundGroupStrategy::Fastest,
            &["pack:openai"],
        ))
        .unwrap();
    store
        .upsert_group(group_spec(
            "jp-media",
            "JP Media",
            &["jp-1", "jp-2"],
            OutboundGroupStrategy::Failover,
            &["domain:netflix.com"],
        ))
        .unwrap();

    let mut planner = MultiExitPlanner::new();
    planner
        .upsert_binding(MultiExitBinding {
            binding_id: "bind-ai".to_string(),
            enabled: true,
            priority: 10,
            source: SourceSelector::ServicePack {
                pack_id: "openai".to_string(),
            },
            target: TargetRef::OutboundGroup {
                group_id: "ai-line".to_string(),
            },
        })
        .unwrap();
    planner
        .upsert_binding(MultiExitBinding {
            binding_id: "bind-media".to_string(),
            enabled: true,
            priority: 20,
            source: SourceSelector::Domain {
                suffix: "netflix.com".to_string(),
            },
            target: TargetRef::OutboundGroup {
                group_id: "jp-media".to_string(),
            },
        })
        .unwrap();

    let eval_q = |s: &OutboundGroupStore, q: MultiExitQuery| {
        planner.evaluate_at(&q, s, &scorer, &nodes, &latency, Some("sg-default"), now)
    };

    // Concurrent evaluation: OpenAI -> ai-line (us-2), Netflix -> jp-media (jp-1), other -> sg-default.
    let d_ai = eval_q(
        &store,
        MultiExitQuery {
            domain: Some("api.openai.com".to_string()),
            client_plane: ClientPlane::Ori,
            ai_actor: true,
            ..MultiExitQuery::default()
        },
    );
    assert!(!d_ai.blocked);
    assert_eq!(d_ai.resolved_outbound.as_deref(), Some("us-2"));
    assert_eq!(d_ai.matched_binding_id.as_deref(), Some("bind-ai"));

    let d_media = eval_q(
        &store,
        MultiExitQuery {
            domain: Some("www.netflix.com".to_string()),
            ..MultiExitQuery::default()
        },
    );
    assert!(!d_media.blocked);
    assert_eq!(d_media.resolved_outbound.as_deref(), Some("jp-1"));
    assert_eq!(d_media.matched_binding_id.as_deref(), Some("bind-media"));

    // Active exit summary reflects both concurrent groups + borrowed circle.
    let summary = planner.build_active_exit_summary_at(
        &store,
        &scorer,
        &nodes,
        vec![BorrowedCircleSummary {
            circle_id: "family".to_string(),
            display_name: "Family".to_string(),
            share_mode: "exit_only".to_string(),
            target_group_id: "jp-media".to_string(),
            exposes_subscription_secrets: false,
        }],
        now,
    );
    assert!(summary.capsule_visible);
    assert_eq!(summary.active_group_count, 2);
    assert_eq!(summary.borrowed_circle_count, 1);

    // Toggle off `jp-media`: preserves nodes & bindings, Netflix falls back, AI group unaffected.
    let paused = store.toggle_group("jp-media", false).unwrap();
    assert!(!paused.enabled);
    assert_eq!(paused.node_ids, vec!["jp-1", "jp-2"]);
    assert_eq!(paused.bindings, vec!["domain:netflix.com"]);

    let d_media_paused = eval_q(
        &store,
        MultiExitQuery {
            domain: Some("www.netflix.com".to_string()),
            ..MultiExitQuery::default()
        },
    );
    assert_eq!(
        d_media_paused.resolved_outbound.as_deref(),
        Some("sg-default")
    );

    let d_ai_still_on = eval_q(
        &store,
        MultiExitQuery {
            domain: Some("api.openai.com".to_string()),
            ..MultiExitQuery::default()
        },
    );
    assert_eq!(d_ai_still_on.resolved_outbound.as_deref(), Some("us-2"));

    // Cross-circle query without explicit bridge is strictly blocked even if default outbound exists.
    let d_cross = eval_q(
        &store,
        MultiExitQuery {
            src_circle: Some("alpha".to_string()),
            dst_circle: Some("beta".to_string()),
            isolation: Some(CircleIsolationContext {
                cross_circle_allowed: false,
                cross_circle_reason: Some("hard_isolated".to_string()),
                ..CircleIsolationContext::default()
            }),
            ..MultiExitQuery::default()
        },
    );
    assert!(d_cross.blocked);
    assert_eq!(d_cross.resolved_outbound, None);
    assert!(matches!(
        d_cross.isolation_decision,
        CrossCircleDecision::Denied { .. }
    ));

    // LoadBalance strictly stays inside pool {us-1, us-2}, never drifting to sg-default.
    store
        .upsert_group(group_spec(
            "lb-pool",
            "LB Pool",
            &["us-1", "us-2"],
            OutboundGroupStrategy::LoadBalance,
            &[],
        ))
        .unwrap();
    for key in ["flow-a", "flow-b", "flow-c", "flow-d"] {
        let picked = store
            .select_node_at(
                "lb-pool",
                &scorer,
                &nodes,
                &latency,
                Some("sg-default"),
                Some(key),
                now,
            )
            .unwrap();
        assert!(matches!(picked.selected_node(), Some("us-1" | "us-2")));
    }

    // Circle VPN share disabled strictly blocks external egress from that circle.
    let d_no_share = eval_q(
        &store,
        MultiExitQuery {
            src_circle: Some("work".to_string()),
            domain: Some("example.com".to_string()),
            isolation: Some(CircleIsolationContext {
                vpn_share_denied_reason: Some("vpn_share_disabled".to_string()),
                ..CircleIsolationContext::default()
            }),
            ..MultiExitQuery::default()
        },
    );
    assert!(d_no_share.blocked);
    assert_eq!(
        d_no_share.block_reason.as_deref(),
        Some("vpn_share_disabled")
    );
}
