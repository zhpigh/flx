use std::net::IpAddr;
use std::time::Duration;

use flx_core::{
    Actor, ClientPlane, ControlPlane, EffectiveTheme, MAX_UNTRUSTED_TTL_SECS, PlaneContext,
    Profile, QosClass, RouteQuery, RoutingMode, RuleExpr, SandboxEngine, ScriptBudget,
    ScriptContext, ScriptDecision, ScriptError, ThemeMode, ThemePreference, TrustLevel,
};
use flx_i18n::ResponseCode;

#[test]
fn six_tier_theme_preferences_and_system_persistence() {
    assert_eq!(ThemePreference::ALL.len(), 6);
    for (raw, expected, eff) in [
        ("system", ThemeMode::System, EffectiveTheme::Dark),
        ("light", ThemeMode::Light, EffectiveTheme::Light),
        ("dark", ThemeMode::Dark, EffectiveTheme::Dark),
        ("midnight", ThemeMode::Midnight, EffectiveTheme::Midnight),
        (
            "warm-paper",
            ThemeMode::WarmPaper,
            EffectiveTheme::WarmPaper,
        ),
        (
            "high-contrast",
            ThemeMode::HighContrast,
            EffectiveTheme::HighContrast,
        ),
    ] {
        let parsed = ThemePreference::parse(raw).unwrap();
        assert_eq!(parsed, expected);
        assert_eq!(parsed.as_str(), raw);
        assert_eq!(parsed.resolve_effective(EffectiveTheme::Dark), eff);
    }

    // System MUST NEVER be overwritten when deriving runtime appearance
    let mut profile = Profile::default();
    assert_eq!(profile.theme, ThemeMode::System);
    assert_eq!(
        profile.theme.resolve_effective(EffectiveTheme::Dark),
        EffectiveTheme::Dark
    );
    assert_eq!(profile.theme, ThemeMode::System);

    profile.set_theme(ThemeMode::WarmPaper);
    let json = serde_json::to_string(&profile).unwrap();
    assert!(json.contains("\"warm-paper\""));
    let roundtrip: Profile = serde_json::from_str(&json).unwrap();
    assert_eq!(roundtrip.theme, ThemeMode::WarmPaper);
}

#[test]
fn five_plane_backwards_compat_serde_and_route_query() {
    // Legacy RouteQuery JSON without client_plane / qos_class / trust MUST deserialize cleanly
    let legacy: RouteQuery =
        serde_json::from_str(r#"{"domain":"api.github.com","ip":null}"#).unwrap();
    assert_eq!(legacy.domain.as_deref(), Some("api.github.com"));
    assert_eq!(legacy.client_plane, None);
    assert_eq!(legacy.qos_class, None);
    assert_eq!(legacy.trust, None);

    let rich = RouteQuery {
        domain: Some("rtc.ori.internal".to_string()),
        ip: Some("100.64.0.10".parse::<IpAddr>().unwrap()),
        client_plane: Some(ClientPlane::Ori),
        qos_class: Some(QosClass::RealtimeAv),
        trust: Some(TrustLevel::TrustedUser),
        ..RouteQuery::default()
    };
    let s = serde_json::to_string(&rich).unwrap();
    let parsed: RouteQuery = serde_json::from_str(&s).unwrap();
    assert_eq!(parsed, rich);
}

#[tokio::test]
async fn untrusted_external_taint_guard_enforces_isolation_and_short_ttl() {
    let cp = ControlPlane::new(Profile::default(), Duration::from_secs(5));
    let untrusted_ctx = PlaneContext::new(
        ClientPlane::Emo,
        Some(QosClass::Signaling),
        TrustLevel::UntrustedExternal,
    );
    let claimed_human = Actor::Human("spoofed".to_string());

    // 1. Permanent preferences mutation forbidden
    let pref_err = cp
        .set_preferences_with_context(
            &claimed_human,
            Some("midnight"),
            None,
            "untrusted theme tamper",
            &untrusted_ctx,
        )
        .await
        .unwrap_err();
    assert_eq!(pref_err.code, ResponseCode::Unauthorized);

    // 2. Kill Switch disarm forbidden
    let ks_err = cp
        .set_kill_switch_with_context(
            &claimed_human,
            Some(false),
            None,
            "untrusted killswitch off",
            &untrusted_ctx,
        )
        .await
        .unwrap_err();
    assert_eq!(ks_err.code, ResponseCode::Unauthorized);
    assert!(cp.status().await.kill_switch);

    // 3. Human preemption forbidden
    let preempt_err = cp
        .human_preempt_with_context("spoofed", "untrusted preempt", &untrusted_ctx)
        .await
        .unwrap_err();
    assert_eq!(preempt_err.code, ResponseCode::Unauthorized);

    // 4. High-impact mode switch forbidden
    let mode_err = cp
        .propose_mode_switch_with_context(
            &claimed_human,
            RoutingMode::Direct,
            "untrusted mode switch",
            &untrusted_ctx,
        )
        .await
        .unwrap_err();
    assert_eq!(mode_err.code, ResponseCode::Unauthorized);
    assert_eq!(cp.status().await.mode, RoutingMode::Rule);

    // 5. Ephemeral lease / isolated proxy > 300s TTL forbidden
    let long_lease_err = cp
        .add_temp_rule_with_context(
            &claimed_human,
            RuleExpr::DomainSuffix("example.com".into()),
            "direct".into(),
            Duration::from_secs(MAX_UNTRUSTED_TTL_SECS + 1),
            "too long",
            &untrusted_ctx,
        )
        .await
        .unwrap_err();
    assert_eq!(long_lease_err.code, ResponseCode::Unauthorized);

    let long_proxy_err = cp
        .create_isolated_proxy_with_context(
            &claimed_human,
            "direct",
            Duration::from_secs(MAX_UNTRUSTED_TTL_SECS + 60),
            "too long proxy",
            &untrusted_ctx,
        )
        .await
        .unwrap_err();
    assert_eq!(long_proxy_err.code, ResponseCode::Unauthorized);

    // 6. Anti-Self-Lockout pin STILL enforced on UntrustedExternal even if actor claimed Human!
    let pin_err = cp
        .add_temp_rule_with_context(
            &claimed_human,
            RuleExpr::DomainExact("api.openai.com".into()),
            "reject".into(),
            Duration::from_secs(60),
            "pin attack",
            &untrusted_ctx,
        )
        .await
        .unwrap_err();
    assert_eq!(pin_err.code, ResponseCode::PinnedByAntiSelfLockout);

    // 7. Short-TTL (<= 300s) isolated proxy & safe lease ARE allowed with plane metadata stamped
    let (_v1, lease) = cp
        .add_temp_rule_with_context(
            &claimed_human,
            RuleExpr::DomainSuffix("sandbox.example".into()),
            "direct".into(),
            Duration::from_secs(120),
            "bounded untrusted rule",
            &untrusted_ctx,
        )
        .await
        .unwrap();
    assert_eq!(lease.client_plane, ClientPlane::Emo);
    assert_eq!(lease.qos_class, Some(QosClass::Signaling));
    assert_eq!(lease.trust, TrustLevel::UntrustedExternal);
    assert!(lease.actor_id.starts_with("ai:untrusted:"));

    let (_v2, proxy) = cp
        .create_isolated_proxy_with_context(
            &claimed_human,
            "direct",
            Duration::from_secs(60),
            "bounded untrusted probe",
            &untrusted_ctx,
        )
        .await
        .unwrap();
    assert_eq!(proxy.client_plane, ClientPlane::Emo);
    assert_eq!(proxy.qos_class, Some(QosClass::Signaling));
    assert_eq!(proxy.trust, TrustLevel::UntrustedExternal);

    let audit = cp.audit_log().await;
    assert!(
        audit
            .iter()
            .any(|e| e.stage == "taint_guard_reject" && e.trust == TrustLevel::UntrustedExternal)
    );
    let _ = cp.shutdown_isolated_proxies().await;
}

#[test]
fn sandbox_script_engine_routing_and_negative_controls() {
    let engine = SandboxEngine::new(ScriptBudget::default());
    let src = r#"
        // Route realtime AV directly during office hours, tailnet direct, ads rejected
        if (domain_suffix("ads.example")) {
            return "reject";
        } else if (qos("realtime_av") && scene("office") && hour_in(9, 18)) {
            return "direct";
        } else if (cidr("100.64.0.0/10")) {
            return "node:mesh-peer";
        } else if (plane("ori") && hour_in(22, 6)) {
            return "proxy";
        }
        return "direct";
    "#;
    let compiled = engine.compile(src).unwrap();

    let d1 = engine
        .eval(
            &compiled,
            &ScriptContext {
                domain: Some("track.ads.example".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(d1, Some(ScriptDecision::Reject));

    let d2 = engine
        .eval(
            &compiled,
            &ScriptContext {
                domain: Some("meet.example.com".into()),
                qos: Some(QosClass::RealtimeAv),
                scene: Some("office".into()),
                hour_utc: 14,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(d2, Some(ScriptDecision::Direct));

    let d3 = engine
        .eval(
            &compiled,
            &ScriptContext {
                ip: Some("100.64.12.34".parse().unwrap()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(d3, Some(ScriptDecision::Node("mesh-peer".into())));

    let d4 = engine
        .eval(
            &compiled,
            &ScriptContext {
                client_plane: ClientPlane::Ori,
                hour_utc: 2,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(d4, Some(ScriptDecision::Proxy));

    // Negative control 1: Oversized script > 16 KiB -> BudgetExceeded
    let huge = "return \"direct\";\n".repeat(1200);
    assert!(matches!(
        engine.compile(&huge),
        Err(ScriptError::BudgetExceeded {
            kind: "script_bytes",
            ..
        })
    ));

    // Negative control 2: Deeply nested expression -> BudgetExceeded(depth)
    let deep = format!(
        "if ({}true{}) {{ return \"direct\"; }}",
        "(".repeat(48),
        ")".repeat(48)
    );
    assert!(matches!(
        engine.compile(&deep),
        Err(ScriptError::BudgetExceeded { kind: "depth", .. })
    ));

    // Negative control 3: Infinite loop -> deterministic FuelExhausted + safe fallback isolation
    let tight = SandboxEngine::new(ScriptBudget {
        max_fuel: 200,
        ..ScriptBudget::default()
    });
    let inf = tight
        .compile("while (true) { } return \"reject\";")
        .unwrap();
    assert!(matches!(
        tight.eval(&inf, &ScriptContext::default()),
        Err(ScriptError::FuelExhausted { limit: 200 })
    ));
    let (dec, err) =
        tight.eval_or_fallback(&inf, &ScriptContext::default(), ScriptDecision::Direct);
    assert_eq!(dec, ScriptDecision::Direct);
    assert!(matches!(err, Some(ScriptError::FuelExhausted { .. })));

    // Negative control 4: Disallowed escape builtin -> SyntaxError
    assert!(matches!(
        engine.compile("if (read_file(\"/etc/passwd\")) { return \"direct\"; }"),
        Err(ScriptError::SyntaxError { .. })
    ));
}

#[test]
fn regression_p1_1_script_lexer_multibyte_utf8_escapes_never_panic() {
    let engine = SandboxEngine::new(ScriptBudget::default());

    // Escaped multi-byte CJK char ("\\中") and 4-byte emoji ("\\🚀") MUST parse cleanly without char-boundary panic
    let cjk = engine
        .compile("if (scene(\"\\中\")) { return \"node:\\中\"; } return \"direct\";")
        .unwrap();
    let d_cjk = engine
        .eval(
            &cjk,
            &ScriptContext {
                scene: Some("中".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(d_cjk, Some(ScriptDecision::Node("中".into())));

    let emoji = engine
        .compile("if (scene(\"\\🚀\")) { return \"proxy\"; } return \"direct\";")
        .unwrap();
    let d_emoji = engine
        .eval(
            &emoji,
            &ScriptContext {
                scene: Some("🚀".into()),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(d_emoji, Some(ScriptDecision::Proxy));

    // Trailing lone backslash and unterminated string MUST return SyntaxError, never panic
    assert!(matches!(
        engine.compile("return \"\\"),
        Err(ScriptError::SyntaxError { .. })
    ));
    assert!(matches!(
        engine.compile("return \"abc\\"),
        Err(ScriptError::SyntaxError { .. })
    ));
    // Multi-byte non-ASCII token outside string MUST return SyntaxError, never panic
    assert!(matches!(
        engine.compile("中"),
        Err(ScriptError::SyntaxError { .. })
    ));
}
