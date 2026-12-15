use flx_core::routing::{RuleExpr, UntrustedConditionDto, UserRuleCondition};
use flx_i18n::ResponseCode;

#[test]
fn rsi19_rule_expr_roundtrip_and_out_of_order_fields() {
    let cases = vec![
        RuleExpr::DomainExact("example.com".into()),
        RuleExpr::DomainSuffix("google.com".into()),
        RuleExpr::DomainKeyword("openai".into()),
        RuleExpr::IpCidr("10.0.0.0/8".into()),
        RuleExpr::ServicePack("gemini".into()),
        RuleExpr::AppProcess {
            name_or_bundle: "Cursor".into(),
            include_children: false,
        },
        RuleExpr::ApiEndpoint {
            host: "api.openai.com".into(),
            port: Some(443),
            path_prefix: Some("/v1".into()),
        },
        RuleExpr::ProcessAndTarget {
            process: "Cursor".into(),
            target_host: "github.com".into(),
        },
        RuleExpr::And(vec![
            RuleExpr::DomainSuffix("example.org".into()),
            RuleExpr::Not(Box::new(RuleExpr::IpCidr("192.168.0.0/16".into()))),
        ]),
        RuleExpr::Or(vec![RuleExpr::ServicePack("github".into())]),
    ];

    for expr in cases {
        let json = serde_json::to_string(&expr).unwrap();
        let decoded: RuleExpr = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, expr);
    }

    // Out-of-order `"value"` before `"type"` must still decode identically
    let reordered = r#"{"value":[{"value":"a.example","type":"domain_suffix"},{"value":{"host":"api.example.com","port":8443,"path_prefix":"/v1"},"type":"api_endpoint"}],"type":"and"}"#;
    let parsed: RuleExpr = serde_json::from_str(reordered).unwrap();
    assert_eq!(
        parsed,
        RuleExpr::And(vec![
            RuleExpr::DomainSuffix("a.example".into()),
            RuleExpr::ApiEndpoint {
                host: "api.example.com".into(),
                port: Some(8443),
                path_prefix: Some("/v1".into()),
            }
        ])
    );
}

#[test]
fn rsi19_rule_expr_rejects_duplicate_keys_recursively() {
    let duplicate_payloads = [
        r#"{"type":"domain_exact","type":"domain_suffix","value":"a.com"}"#,
        r#"{"type":"domain_exact","value":"a.com","value":"b.com"}"#,
        r#"{"value":"a.com","value":"b.com","type":"domain_exact"}"#,
        r#"{"type":"api_endpoint","value":{"host":"a.com","host":"b.com"}}"#,
        r#"{"value":{"host":"a.com","host":"b.com"},"type":"api_endpoint"}"#,
        r#"{"type":"and","value":[{"type":"domain_exact","value":"a.com","value":"b.com"}]}"#,
        r#"{"value":[{"type":"domain_exact","value":"a.com","value":"b.com"}],"type":"and"}"#,
        r#"{"type":"domain_exact","value":"a.com","extra":{"k":1,"k":2}}"#,
    ];

    for raw in duplicate_payloads {
        let res = serde_json::from_str::<RuleExpr>(raw);
        assert!(
            res.is_err(),
            "RSI #19 violation: duplicate key payload must be rejected: {raw}"
        );
    }
}

#[test]
fn rsi19_user_rule_condition_roundtrip_and_duplicate_key_rejection() {
    let cases = vec![
        UserRuleCondition::ServicePack {
            id: "gemini".into(),
        },
        UserRuleCondition::AppProcess {
            name_or_bundle: "Cursor".into(),
            include_children: true,
        },
        UserRuleCondition::DomainSuffix {
            domain: "github.com".into(),
        },
        UserRuleCondition::IpCidr {
            cidr: "10.0.0.0/8".into(),
        },
        UserRuleCondition::ApiEndpoint {
            host: "api.openai.com".into(),
            port: Some(443),
            path_prefix: Some("/v1".into()),
        },
        UserRuleCondition::ProcessAndTarget {
            process: "Cursor".into(),
            target_host: "github.com".into(),
        },
    ];
    for cond in cases {
        let json = serde_json::to_string(&cond).unwrap();
        let decoded: UserRuleCondition = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, cond);
    }

    let dup_cases = [
        r#"{"type":"domain_suffix","type":"ip_cidr","domain":"a.com"}"#,
        r#"{"type":"domain_suffix","domain":"a.com","domain":"b.com"}"#,
        r#"{"type":"api_endpoint","host":"a.com","port":443,"port":8443}"#,
        r#"{"type":"domain_suffix","domain":"a.com","extra":{"dup":1,"dup":2}}"#,
    ];
    for raw in dup_cases {
        let res = serde_json::from_str::<UserRuleCondition>(raw);
        assert!(
            res.is_err(),
            "RSI #19 violation: UserRuleCondition duplicate key must be rejected: {raw}"
        );
    }
}

#[test]
fn rsi19_untrusted_condition_dto_rejects_dual_alias_keys() {
    let dual_alias_cases = [
        r#"{"type":"service_pack","id":"gemini","value":"github"}"#,
        r#"{"type":"app_process","name_or_bundle":"Cursor","value":"Safari"}"#,
        r#"{"type":"domain_suffix","domain":"a.com","value":"b.com"}"#,
        r#"{"type":"ip_cidr","cidr":"10.0.0.0/8","value":"192.168.0.0/16"}"#,
        r#"{"type":"api_endpoint","host":"a.com","domain":"b.com"}"#,
        r#"{"type":"api_endpoint","host":"a.com","path_prefix":"/v1","path":"/v2"}"#,
        r#"{"type":"process_and_target","process":"Cursor","name_or_bundle":"Safari","target_host":"a.com"}"#,
        r#"{"type":"process_and_target","process":"Cursor","target_host":"a.com","host":"b.com"}"#,
    ];

    for raw in dual_alias_cases {
        let dto: UntrustedConditionDto = serde_json::from_str(raw).unwrap();
        let err = dto
            .into_validated()
            .expect_err("RSI #19 violation: dual alias keys must be rejected");
        assert_eq!(err.code, ResponseCode::InvalidArgument);
    }
}
