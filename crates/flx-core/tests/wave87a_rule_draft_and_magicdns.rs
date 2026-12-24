//! Wave 87A unit/integration tests for zero-regex `RuleDraftPreview` and `.flx` MagicDNS guards.

use flx_core::{
    DnsUpstreamRoute, RoutingMode, RuleDraftInput, UnifiedDnsEngine, UntrustedConditionDto,
    UserRuleCondition, build_rule_draft_preview, is_magic_flx_domain,
};

fn draft(p: &str) -> flx_core::RuleDraftPreview {
    build_rule_draft_preview(RuleDraftInput {
        prompt: Some(p.into()),
        condition: None,
        outbound: None,
        note: None,
        include_child_processes: None,
        executable_name: None,
    })
    .unwrap()
}

#[test]
fn parses_5d_cn_en_prompts_structured_drafts_and_anti_self_lockout() {
    let jp = draft("claude.ai 走 exit-jp");
    assert!(jp.valid && !jp.anti_self_lockout_conflict && jp.outbound == "exit-jp");
    assert_eq!(
        jp.condition,
        UserRuleCondition::DomainSuffix {
            domain: "claude.ai".into()
        }
    );

    let url = draft(
        "route https://alice:SECRET1@api.example.test:8443/v1/chat?token=SECRET2#f via exit-us",
    );
    assert!(url.valid && url.outbound == "exit-us");
    let raw = serde_json::to_string(&url).unwrap();
    assert!(!raw.contains("SECRET1") && !raw.contains("SECRET2"));
    assert_eq!(
        url.condition,
        UserRuleCondition::ApiEndpoint {
            host: "api.example.test".into(),
            port: Some(8443),
            path_prefix: Some("/v1/chat".into()),
        }
    );

    let app = draft("Cursor 应用 走 exit-jp");
    assert!(
        app.valid
            && app.include_child_processes == Some(true)
            && app.executable_name.as_deref() == Some("Cursor")
    );

    let pt = draft("curl -> api.github.com 走 exit-us");
    assert_eq!(
        pt.condition,
        UserRuleCondition::ProcessAndTarget {
            process: "curl".into(),
            target_host: "api.github.com".into(),
        }
    );

    let cidr = draft("10.20.0.0/16 直连");
    assert_eq!(
        cidr.condition,
        UserRuleCondition::IpCidr {
            cidr: "10.20.0.0/16".into()
        }
    );
    assert_eq!(cidr.outbound, "direct");

    let pinned = draft("屏蔽 api.openai.com");
    assert!(!pinned.valid && pinned.anti_self_lockout_conflict && pinned.outbound == "reject");

    // Structured draft validation.
    let structured = build_rule_draft_preview(RuleDraftInput {
        prompt: None,
        condition: Some(
            UntrustedConditionDto::from_json_value(&serde_json::json!({
                "type": "domain_suffix",
                "domain": "example.org"
            }))
            .unwrap(),
        ),
        outbound: Some("exit-jp".into()),
        note: Some("structured".into()),
        include_child_processes: None,
        executable_name: None,
    })
    .unwrap();
    assert!(structured.valid && structured.input_mode == "structured");
}

#[test]
fn magic_flx_domain_never_allocates_fake_ip_or_leaks_to_overseas_dns() {
    assert!(is_magic_flx_domain("mac.personal.flx"));
    assert!(is_magic_flx_domain("db.work.flx"));
    assert!(!is_magic_flx_domain("example.com"));

    let dns = UnifiedDnsEngine::default();
    let before = dns.stats().fake_ip_entries;
    for mode in [RoutingMode::Rule, RoutingMode::Global, RoutingMode::Direct] {
        assert_eq!(
            dns.classify_domain_for_mode("db.work.flx", mode),
            (DnsUpstreamRoute::LocalPrivate, None)
        );
        assert!(dns.resolve_for_mode("db.work.flx", mode).is_err());
    }
    assert!(dns.allocate_fake_ip("db.work.flx").is_err());
    assert_eq!(dns.stats().fake_ip_entries, before);
}
