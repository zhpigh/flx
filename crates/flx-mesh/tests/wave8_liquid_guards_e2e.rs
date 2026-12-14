//! Wave 8A Liquid Mesh sovereignty, hysteresis, cycle/hop-cap, battery/metered penalty,
//! Anti-Self-Lockout pin, and 0ms Human preemption E2E guard tests.

use flx_core::QosClass;
use flx_i18n::ResponseCode;
use flx_mesh::{
    EgressAdvertisement, EgressTruth, LinkMetrics, LiquidMedium, LiquidMeshEngine, LiquidPeerNode,
    LiquidRouteKind, ShareEgressPolicy,
};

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

#[test]
fn e2e_3_hysteresis_cycle_hop_cap_battery_sovereignty_and_preemption_guards() {
    let mut engine = LiquidMeshEngine::new("n0").with_hysteresis(1_500, 3_000);
    engine.set_local_egress(EgressAdvertisement::offline());

    let mut rogue = verified_peer("rogue-unpaired", true, 1, 0, 1_000_000);
    rogue.pubkey_verified = false;
    engine.upsert_peer(rogue);
    let mut private_peer = verified_peer("peer-off", true, 1, 0, 1_000_000);
    private_peer.egress.share_egress = ShareEgressPolicy::Off;
    engine.upsert_peer(private_peer);
    let lan_1ms = LinkMetrics::new(1, 0, 0, 1_000_000, LiquidMedium::LanDirect, 100);
    engine.upsert_bidirectional_edge("n0", "rogue-unpaired", lan_1ms.clone());
    engine.upsert_bidirectional_edge("n0", "peer-off", lan_1ms);

    // Cycle n0 <-> n1 <-> n2 <-> n0 plus strictly 4-hop n5-too-far (n0->n2->n3->n4->n5 = 4 > MAX_LIQUID_HOPS=3)
    for id in ["n1", "n2", "n3", "n4"] {
        engine.upsert_peer(verified_peer(id, false, 0, 0, 0));
    }
    engine.upsert_peer(verified_peer("n5-too-far", true, 5, 1, 500_000));
    let fast = LinkMetrics::new(5, 1, 0, 200_000, LiquidMedium::LanDirect, 100);
    for (a, b) in [
        ("n0", "n1"),
        ("n1", "n2"),
        ("n2", "n0"),
        ("n2", "n3"),
        ("n3", "n4"),
        ("n4", "n5-too-far"),
    ] {
        engine.upsert_bidirectional_edge(a, b, fast.clone());
    }

    let unreachable = engine
        .route_target("blocked.example", QosClass::ControlTunnel, 1_000)
        .unwrap();
    assert_eq!(unreachable.selected_kind, LiquidRouteKind::Unreachable);
    for expected in [
        "unverified_peer",
        "share_egress_off",
        "no_overlay_path_within_max_hops",
    ] {
        assert!(
            unreachable
                .alternatives_considered
                .iter()
                .any(|a| a.rejected_reason.as_deref() == Some(expected)),
            "missing rejection reason {expected}"
        );
    }

    // Battery/metered peer penalized below unmetered AC peer, used only as fallback
    let mut battery_peer = verified_peer("peer-battery", true, 5, 1, 200_000);
    battery_peer.egress.metered_or_low_battery = true;
    engine.upsert_peer(battery_peer);
    engine.upsert_peer(verified_peer("peer-ac", true, 40, 2, 100_000));
    engine.upsert_bidirectional_edge("n0", "peer-battery", fast.clone());
    engine.upsert_bidirectional_edge("n0", "peer-ac", fast.clone());

    let d_ac = engine
        .route_target("stable.example", QosClass::ControlTunnel, 1_000)
        .unwrap();
    assert_eq!(d_ac.hops, vec!["n0", "peer-ac"]);

    // Slightly better peer-ac2 (< 15% improvement) held by min_hold and margin hysteresis
    engine.upsert_peer(verified_peer("peer-ac2", true, 36, 2, 100_000));
    engine.upsert_bidirectional_edge("n0", "peer-ac2", fast);
    let d_hold_time = engine
        .route_target("stable.example", QosClass::ControlTunnel, 2_000)
        .unwrap();
    assert_eq!(d_hold_time.hops, vec!["n0", "peer-ac"]);
    assert_eq!(d_hold_time.reason_code, "hysteresis_hold_min_duration");

    let d_hold_margin = engine
        .route_target("stable.example", QosClass::ControlTunnel, 5_000)
        .unwrap();
    assert_eq!(d_hold_margin.hops, vec!["n0", "peer-ac"]);
    assert_eq!(d_hold_margin.reason_code, "hysteresis_hold_margin");

    // Big improvement (> 15%) after hold window -> switches cleanly
    engine.upsert_peer(verified_peer("peer-ac2", true, 10, 1, 200_000));
    let d_switch = engine
        .route_target("stable.example", QosClass::ControlTunnel, 5_500)
        .unwrap();
    assert_eq!(d_switch.hops, vec!["n0", "peer-ac2"]);

    // Anti-Self-Lockout pin guard + AI TTL pin + 0ms Human preemption
    let pin_err = engine
        .set_pin(
            "api.openai.com",
            Some("peer-ac".into()),
            false,
            Some(60_000),
            6_000,
        )
        .unwrap_err();
    assert_eq!(pin_err.code, ResponseCode::PinnedByAntiSelfLockout);

    engine
        .set_pin(
            "stable.example",
            Some("peer-ac".into()),
            false,
            Some(1_000),
            6_000,
        )
        .unwrap();
    let d_pinned = engine
        .route_target("stable.example", QosClass::ControlTunnel, 6_500)
        .unwrap();
    assert_eq!(d_pinned.hops, vec!["n0", "peer-ac"]);
    assert_eq!(d_pinned.reason_code, "destination_pinned");

    // AI pin expires after TTL cleanly
    let d_after_ttl = engine
        .route_target("stable.example", QosClass::ControlTunnel, 7_500)
        .unwrap();
    assert_eq!(d_after_ttl.reason_code, "hysteresis_hold_min_duration");

    // Re-pin by AI, then Human immediately preempts (0ms) and blocks AI override
    engine
        .set_pin(
            "stable.example",
            Some("peer-ac".into()),
            false,
            Some(60_000),
            7_600,
        )
        .unwrap();
    assert_eq!(engine.preempt_ai_pins(), 1);
    engine
        .set_pin("stable.example", Some("peer-ac2".into()), true, None, 7_700)
        .unwrap();
    let override_err = engine
        .set_pin(
            "stable.example",
            Some("peer-ac".into()),
            false,
            Some(1_000),
            7_800,
        )
        .unwrap_err();
    assert_eq!(override_err.code, ResponseCode::Unauthorized);

    engine.mark_edge_health("n0", "peer-ac", false);
    engine.mark_edge_health("n0", "peer-ac2", false);
    let d_fallback = engine
        .route_target("fallback.example", QosClass::ControlTunnel, 8_000)
        .unwrap();
    assert_eq!(d_fallback.hops, vec!["n0", "peer-battery"]);
}
