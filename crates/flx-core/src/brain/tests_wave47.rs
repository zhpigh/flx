//! Wave 47 zero-mock unit regression tests requiring `pub(crate)` lock-poison helpers
//! (`AdaptiveNodeScorer::poison_for_test` and `ProtocolLadder::poison_for_test`).

use std::collections::BTreeMap;
use std::time::Instant;

use crate::config::{OutboundNode, OutboundProtocol};
use crate::routing::{
    AdaptiveNodeScorer, OutagePolicy, OutboundGroupSpec, OutboundGroupStore, OutboundGroupStrategy,
    ProtocolLadder,
};

use super::router::{BrainModelRouter, BrainRouteQuery};

fn sample_node(name: &str) -> OutboundNode {
    OutboundNode {
        name: name.to_string(),
        protocol: OutboundProtocol::Hysteria2,
        server: "198.51.100.42".to_string(),
        port: 443,
        credential_ref: Some("pw".to_string()),
        group: Some("us-pool".to_string()),
        transport_options: BTreeMap::new(),
        last_rtt_ms: None,
    }
}

fn strict_hold_groups() -> OutboundGroupStore {
    let mut groups = OutboundGroupStore::new();
    groups
        .upsert_group(OutboundGroupSpec {
            group_id: "ai-us-pool".into(),
            name: "AI US Pool".into(),
            enabled: true,
            node_ids: vec!["us-hy2-1".into()],
            strategy: OutboundGroupStrategy::Fastest,
            outage_policy: OutagePolicy::StrictHold,
            bindings: Vec::new(),
        })
        .unwrap();
    groups
}

#[test]
fn p1_2_poisoned_ladder_fails_closed_with_and_without_group() {
    let groups = strict_hold_groups();
    let scorer = AdaptiveNodeScorer::new();
    let ladder = ProtocolLadder::new();
    let nodes = vec![sample_node("us-hy2-1"), sample_node("default-ok")];
    let now = Instant::now();

    ladder.poison_for_test();
    assert!(ladder.is_poisoned());
    assert!(!scorer.is_poisoned());

    // Without outbound_group_id: must NOT fall back to default_outbound.
    let q_no_group = BrainRouteQuery {
        model: Some("gpt-4o".into()),
        ..Default::default()
    };
    let dec_no_group = BrainModelRouter::evaluate_at(
        &q_no_group,
        &groups,
        &scorer,
        &ladder,
        &nodes,
        Some("default-ok"),
        now,
    )
    .unwrap();
    assert!(dec_no_group.blocked);
    assert_eq!(dec_no_group.selected_outbound, None);
    assert!(!dec_no_group.strict_hold_enforced);
    assert_eq!(dec_no_group.reason, "fail_closed_poisoned");

    // With StrictHold outbound_group_id while scorer is unpoisoned: must STILL fail closed.
    let q_group = BrainRouteQuery {
        model: Some("claude-sonnet-4-5".into()),
        outbound_group_id: Some("ai-us-pool".into()),
        ..Default::default()
    };
    let dec_group = BrainModelRouter::evaluate_at(
        &q_group,
        &groups,
        &scorer,
        &ladder,
        &nodes,
        Some("default-ok"),
        now,
    )
    .unwrap();
    assert!(dec_group.blocked);
    assert_eq!(dec_group.selected_outbound, None);
    assert!(dec_group.strict_hold_enforced);
    assert_eq!(dec_group.outbound_group_id.as_deref(), Some("ai-us-pool"));
    assert_eq!(dec_group.reason, "fail_closed_poisoned");
}

#[test]
fn p1_2_poisoned_scorer_fails_closed_with_and_without_group() {
    let groups = strict_hold_groups();
    let scorer = AdaptiveNodeScorer::new();
    let ladder = ProtocolLadder::new();
    let nodes = vec![sample_node("us-hy2-1"), sample_node("default-ok")];
    let now = Instant::now();

    scorer.poison_for_test();
    assert!(scorer.is_poisoned());
    assert!(!ladder.is_poisoned());

    let q_no_group = BrainRouteQuery {
        model: Some("gpt-4o".into()),
        ..Default::default()
    };
    let dec = BrainModelRouter::evaluate_at(
        &q_no_group,
        &groups,
        &scorer,
        &ladder,
        &nodes,
        Some("default-ok"),
        now,
    )
    .unwrap();
    assert!(dec.blocked);
    assert_eq!(dec.selected_outbound, None);
    assert_eq!(dec.reason, "fail_closed_poisoned");

    let q_group = BrainRouteQuery {
        model: Some("claude-sonnet-4-5".into()),
        outbound_group_id: Some("ai-us-pool".into()),
        ..Default::default()
    };
    let dec_g = BrainModelRouter::evaluate_at(
        &q_group,
        &groups,
        &scorer,
        &ladder,
        &nodes,
        Some("default-ok"),
        now,
    )
    .unwrap();
    assert!(dec_g.blocked);
    assert_eq!(dec_g.selected_outbound, None);
    assert!(dec_g.strict_hold_enforced);
    assert_eq!(dec_g.reason, "fail_closed_poisoned");
}
