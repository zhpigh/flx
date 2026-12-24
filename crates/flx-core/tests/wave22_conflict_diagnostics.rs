//! Wave 22 Zero-Mock Deterministic Suite for `RuleAndSubDiagnostics`:
//! - Rule conflicts: shadowed rules (domain/wildcard, endpoint, process, CIDR, service pack),
//!   duplicate rules, dangling targets (missing node / empty region), degraded targets (placeholder / quarantined / failed)
//! - Subscription conflicts: duplicate URLs (with strict zero-token-leakage assertion),
//!   zero valid nodes (empty / placeholder-only / all-quarantined), cross-subscription duplicate node names
//! - Clean configuration zero false positives

use std::collections::HashSet;
use std::time::Instant;

use flx_core::{
    AdaptiveNodeScorer, ConflictSeverity, OutboundNode, OutboundProtocol, RuleAndSubDiagnostics,
    RuleConflictKind, SubscriptionConflictKind, SubscriptionMeta, UserRouteRule, UserRuleCondition,
};

fn node(name: &str, group: &str) -> OutboundNode {
    OutboundNode {
        name: name.to_string(),
        protocol: OutboundProtocol::Vless,
        server: "203.0.113.10".to_string(),
        port: 443,
        credential_ref: None,
        group: Some(group.to_string()),
        last_rtt_ms: Some(35),
        transport_options: Default::default(),
    }
}

fn rule(id: &str, enabled: bool, condition: UserRuleCondition, outbound: &str) -> UserRouteRule {
    UserRouteRule {
        id: id.to_string(),
        enabled,
        condition,
        outbound: outbound.to_string(),
        note: None,
    }
}

#[test]
fn clean_configuration_produces_zero_false_positives() {
    let t0 = Instant::now();
    let scorer = AdaptiveNodeScorer::new();
    scorer.record_success_at("US-Edge-01", 30, t0);
    scorer.record_success_at("JP-Tokyo-01", 40, t0);

    let nodes = vec![node("US-Edge-01", "sub-us"), node("JP-Tokyo-01", "sub-jp")];
    let subs = vec![
        SubscriptionMeta::new(
            "sub-us",
            "https://us.example.test/feed?k=secret1",
            1,
            None,
            100,
            3600,
        )
        .unwrap(),
        SubscriptionMeta::new(
            "sub-jp",
            "https://jp.example.test/feed?k=secret2",
            1,
            None,
            100,
            3600,
        )
        .unwrap(),
    ];
    // Specific rule BEFORE broad rule -> zero shadowing!
    let rules = vec![
        rule(
            "r-api-specific",
            true,
            UserRuleCondition::ApiEndpoint {
                host: "api.example.com".into(),
                port: Some(443),
                path_prefix: Some("/v1".into()),
            },
            "US-Edge-01",
        ),
        rule(
            "r-domain-broad",
            true,
            UserRuleCondition::DomainSuffix {
                domain: "example.com".into(),
            },
            "auto:JP",
        ),
        rule(
            "r-proc-narrow",
            true,
            UserRuleCondition::ProcessAndTarget {
                process: "curl".into(),
                target_host: "other.dev".into(),
            },
            "auto:fastest",
        ),
        rule(
            "r-proc-broad",
            true,
            UserRuleCondition::AppProcess {
                name_or_bundle: "curl".into(),
                include_children: true,
            },
            "direct",
        ),
        // Disabled broken rule must NOT trigger false alarms
        rule(
            "r-disabled-dangling",
            false,
            UserRuleCondition::DomainSuffix {
                domain: "example.com".into(),
            },
            "NonExistent-Node",
        ),
    ];

    let report = RuleAndSubDiagnostics::analyze_at(
        &rules,
        &nodes,
        &subs,
        &HashSet::new(),
        Some(&scorer),
        t0,
    );
    assert!(
        report.summary.clean,
        "expected clean report, got {report:?}"
    );
    assert_eq!(report.summary.total_conflicts, 0);
    assert_eq!(report.summary.error_count, 0);
    assert_eq!(report.summary.warning_count, 0);
    assert!(report.rule_conflicts.is_empty());
    assert!(report.subscription_conflicts.is_empty());
}

#[test]
fn detects_shadowed_duplicate_dangling_and_degraded_rule_conflicts() {
    let t0 = Instant::now();
    let scorer = AdaptiveNodeScorer::new();
    scorer.record_success_at("US-Good", 25, t0);
    for _ in 0..3 {
        scorer.record_failure_at("US-Quarantined", t0);
    }

    let nodes = vec![
        node("US-Good", "sub-a"),
        node("US-Quarantined", "sub-a"),
        node("Traffic Reset: 5 Days Left", "sub-a"),
    ];

    let rules = vec![
        // High-priority broad domain rule
        rule(
            "r-broad-domain",
            true,
            UserRuleCondition::DomainSuffix {
                domain: "google.com".into(),
            },
            "US-Good",
        ),
        // Shadowed by r-broad-domain
        rule(
            "r-shadowed-sub",
            true,
            UserRuleCondition::DomainSuffix {
                domain: "api.google.com".into(),
            },
            "direct",
        ),
        // Duplicate of r-broad-domain
        rule(
            "r-dup-domain",
            true,
            UserRuleCondition::DomainSuffix {
                domain: "GOOGLE.COM".into(),
            },
            "reject",
        ),
        // High-priority AppProcess shadows ProcessAndTarget
        rule(
            "r-app-all",
            true,
            UserRuleCondition::AppProcess {
                name_or_bundle: "Safari".into(),
                include_children: true,
            },
            "US-Good",
        ),
        rule(
            "r-app-narrow",
            true,
            UserRuleCondition::ProcessAndTarget {
                process: "safari".into(),
                target_host: "news.ycombinator.com".into(),
            },
            "direct",
        ),
        // Broad CIDR shadows narrow CIDR
        rule(
            "r-cidr-broad",
            true,
            UserRuleCondition::IpCidr {
                cidr: "10.0.0.0/8".into(),
            },
            "direct",
        ),
        rule(
            "r-cidr-narrow",
            true,
            UserRuleCondition::IpCidr {
                cidr: "10.20.0.0/16".into(),
            },
            "US-Good",
        ),
        // ServicePack shadows domain covered by openai pack
        rule(
            "r-pack-openai",
            true,
            UserRuleCondition::ServicePack {
                id: "openai".into(),
            },
            "US-Good",
        ),
        rule(
            "r-openai-shadowed",
            true,
            UserRuleCondition::DomainSuffix {
                domain: "api.openai.com".into(),
            },
            "direct",
        ),
        // Dangling exact node
        rule(
            "r-dangling-node",
            true,
            UserRuleCondition::DomainSuffix {
                domain: "dangling.test".into(),
            },
            "Ghost-Node-99",
        ),
        // Dangling region (no JP nodes exist)
        rule(
            "r-dangling-region",
            true,
            UserRuleCondition::DomainSuffix {
                domain: "jp-only.test".into(),
            },
            "auto:JP",
        ),
        // Degraded target: placeholder node
        rule(
            "r-placeholder-target",
            true,
            UserRuleCondition::DomainSuffix {
                domain: "banner.test".into(),
            },
            "Traffic Reset: 5 Days Left",
        ),
        // Degraded target: quarantined node
        rule(
            "r-quarantined-target",
            true,
            UserRuleCondition::DomainSuffix {
                domain: "quarantined.test".into(),
            },
            "US-Quarantined",
        ),
    ];

    let report =
        RuleAndSubDiagnostics::analyze_at(&rules, &nodes, &[], &HashSet::new(), Some(&scorer), t0);
    assert!(!report.summary.clean);

    let has = |id: &str, kind: RuleConflictKind| {
        report
            .rule_conflicts
            .iter()
            .any(|c| c.rule_id == id && c.kind == kind && !c.suggestion.is_empty())
    };
    assert!(has("r-shadowed-sub", RuleConflictKind::ShadowedRule));
    assert!(has("r-dup-domain", RuleConflictKind::DuplicateRule));
    assert!(has("r-app-narrow", RuleConflictKind::ShadowedRule));
    assert!(has("r-cidr-narrow", RuleConflictKind::ShadowedRule));
    assert!(has("r-openai-shadowed", RuleConflictKind::ShadowedRule));
    assert!(has("r-dangling-node", RuleConflictKind::DanglingTarget));
    assert!(has("r-dangling-region", RuleConflictKind::DanglingTarget));
    assert!(has(
        "r-placeholder-target",
        RuleConflictKind::DegradedTarget
    ));
    assert!(has(
        "r-quarantined-target",
        RuleConflictKind::DegradedTarget
    ));
}

#[test]
fn detects_subscription_conflicts_and_never_leaks_url_tokens() {
    let t0 = Instant::now();
    let scorer = AdaptiveNodeScorer::new();
    scorer.record_success_at("HK-Shared-01", 20, t0);
    for _ in 0..3 {
        scorer.record_failure_at("SG-Dead-01", t0);
    }

    let secret_token = "SUPER_SECRET_SUB_TOKEN_987654321";
    let feed_url = format!("https://provider.example.test/api/v1/sub?token={secret_token}");

    let subs = vec![
        SubscriptionMeta::new("sub-primary", &feed_url, 1, None, 100, 3600).unwrap(),
        SubscriptionMeta::new("sub-copy", &feed_url, 1, None, 100, 3600).unwrap(),
        SubscriptionMeta::new(
            "sub-banners-only",
            "https://banners.example.test/sub?token=BANNER_SECRET",
            1,
            None,
            100,
            3600,
        )
        .unwrap(),
        SubscriptionMeta::new(
            "sub-all-dead",
            "https://dead.example.test/sub?token=DEAD_SECRET",
            1,
            None,
            100,
            3600,
        )
        .unwrap(),
    ];

    let nodes = vec![
        node("HK-Shared-01", "sub-primary"),
        node("HK-Shared-01", "sub-copy"),
        node("Traffic Reset: 12 Days Left", "sub-banners-only"),
        node("SG-Dead-01", "sub-all-dead"),
    ];

    let report =
        RuleAndSubDiagnostics::analyze_at(&[], &nodes, &subs, &HashSet::new(), Some(&scorer), t0);
    assert!(!report.summary.clean);

    // 1. Duplicate subscription URL detected across sub-primary & sub-copy
    let dup_url = report
        .subscription_conflicts
        .iter()
        .find(|c| c.kind == SubscriptionConflictKind::DuplicateSubscriptionUrl)
        .expect("must detect duplicate subscription URL");
    assert_eq!(dup_url.groups, vec!["sub-copy", "sub-primary"]);
    assert_eq!(dup_url.subject, "provider.example.test");

    // 2. Placeholder-only subscription detected as ZeroValidNodes (Error)
    let banner_zero = report
        .subscription_conflicts
        .iter()
        .find(|c| {
            c.kind == SubscriptionConflictKind::ZeroValidNodes && c.subject == "sub-banners-only"
        })
        .expect("must detect placeholder-only subscription");
    assert_eq!(banner_zero.severity, ConflictSeverity::Error);

    // 3. All-quarantined subscription detected as ZeroValidNodes (Warning)
    let dead_zero = report
        .subscription_conflicts
        .iter()
        .find(|c| c.kind == SubscriptionConflictKind::ZeroValidNodes && c.subject == "sub-all-dead")
        .expect("must detect all-quarantined subscription");
    assert_eq!(dead_zero.severity, ConflictSeverity::Warning);

    // 4. Cross-subscription duplicate node name detected
    let dup_node = report
        .subscription_conflicts
        .iter()
        .find(|c| c.kind == SubscriptionConflictKind::CrossSubscriptionDuplicateNodeName)
        .expect("must detect cross-subscription duplicate node name");
    assert_eq!(dup_node.subject, "HK-Shared-01");
    assert_eq!(dup_node.groups, vec!["sub-copy", "sub-primary"]);

    // 5. ZERO TOKEN LEAKAGE redline across the entire serialized JSON report!
    let json_text = serde_json::to_string(&report).unwrap();
    assert!(!json_text.contains(secret_token));
    assert!(!json_text.contains("BANNER_SECRET"));
    assert!(!json_text.contains("DEAD_SECRET"));
    assert!(!json_text.contains("token="));
}
