//! Zero-mock security regression tests for Wave 31A-Core `flx-core::routing`
//! (P0-2, P0-3, P1-1, P1-2, P1-3, P1-6, P2-2).

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use flx_core::routing::{MAX_GROUP_BINDING_LEN, MAX_GROUP_BINDINGS};
use flx_core::{
    AdaptiveNodeScorer, AdaptiveScorerConfig, AutoQuarantineConfig, CircleIsolationContext,
    CrossCircleDecision, GroupSelectionOutcome, MAX_GROUP_NODES, MultiExitBinding,
    MultiExitPlanner, MultiExitQuery, OutagePolicy, OutboundGroupError, OutboundGroupSpec,
    OutboundGroupStore, OutboundGroupStrategy, OutboundNode, OutboundProtocol, SourceSelector,
    TargetRef,
};

fn node_with(name: &str, server: &str, port: u16) -> OutboundNode {
    OutboundNode {
        name: name.to_string(),
        protocol: OutboundProtocol::Shadowsocks,
        server: server.to_string(),
        port,
        credential_ref: Some("secret".to_string()),
        group: Some("sub-a".to_string()),
        transport_options: BTreeMap::new(),
        last_rtt_ms: None,
    }
}

fn real_node(name: &str) -> OutboundNode {
    node_with(name, "203.0.113.10", 443)
}

fn fast_trip_scorer() -> AdaptiveNodeScorer {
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
fn p0_2_forged_isolation_json_rejected_and_circle_egress_and_target_ref_fail_closed() {
    // 1. Forged `isolation` in JSON MUST be rejected by `skip_deserializing` + `deny_unknown_fields`.
    let forged =
        r#"{"src_circle":"alpha","dst_circle":"beta","isolation":{"cross_circle_allowed":true}}"#;
    assert!(serde_json::from_str::<MultiExitQuery>(forged).is_err());
    // Unknown field on MultiExitQuery MUST also be rejected.
    assert!(serde_json::from_str::<MultiExitQuery>(r#"{"domain":"a.com","evil":1}"#).is_err());

    let nodes = vec![real_node("n1"), real_node("host-default")];
    let scorer = fast_trip_scorer();
    assert!(!scorer.is_poisoned());
    let now = Instant::now();
    let mut store = OutboundGroupStore::new();
    store
        .select_ephemeral_pool(
            vec!["n1".into()],
            OutboundGroupStrategy::Fastest,
            OutagePolicy::StrictHold,
            true,
        )
        .unwrap();

    let mut planner = MultiExitPlanner::new();
    // Binding that redirects alpha -> circle:beta without bridge!
    planner
        .upsert_binding(MultiExitBinding {
            binding_id: "cross-circle-redirect".into(),
            enabled: true,
            priority: 1,
            source: SourceSelector::Domain {
                suffix: "beta.internal".into(),
            },
            target: TargetRef::Circle {
                circle_id: "beta".into(),
            },
        })
        .unwrap();

    // 2. Circle external egress with `isolation: None` MUST fail closed (never reach ephemeral_pool/default).
    let d_none = planner.evaluate_at(
        &MultiExitQuery {
            src_circle: Some("alpha".into()),
            domain: Some("example.com".into()),
            isolation: None,
            ..MultiExitQuery::default()
        },
        &store,
        &scorer,
        &nodes,
        &HashMap::new(),
        Some("host-default"),
        now,
    );
    assert!(d_none.blocked);
    assert_eq!(d_none.resolved_outbound, None);
    assert_eq!(
        d_none.block_reason.as_deref(),
        Some("circle_egress_missing_isolation_context")
    );

    // 3. Circle external egress with empty isolation context MUST fail closed.
    let d_empty = planner.evaluate_at(
        &MultiExitQuery {
            src_circle: Some("alpha".into()),
            domain: Some("example.com".into()),
            isolation: Some(CircleIsolationContext::default()),
            ..MultiExitQuery::default()
        },
        &store,
        &scorer,
        &nodes,
        &HashMap::new(),
        Some("host-default"),
        now,
    );
    assert!(d_empty.blocked);
    assert_eq!(d_empty.resolved_outbound, None);

    // 4. `TargetRef::Circle { circle_id: "beta" }` from `src_circle: "alpha"` (same-circle query!)
    //    MUST fail closed because cross-circle isolation prohibits jumping into `beta` without bridge!
    let d_jump = planner.evaluate_at(
        &MultiExitQuery {
            src_circle: Some("alpha".into()),
            dst_circle: Some("alpha".into()),
            domain: Some("svc.beta.internal".into()),
            isolation: Some(CircleIsolationContext {
                cross_circle_allowed: true,
                ..CircleIsolationContext::default()
            }),
            ..MultiExitQuery::default()
        },
        &store,
        &scorer,
        &nodes,
        &HashMap::new(),
        Some("host-default"),
        now,
    );
    assert!(d_jump.blocked);
    assert_eq!(d_jump.resolved_outbound, None);
    assert_eq!(
        d_jump.block_reason.as_deref(),
        Some("cross_circle_target_ref_denied")
    );
    assert!(matches!(
        d_jump.isolation_decision,
        CrossCircleDecision::Denied {
            ref src_circle,
            ref dst_circle,
            ..
        } if src_circle == "alpha" && dst_circle == "beta"
    ));
}

#[test]
fn p1_1_bounded_bindings_and_pre_dedup_node_cap_and_p1_6_pre_lookup_slugs() {
    let mut store = OutboundGroupStore::new();

    // Pre-dedup cap: > MAX_GROUP_NODES duplicate entries rejected BEFORE dedup.
    let dup_nodes = vec!["n1".to_string(); MAX_GROUP_NODES + 1];
    assert_eq!(
        store.upsert_group(OutboundGroupSpec {
            group_id: "g1".into(),
            name: "G1".into(),
            enabled: true,
            node_ids: dup_nodes,
            strategy: OutboundGroupStrategy::Fastest,
            outage_policy: OutagePolicy::StrictHold,
            bindings: vec![],
        }),
        Err(OutboundGroupError::TooManyNodes("g1".into()))
    );

    // Bindings count cap (> MAX_GROUP_BINDINGS).
    let many_bindings: Vec<String> = (0..=MAX_GROUP_BINDINGS)
        .map(|i| format!("domain:d{i}.example.com"))
        .collect();
    assert_eq!(
        store.upsert_group(OutboundGroupSpec {
            group_id: "g1".into(),
            name: "G1".into(),
            enabled: true,
            node_ids: vec!["n1".into()],
            strategy: OutboundGroupStrategy::Fastest,
            outage_policy: OutagePolicy::StrictHold,
            bindings: many_bindings,
        }),
        Err(OutboundGroupError::TooManyBindings("g1".into()))
    );

    // Binding byte cap (> MAX_GROUP_BINDING_LEN) & control char rejection (never silently dropped).
    let long_binding = "a".repeat(MAX_GROUP_BINDING_LEN + 1);
    for bad_binding in [long_binding, "pack:openai\n".into(), "   ".into()] {
        assert!(matches!(
            store.upsert_group(OutboundGroupSpec {
                group_id: "g1".into(),
                name: "G1".into(),
                enabled: true,
                node_ids: vec!["n1".into()],
                strategy: OutboundGroupStrategy::Fastest,
                outage_policy: OutagePolicy::StrictHold,
                bindings: vec![bad_binding],
            }),
            Err(OutboundGroupError::InvalidBinding(_))
        ));
    }

    // P1-6: toggle_group & delete_group reject invalid/overlong/control-char IDs before map lookup.
    let bad_gid = format!("{}\n\r", "INVALID!".repeat(20));
    assert!(matches!(
        store.toggle_group(&bad_gid, false),
        Err(OutboundGroupError::InvalidGroupId(ref s)) if s.len() <= 32 && !s.contains('\n')
    ));
    assert!(matches!(
        store.delete_group(&bad_gid),
        Err(OutboundGroupError::InvalidGroupId(ref s)) if s.len() <= 32 && !s.contains('\n')
    ));
}

#[test]
fn p1_2_exit_only_no_host_default_leak_p1_3_placeholder_health_and_p2_2_block_reason() {
    let nodes = vec![
        real_node("n1"),
        real_node("host-default"),
        node_with("Sneaky Loopback", "127.0.0.1", 443),
        node_with("Zero Port Node", "203.0.113.20", 0),
        node_with("FakeIp Trap", "198.18.0.5", 443),
    ];
    let scorer = fast_trip_scorer();
    let now = Instant::now();
    // Trip n1 so shared pool has 0 healthy nodes.
    scorer.record_failure_at("n1", now);
    scorer.record_failure_at("n1", now);

    let mut store = OutboundGroupStore::new();
    store
        .upsert_group(OutboundGroupSpec {
            group_id: "shared-fb".into(),
            name: "Shared FB".into(),
            enabled: true,
            node_ids: vec!["n1".into()],
            strategy: OutboundGroupStrategy::Fastest,
            outage_policy: OutagePolicy::FallbackDefault,
            bindings: vec![],
        })
        .unwrap();

    // P1-2 + P2-2: Borrowed circle on a FallbackDefault group MUST NOT leak to `host-default`
    // and emits `group_all_unavailable_no_default` (not misleading `strict_hold`).
    let planner = MultiExitPlanner::new();
    let dec = planner.evaluate_at(
        &MultiExitQuery {
            src_circle: Some("family".into()),
            domain: Some("example.com".into()),
            isolation: Some(CircleIsolationContext {
                vpn_share_target_group: Some("shared-fb".into()),
                ..CircleIsolationContext::default()
            }),
            ..MultiExitQuery::default()
        },
        &store,
        &scorer,
        &nodes,
        &HashMap::new(),
        Some("host-default"),
        now,
    );
    assert!(dec.blocked);
    assert_eq!(dec.resolved_outbound, None);
    assert_eq!(
        dec.block_reason.as_deref(),
        Some("group_all_unavailable_no_default")
    );

    // P1-3: FallbackDefault MUST NOT fall back to server-based placeholders or quarantined default!
    for bad_default in ["Sneaky Loopback", "Zero Port Node", "FakeIp Trap"] {
        let out = store
            .select_node_at(
                "shared-fb",
                &scorer,
                &nodes,
                &HashMap::new(),
                Some(bad_default),
                None,
                now,
            )
            .unwrap();
        assert!(
            matches!(
                out,
                GroupSelectionOutcome::GroupAllUnavailable {
                    strict_hold: false,
                    can_switch_to_default: false,
                    ..
                }
            ),
            "placeholder {bad_default} must not be selected by FallbackDefault"
        );
    }

    // Quarantined host-default also rejected by FallbackDefault and Step 5 global fallback.
    scorer.record_failure_at("host-default", now);
    scorer.record_failure_at("host-default", now);
    let q_out = store
        .select_node_at(
            "shared-fb",
            &scorer,
            &nodes,
            &HashMap::new(),
            Some("host-default"),
            None,
            now,
        )
        .unwrap();
    assert!(q_out.is_all_unavailable());

    let step5 = planner.evaluate_at(
        &MultiExitQuery {
            domain: Some("example.com".into()),
            ..MultiExitQuery::default()
        },
        &OutboundGroupStore::new(),
        &scorer,
        &nodes,
        &HashMap::new(),
        Some("Sneaky Loopback"),
        now,
    );
    assert!(step5.blocked);
    assert_eq!(step5.resolved_outbound, None);

    // TargetRef::SingleNode binding to a server-based placeholder fails closed.
    let mut single_planner = MultiExitPlanner::new();
    single_planner
        .upsert_binding(MultiExitBinding {
            binding_id: "bad-single".into(),
            enabled: true,
            priority: 1,
            source: SourceSelector::Any,
            target: TargetRef::SingleNode {
                node_id: "Sneaky Loopback".into(),
            },
        })
        .unwrap();
    let single_dec = single_planner.evaluate_at(
        &MultiExitQuery::default(),
        &OutboundGroupStore::new(),
        &scorer,
        &nodes,
        &HashMap::new(),
        None,
        now,
    );
    assert!(single_dec.blocked);
    assert_eq!(single_dec.resolved_outbound, None);
}
