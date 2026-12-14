//! Wave 8A Liquid Mesh sovereignty, hysteresis, cycle/hop-cap, battery/metered penalty,
//! Anti-Self-Lockout pin, and 0ms Human preemption E2E guard tests.

use flx_core::QosClass;
use flx_i18n::ResponseCode;
use flx_mesh::{
    EgressAdvertisement, EgressTruth, LinkMetrics, LiquidMedium, LiquidMeshEngine, LiquidPeerNode,
    LiquidRouteKind, ShareEgressPolicy, UntrustedPeerDto, UpstreamProxyCandidate, score_path,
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

#[test]
fn p1_1_share_egress_off_node_cannot_act_as_intermediate_transit_hop() {
    let mut engine = LiquidMeshEngine::new("local");
    engine.set_local_egress(EgressAdvertisement::offline());

    let mut peer_b = verified_peer("peer-b", false, 0, 0, 0);
    peer_b.egress.share_egress = ShareEgressPolicy::Off;
    let peer_c = verified_peer("peer-c", true, 12, 1, 200_000);
    engine.upsert_peer(peer_b.clone());
    engine.upsert_peer(peer_c);

    let lan = LinkMetrics::new(2, 1, 0, 500_000, LiquidMedium::LanDirect, 100);
    engine.upsert_bidirectional_edge("local", "peer-b", lan.clone());
    engine.upsert_bidirectional_edge("peer-b", "peer-c", lan);

    assert!(
        engine
            .find_best_peer_path("local", "peer-c", QosClass::ControlTunnel)
            .is_none(),
        "ShareEgressPolicy::Off peer-b MUST NOT transit overlay traffic"
    );
    let blocked = engine
        .route_target("relay-blocked.example", QosClass::ControlTunnel, 1_000)
        .unwrap();
    assert_eq!(blocked.selected_kind, LiquidRouteKind::Unreachable);

    // Flipping peer-b back to Auto immediately unlocks the 2-hop cascade
    peer_b.egress.share_egress = ShareEgressPolicy::Auto;
    engine.upsert_peer(peer_b);
    let allowed = engine
        .route_target("relay-blocked.example", QosClass::ControlTunnel, 1_100)
        .unwrap();
    assert_eq!(allowed.selected_kind, LiquidRouteKind::PeerMultiHopCascade);
    assert_eq!(allowed.hops, vec!["local", "peer-b", "peer-c"]);
}

#[test]
fn p1_2_rsi06_zero_trust_deserialize_guard_and_untrusted_dto() {
    // 1. Hostile JSON trying to forge verified identity & egress truth via UntrustedPeerDto
    let hostile = r#"{
        "node_id": "forged-peer",
        "pubkey_verified": true,
        "can_reach_internet": true,
        "egress_truth": "verified",
        "share_egress": "always",
        "region_tags": ["us"]
    }"#;
    let dto: UntrustedPeerDto = serde_json::from_str(hostile).unwrap();
    let node = dto.into_unverified_node();
    assert!(!node.pubkey_verified);
    assert!(!node.egress.can_reach_internet);
    assert_eq!(node.egress.egress_truth, EgressTruth::Unreachable);
    assert_eq!(node.egress.share_egress, ShareEgressPolicy::Off);

    let mut engine = LiquidMeshEngine::new("local");
    engine.set_local_egress(EgressAdvertisement::offline());
    engine.upsert_peer(node);
    engine.upsert_bidirectional_edge(
        "local",
        "forged-peer",
        LinkMetrics::new(1, 0, 0, 1_000_000, LiquidMedium::LanDirect, 100),
    );
    let d = engine
        .route_target("target.example", QosClass::ControlTunnel, 1_000)
        .unwrap();
    assert_eq!(d.selected_kind, LiquidRouteKind::Unreachable);

    // 2. Static source guard: none of the 7 authoritative structs may derive Deserialize
    let src = include_str!("../src/liquid_types.rs");
    let lines: Vec<&str> = src.lines().collect();
    for ty in [
        "pub struct TargetProbeMetric",
        "pub struct EgressAdvertisement",
        "pub struct LiquidPeerNode",
        "pub struct UpstreamProxyCandidate",
        "pub struct DestinationPin",
        "pub struct LiquidRouteDecision",
        "pub struct LiquidStatusSnapshot",
    ] {
        let idx = lines
            .iter()
            .position(|l| l.contains(ty))
            .unwrap_or_else(|| panic!("missing {ty}"));
        let window = &lines[idx.saturating_sub(4)..idx];
        assert!(
            !window.iter().any(|l| l.contains("Deserialize")),
            "RSI #06 violation: {ty} must not derive Deserialize"
        );
    }
}

#[test]
fn p1_3_case_normalization_anti_self_lockout_bypass_p2_2_battery_and_p2_5_saturating() {
    let mut engine = LiquidMeshEngine::new("local");
    engine.set_local_egress(EgressAdvertisement::offline());

    let fast_exit = verified_peer("peer-exit", true, 10, 1, 200_000);
    let mut relay_bat = verified_peer("relay-battery", false, 0, 0, 0);
    relay_bat.egress.metered_or_low_battery = true;
    let relay_ac = verified_peer("relay-ac", false, 0, 0, 0);
    engine.upsert_peer(fast_exit);
    engine.upsert_peer(relay_bat);
    engine.upsert_peer(relay_ac);
    let m = |rtt| LinkMetrics::new(rtt, 1, 0, 300_000, LiquidMedium::LanDirect, 100);
    engine.upsert_bidirectional_edge("local", "relay-battery", m(2));
    engine.upsert_bidirectional_edge("relay-battery", "peer-exit", m(2));
    engine.upsert_bidirectional_edge("local", "relay-ac", m(15));
    engine.upsert_bidirectional_edge("relay-ac", "peer-exit", m(15));

    // P2-2: Intermediate hop battery penalty propagates -> chooses unmetered relay-ac over faster relay-battery
    let d_bat = engine
        .route_target("app.example", QosClass::ControlTunnel, 1_000)
        .unwrap();
    assert_eq!(d_bat.hops, vec!["local", "relay-ac", "peer-exit"]);

    // Add a 1ms LAN upstream proxy; P1-3(d) AntiSelfLockoutPins must STILL force PinnedBypass!
    engine.upsert_upstream(UpstreamProxyCandidate {
        name: "Fast-Proxy".into(),
        region_tags: vec![],
        metrics: m(1),
        truth: EgressTruth::Verified,
        target_metrics: vec![],
    });

    // P1-3(d): AntiSelfLockoutPins ALWAYS force PinnedBypass even when local egress is offline
    for pinned in [
        "127.0.0.1",
        "::1",
        "localhost",
        "api.openai.com",
        "API.OPENAI.COM",
    ] {
        let d = engine
            .route_target(pinned, QosClass::ControlTunnel, 1_000)
            .unwrap();
        assert_eq!(
            d.selected_kind,
            LiquidRouteKind::PinnedBypass,
            "target={pinned}"
        );
        assert_eq!(d.hops, vec!["local"], "target={pinned}");
        assert_eq!(d.reason_code, "anti_self_lockout_pinned_bypass");
    }

    // P1-3(a): Case-insensitive pin ownership & lookup (API.EXAMPLE.ORG cannot bypass api.example.org)
    engine
        .set_pin(
            "api.example.org",
            Some("peer-exit".into()),
            true,
            None,
            2_000,
        )
        .unwrap();
    let ai_override = engine
        .set_pin(
            "API.EXAMPLE.ORG",
            Some("local".into()),
            false,
            Some(60_000),
            2_100,
        )
        .unwrap_err();
    assert_eq!(ai_override.code, ResponseCode::Unauthorized);
    let ai_clear = engine
        .clear_pin("Api.Example.Org", false, 2_200)
        .unwrap_err();
    assert_eq!(ai_clear.code, ResponseCode::Unauthorized);
    let d_upper = engine
        .route_target("API.EXAMPLE.ORG", QosClass::ControlTunnel, 2_300)
        .unwrap();
    assert_eq!(d_upper.target, "api.example.org");
    assert_eq!(d_upper.reason_code, "destination_pinned");
    assert_eq!(d_upper.hops, vec!["local", "relay-ac", "peer-exit"]);

    // P2-5: Saturating arithmetic in score_path never overflows on extreme inputs
    for qos in [
        QosClass::Signaling,
        QosClass::ControlTunnel,
        QosClass::RealtimeAv,
        QosClass::DatabaseLongLived,
        QosClass::ObjectStream,
        QosClass::Bulk,
    ] {
        let s = score_path(
            qos,
            u32::MAX,
            u32::MAX,
            u16::MAX,
            0,
            usize::MAX,
            LiquidMedium::Relay443,
            true,
            EgressTruth::Degraded,
        );
        assert!(s > 0);
    }
}
