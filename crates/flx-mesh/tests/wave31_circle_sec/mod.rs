//! Zero-mock security regression tests for Wave 31A-Core `flx-mesh::circle` (P1-4, P1-5, P1-6, P2-2).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use flx_core::Actor;
use flx_mesh::circle::{generate_entropy_32, generate_entropy_32_with};
use flx_mesh::{
    BridgeRule, CircleError, CircleManager, CrossCircleDenyReason, CrossCircleVerdict,
    PERSONAL_CIRCLE_ID, VpnSharePolicy, format_ipv4_ptr,
};

fn human() -> Actor {
    Actor::Human("alice".to_string())
}

fn ai() -> Actor {
    Actor::Ai("agent-x".to_string())
}

#[test]
fn p1_4_ipv4_mapped_ipv6_ptr_unicode_dns_offline_peer_and_disabled_circle_signing() {
    let mut mgr = CircleManager::with_seed([11u8; 32]);
    let owner = human();
    mgr.create_circle("alpha", "Alpha", &owner).unwrap();
    mgr.create_circle("beta", "Beta", &owner).unwrap();

    let a = mgr.add_peer("alpha", "peer-a", "dev-a", &owner).unwrap();
    let b = mgr.add_peer("alpha", "peer-b", "dev-b", &owner).unwrap();
    let d = mgr.add_peer("beta", "peer-d", "dev-d", &owner).unwrap();

    // 1. IPv4-mapped IPv6 `::ffff:100.64.x.y` MUST unwrap and obey hard isolation.
    let mapped_d = IpAddr::V6(d.virtual_ip.to_ipv6_mapped());
    let mapped_b = IpAddr::V6(b.virtual_ip.to_ipv6_mapped());
    assert_eq!(
        mgr.evaluate_packet_ip("alpha", "peer-a", mapped_d, 443),
        CrossCircleVerdict::Deny {
            reason: CrossCircleDenyReason::HardIsolated,
            src_circle: "alpha".to_string(),
            dst_circle: Some("beta".to_string()),
        }
    );
    assert!(
        mgr.evaluate_packet_ip("alpha", "peer-a", mapped_b, 22)
            .is_allowed()
    );
    // Native public IPv6 is external egress.
    let pub_v6 = IpAddr::V6(Ipv6Addr::new(0x2001, 0x4860, 0x4860, 0, 0, 0, 0, 0x8888));
    assert_eq!(
        mgr.evaluate_packet_ip("alpha", "peer-a", pub_v6, 443),
        CrossCircleVerdict::AllowExternalEgress {
            circle_id: "alpha".to_string()
        }
    );

    // 2. Reverse PTR (`*.64.100.in-addr.arpa`) NEVER leaks to AllowExternalEgress.
    let ptr_beta = format_ipv4_ptr(d.virtual_ip);
    assert_eq!(
        mgr.evaluate_dns_query("alpha", "peer-a", &ptr_beta),
        CrossCircleVerdict::Deny {
            reason: CrossCircleDenyReason::CrossCircleDnsDenied,
            src_circle: "alpha".to_string(),
            dst_circle: Some("beta".to_string()),
        }
    );
    let ptr_unalloc = format_ipv4_ptr(Ipv4Addr::new(100, 99, 12, 34));
    assert_eq!(
        mgr.evaluate_dns_query("alpha", "peer-a", &ptr_unalloc),
        CrossCircleVerdict::Deny {
            reason: CrossCircleDenyReason::UnallocatedCgnatTarget,
            src_circle: "alpha".to_string(),
            dst_circle: None,
        }
    );
    assert_eq!(
        mgr.evaluate_dns_query("alpha", "peer-a", "1.64.100.in-addr.arpa"),
        CrossCircleVerdict::Deny {
            reason: CrossCircleDenyReason::InvalidDnsName,
            src_circle: "alpha".to_string(),
            dst_circle: None,
        }
    );
    // Same-circle online peer PTR is allowed.
    let ptr_same = format_ipv4_ptr(b.virtual_ip);
    assert!(
        mgr.evaluate_dns_query("alpha", "peer-a", &ptr_same)
            .is_allowed()
    );

    // 3. Invisible Unicode / bidi / whitespace / overlong FQDN / bare TLD MUST be InvalidDnsName.
    let long_fqdn = format!("{}.flx", "a".repeat(255));
    for bad in [
        "dev-d.beta.flx\u{200b}",
        "\u{202e}dev-d.beta.flx",
        " dev-d.beta.flx ",
        "dev-d.beta.flx\t",
        "flx",
        "dev..alpha.flx",
        long_fqdn.as_str(),
    ] {
        assert_eq!(
            mgr.evaluate_dns_query("alpha", "peer-a", bad),
            CrossCircleVerdict::Deny {
                reason: CrossCircleDenyReason::InvalidDnsName,
                src_circle: "alpha".to_string(),
                dst_circle: None,
            },
            "bad DNS name must be denied: {bad:?}"
        );
    }

    // 4. Offline destination peer MUST be denied for both same-circle and bridged cross-circle.
    let bridge = BridgeRule {
        src_circle: "alpha".to_string(),
        src_peer: "peer-a".to_string(),
        dst_circle: "beta".to_string(),
        dst_peer: "peer-d".to_string(),
        dst_port: 8443,
    };
    mgr.add_bridge_rule(bridge, &owner).unwrap();
    assert!(
        mgr.evaluate_packet("alpha", "peer-a", d.virtual_ip, 8443)
            .is_allowed()
    );
    assert!(
        mgr.evaluate_dns_query("alpha", "peer-a", "dev-d.beta.flx")
            .is_allowed()
    );

    mgr.disconnect_peer("beta", "peer-d", &owner).unwrap();
    mgr.disconnect_peer("alpha", "peer-b", &owner).unwrap();
    assert!(
        !mgr.evaluate_packet("alpha", "peer-a", d.virtual_ip, 8443)
            .is_allowed()
    );
    assert!(
        !mgr.evaluate_dns_query("alpha", "peer-a", "dev-d.beta.flx")
            .is_allowed()
    );
    assert!(
        !mgr.evaluate_packet("alpha", "peer-a", b.virtual_ip, 22)
            .is_allowed()
    );
    assert!(
        !mgr.evaluate_dns_query("alpha", "peer-a", "dev-b.alpha.flx")
            .is_allowed()
    );
    assert!(
        !mgr.evaluate_dns_query("alpha", "peer-a", &ptr_same)
            .is_allowed()
    );
    let _ = a;

    // 5. Disabled circle MUST NOT sign frames (matches verify_circle_frame).
    mgr.toggle_circle("alpha", false, &owner).unwrap();
    assert_eq!(
        mgr.authenticate_circle_frame("alpha", b"frame-data"),
        Err(CircleError::CircleDisabled("alpha".to_string()))
    );
}

#[test]
fn p1_5_csprng_fail_closed_and_debug_redacts_local_seed() {
    // Real OS CSPRNG succeeds and returns non-zero entropy.
    let ent = generate_entropy_32().expect("OS CSPRNG");
    assert!(ent.iter().any(|&b| b != 0));

    // CSPRNG error MUST fail closed (never degrade to timestamp/pointer).
    let err = generate_entropy_32_with(|_| Err("os_rng_unavailable".to_string()));
    assert!(matches!(err, Err(CircleError::EntropyFailure(_))));

    // All-zero CSPRNG output MUST fail closed.
    let zero_err = generate_entropy_32_with(|buf| {
        buf.fill(0);
        Ok(())
    });
    assert!(matches!(zero_err, Err(CircleError::EntropyFailure(_))));

    // CircleManager Debug output MUST redact local_seed and CircleRootKey.
    let sentinel_seed = [0xABu8; 32];
    let mgr = CircleManager::with_seed(sentinel_seed);
    let dbg = format!("{mgr:?}");
    assert!(dbg.contains("CircleLocalSeed([REDACTED])"));
    assert!(dbg.contains("CircleRootKey([REDACTED])"));
    assert!(!dbg.contains("171, 171, 171"));
}

#[test]
fn p1_6_pre_lookup_slug_validation_and_p2_2_revocation_apis() {
    let mut mgr = CircleManager::with_seed([22u8; 32]);
    let owner = human();
    mgr.create_circle("alpha", "Alpha", &owner).unwrap();
    mgr.create_circle("beta", "Beta", &owner).unwrap();
    mgr.add_peer("alpha", "peer-a", "dev-a", &owner).unwrap();
    mgr.add_peer("beta", "peer-d", "dev-d", &owner).unwrap();

    // P1-6: Invalid/overlong/control-char circle_id rejected BEFORE map lookup.
    let huge_bad = format!("{}\n\r\x07", "BAD!".repeat(30));
    assert!(matches!(
        mgr.toggle_circle(&huge_bad, false, &owner),
        Err(CircleError::InvalidCircleId(ref s, _)) if s.len() <= 32 && !s.contains('\n')
    ));
    assert!(matches!(
        mgr.set_vpn_share_policy(&huge_bad, VpnSharePolicy::Disabled, &owner),
        Err(CircleError::InvalidCircleId(ref s, _)) if s.len() <= 32
    ));
    assert!(matches!(
        mgr.add_bridge_rule(
            BridgeRule {
                src_circle: huge_bad.clone(),
                src_peer: "peer-a".into(),
                dst_circle: "beta".into(),
                dst_peer: "peer-d".into(),
                dst_port: 443,
            },
            &owner,
        ),
        Err(CircleError::InvalidCircleId(..))
    ));

    // P2-2: Revocation APIs (bridge, peer, circle) enforce human actor & purge state cleanly.
    let rule = BridgeRule {
        src_circle: "alpha".into(),
        src_peer: "peer-a".into(),
        dst_circle: "beta".into(),
        dst_peer: "peer-d".into(),
        dst_port: 8443,
    };
    mgr.add_bridge_rule(rule.clone(), &owner).unwrap();
    assert!(matches!(
        mgr.remove_bridge_rule(&rule, &ai()),
        Err(CircleError::HumanActorRequired("remove_bridge_rule"))
    ));
    assert!(mgr.remove_bridge_rule(&rule, &owner).unwrap());
    assert!(mgr.list_bridges().is_empty());

    // Re-add bridge then remove_peer purges bridges referencing that peer.
    mgr.add_bridge_rule(rule.clone(), &owner).unwrap();
    assert!(matches!(
        mgr.remove_peer("beta", "peer-d", &ai()),
        Err(CircleError::HumanActorRequired("remove_peer"))
    ));
    mgr.remove_peer("beta", "peer-d", &owner).unwrap();
    assert!(mgr.list_bridges().is_empty());

    // Cannot delete built-in personal circle; deleting alpha purges bridges and frees slot.
    assert!(matches!(
        mgr.delete_circle(PERSONAL_CIRCLE_ID, &owner),
        Err(CircleError::InvalidCircleId(..))
    ));
    assert!(matches!(
        mgr.delete_circle("alpha", &ai()),
        Err(CircleError::HumanActorRequired("delete_circle"))
    ));
    mgr.add_peer("beta", "peer-d", "dev-d", &owner).unwrap();
    mgr.add_bridge_rule(rule, &owner).unwrap();
    let deleted = mgr.delete_circle("alpha", &owner).unwrap();
    assert_eq!(deleted.circle_id, "alpha");
    assert!(mgr.get_circle("alpha").is_none());
    assert!(mgr.list_bridges().is_empty());
}
