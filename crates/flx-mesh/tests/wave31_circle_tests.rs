mod wave31_circle_sec;

use std::net::Ipv4Addr;

use flx_core::Actor;
use flx_mesh::{
    BridgeRule, CircleError, CircleManager, CrossCircleDenyReason, CrossCircleVerdict,
    IsolationPolicy, PERSONAL_CIRCLE_ID, VpnSharePolicy, VpnShareVerdict,
};

fn human() -> Actor {
    Actor::Human("alice".to_string())
}

fn ai() -> Actor {
    Actor::Ai("agent-1".to_string())
}

#[test]
fn personal_circle_exists_by_default_and_isolated_circles_have_unique_keys_subnets_dns() {
    let mut mgr = CircleManager::with_seed([7u8; 32]);
    let personal = mgr.get_circle(PERSONAL_CIRCLE_ID).expect("personal exists");
    assert!(personal.enabled);
    assert_eq!(personal.subnet_cidr, "100.64.1.0/24");
    assert_eq!(personal.dns_suffix, "personal.flx");
    assert_eq!(personal.isolation_policy, IsolationPolicy::HardIsolated);
    assert_eq!(personal.vpn_share_policy, VpnSharePolicy::Disabled);

    let c1 = mgr
        .create_circle("circle-one", "Circle One", &human())
        .expect("create circle-one");
    let c2 = mgr
        .create_circle("circle-two", "Circle Two", &human())
        .expect("create circle-two");

    assert_ne!(c1.root_key_id, c2.root_key_id);
    assert_ne!(c1.root_key_id, personal.root_key_id);
    assert_ne!(c1.pair_code_id, c2.pair_code_id);
    assert_ne!(c1.subnet_slot, c2.subnet_slot);
    assert_ne!(c1.subnet_slot, personal.subnet_slot);
    assert_ne!(c1.subnet_cidr, c2.subnet_cidr);
    assert_eq!(c1.dns_suffix, "circle-one.flx");
    assert_eq!(c2.dns_suffix, "circle-two.flx");
    assert_eq!(c1.vpn_share_policy, VpnSharePolicy::Disabled);
    assert_eq!(c2.vpn_share_policy, VpnSharePolicy::Disabled);

    // Cryptographic domain separation: frame MAC from circle-one never verifies in circle-two.
    let payload = b"mesh-datagram-001";
    let mac = mgr
        .authenticate_circle_frame("circle-one", payload)
        .expect("auth c1");
    assert!(mgr.verify_circle_frame("circle-one", payload, &mac));
    assert!(!mgr.verify_circle_frame("circle-two", payload, &mac));
    assert!(!mgr.verify_circle_frame(PERSONAL_CIRCLE_ID, payload, &mac));

    // Redacted view JSON never leaks raw key material field names.
    let serialized = serde_json::to_string(&c1).expect("serialize view");
    assert!(serialized.contains("root_key_id"));
    assert!(!serialized.contains("\"root_key\""));
}

#[test]
fn abc_and_def_circles_are_hard_isolated_with_zero_visibility_and_exact_bridge_only() {
    let mut mgr = CircleManager::with_seed([42u8; 32]);
    let owner = human();
    mgr.create_circle("alpha", "Alpha Circle", &owner).unwrap();
    mgr.create_circle("beta", "Beta Circle", &owner).unwrap();

    let a = mgr.add_peer("alpha", "peer-a", "dev-a", &owner).unwrap();
    let b = mgr.add_peer("alpha", "peer-b", "dev-b", &owner).unwrap();
    let _c = mgr.add_peer("alpha", "peer-c", "dev-c", &owner).unwrap();

    let d = mgr.add_peer("beta", "peer-d", "dev-d", &owner).unwrap();
    let e = mgr.add_peer("beta", "peer-e", "dev-e", &owner).unwrap();
    let _f = mgr.add_peer("beta", "peer-f", "dev-f", &owner).unwrap();

    // Multi-homed device online in both circles receives distinct IPs in distinct subnets.
    let multi_a = mgr
        .add_peer("alpha", "peer-multi", "laptop", &owner)
        .unwrap();
    let multi_b = mgr
        .add_peer("beta", "peer-multi", "laptop", &owner)
        .unwrap();
    assert_ne!(multi_a.virtual_ip, multi_b.virtual_ip);
    assert_ne!(
        multi_a.virtual_ip.octets()[2],
        multi_b.virtual_ip.octets()[2]
    );

    // 100% mutually invisible peer lists.
    let alpha_ids: Vec<_> = mgr
        .visible_peers_for("alpha")
        .into_iter()
        .map(|p| p.peer_id)
        .collect();
    let beta_ids: Vec<_> = mgr
        .visible_peers_for("beta")
        .into_iter()
        .map(|p| p.peer_id)
        .collect();
    assert!(alpha_ids.contains(&"peer-a".to_string()));
    assert!(!alpha_ids.contains(&"peer-d".to_string()));
    assert!(beta_ids.contains(&"peer-d".to_string()));
    assert!(!beta_ids.contains(&"peer-a".to_string()));

    // Same-circle packet & DNS succeed.
    assert!(
        mgr.evaluate_packet("alpha", "peer-a", b.virtual_ip, 22)
            .is_allowed()
    );
    assert!(
        mgr.evaluate_dns_query("alpha", "peer-a", "dev-b.alpha.flx")
            .is_allowed()
    );
    assert!(
        mgr.evaluate_packet("beta", "peer-d", e.virtual_ip, 443)
            .is_allowed()
    );

    // Cross-circle packets and DNS from alpha -> beta (and reverse) are strictly DENIED.
    for (src_peer, dst_ip, dst_fqdn) in [
        ("peer-a", d.virtual_ip, "dev-d.beta.flx"),
        ("peer-b", e.virtual_ip, "dev-e.beta.flx"),
        ("peer-multi", d.virtual_ip, "dev-d.beta.flx"),
    ] {
        assert_eq!(
            mgr.evaluate_packet("alpha", src_peer, dst_ip, 8443),
            CrossCircleVerdict::Deny {
                reason: CrossCircleDenyReason::HardIsolated,
                src_circle: "alpha".to_string(),
                dst_circle: Some("beta".to_string()),
            }
        );
        assert_eq!(
            mgr.evaluate_dns_query("alpha", src_peer, dst_fqdn),
            CrossCircleVerdict::Deny {
                reason: CrossCircleDenyReason::CrossCircleDnsDenied,
                src_circle: "alpha".to_string(),
                dst_circle: Some("beta".to_string()),
            }
        );
    }

    // Approve ONE narrow bridge: (alpha, peer-a) -> (beta, peer-d, port 8443).
    mgr.add_bridge_rule(
        BridgeRule {
            src_circle: "alpha".to_string(),
            src_peer: "peer-a".to_string(),
            dst_circle: "beta".to_string(),
            dst_peer: "peer-d".to_string(),
            dst_port: 8443,
        },
        &owner,
    )
    .unwrap();

    // Exact bridged target+port succeeds (and DNS for that exact bridged peer succeeds).
    assert_eq!(
        mgr.evaluate_packet("alpha", "peer-a", d.virtual_ip, 8443),
        CrossCircleVerdict::AllowByBridge {
            src_circle: "alpha".to_string(),
            dst_circle: "beta".to_string(),
            dst_peer: "peer-d".to_string(),
            dst_port: Some(8443),
            resolved_ip: Some(d.virtual_ip),
        }
    );
    assert!(
        mgr.evaluate_dns_query("alpha", "peer-a", "dev-d.beta.flx")
            .is_allowed()
    );

    // Wrong port on peer-d is STILL denied.
    assert!(
        !mgr.evaluate_packet("alpha", "peer-a", d.virtual_ip, 22)
            .is_allowed()
    );
    // Wrong dst_peer (peer-e) on port 8443 is STILL denied (both packet & DNS).
    assert!(
        !mgr.evaluate_packet("alpha", "peer-a", e.virtual_ip, 8443)
            .is_allowed()
    );
    assert!(
        !mgr.evaluate_dns_query("alpha", "peer-a", "dev-e.beta.flx")
            .is_allowed()
    );
    // Wrong src_peer (peer-b) to peer-d:8443 is STILL denied.
    assert!(
        !mgr.evaluate_packet("alpha", "peer-b", d.virtual_ip, 8443)
            .is_allowed()
    );
    // Reverse direction (beta, peer-d -> alpha, peer-a:8443) is STILL denied.
    assert!(
        !mgr.evaluate_packet("beta", "peer-d", a.virtual_ip, 8443)
            .is_allowed()
    );
    // Unallocated CGNAT address is strictly denied.
    assert!(
        !mgr.evaluate_packet("alpha", "peer-a", Ipv4Addr::new(100, 99, 12, 34), 443)
            .is_allowed()
    );
}

#[test]
fn vpn_share_policy_and_independent_toggle_and_human_only_owner_actor() {
    let mut mgr = CircleManager::with_seed([9u8; 32]);
    let owner = human();
    mgr.create_circle("family", "Family", &owner).unwrap();
    mgr.create_circle("work", "Work", &owner).unwrap();
    let fam_peer = mgr.add_peer("family", "peer-mom", "ipad", &owner).unwrap();
    let work_peer = mgr
        .add_peer("work", "peer-colleague", "mbp", &owner)
        .unwrap();

    // Default Disabled rejects VPN borrowing with zero secret exposure.
    assert_eq!(
        mgr.evaluate_vpn_share_egress("family", &fam_peer.peer_id),
        VpnShareVerdict::Denied {
            circle_id: "family".to_string(),
            reason: "vpn_share_disabled",
            exposes_subscription_secrets: false,
        }
    );

    // ExitOnly allows borrowing target group with ZERO subscription URL/secret exposure.
    mgr.set_vpn_share_policy(
        "family",
        VpnSharePolicy::ExitOnly {
            target_group_id: "ai-line".to_string(),
        },
        &owner,
    )
    .unwrap();
    assert_eq!(
        mgr.evaluate_vpn_share_egress("family", &fam_peer.peer_id),
        VpnShareVerdict::Allowed {
            circle_id: "family".to_string(),
            target_group_id: "ai-line".to_string(),
            mode: "exit_only",
            exposes_subscription_secrets: false,
        }
    );
    // Work circle remains Disabled and unaffected.
    assert!(
        !mgr.evaluate_vpn_share_egress("work", &work_peer.peer_id)
            .is_allowed()
    );

    // Toggling family off disables family immediately without touching work or personal.
    mgr.toggle_circle("family", false, &owner).unwrap();
    assert!(
        !mgr.evaluate_vpn_share_egress("family", &fam_peer.peer_id)
            .is_allowed()
    );
    assert!(mgr.visible_peers_for("family").is_empty());
    assert!(mgr.get_circle("work").unwrap().enabled);
    assert_eq!(mgr.visible_peers_for("work").len(), 1);
    assert!(mgr.get_circle(PERSONAL_CIRCLE_ID).unwrap().enabled);

    // Re-enabling family restores VPN share and peer visibility immediately.
    mgr.toggle_circle("family", true, &owner).unwrap();
    assert!(
        mgr.evaluate_vpn_share_egress("family", &fam_peer.peer_id)
            .is_allowed()
    );
    assert_eq!(mgr.visible_peers_for("family").len(), 1);

    // AI actor is strictly rejected from bypassing owner_actor on all circle mutations.
    assert!(matches!(
        mgr.create_circle("rogue", "Rogue", &ai()),
        Err(CircleError::HumanActorRequired("create_circle"))
    ));
    assert!(matches!(
        mgr.toggle_circle("family", false, &ai()),
        Err(CircleError::HumanActorRequired("toggle_circle"))
    ));
    assert!(matches!(
        mgr.set_vpn_share_policy(
            "work",
            VpnSharePolicy::FullSubSync {
                target_group_id: "ai-line".to_string()
            },
            &ai()
        ),
        Err(CircleError::HumanActorRequired("set_vpn_share_policy"))
    ));
    assert!(matches!(
        mgr.add_bridge_rule(
            BridgeRule {
                src_circle: "family".to_string(),
                src_peer: "peer-mom".to_string(),
                dst_circle: "work".to_string(),
                dst_peer: "peer-colleague".to_string(),
                dst_port: 443,
            },
            &ai()
        ),
        Err(CircleError::HumanActorRequired("add_bridge_rule"))
    ));
}
