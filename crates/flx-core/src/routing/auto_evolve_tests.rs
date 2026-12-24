//! Unit tests for Wave 89B `AutoEvolveRoutingEngine` and `0600` persistence.

use crate::config::RoutingMode;
use crate::routing::auto_evolve::{
    AutoEvolveCandidate, AutoEvolveConfig, AutoEvolveObservation, AutoEvolveRoutingEngine,
    compute_auto_evolve_score, load_auto_evolve_with_recovery, normalize_evolve_target,
    save_auto_evolve_atomic,
};
use crate::routing::{ProtocolTier, RouteQuery, RouteRule, RoutingEngine, RuleExpr};

#[test]
fn rejects_fake_zero_ttfb_and_strips_url_secrets() {
    let eng = AutoEvolveRoutingEngine::default();
    let err = eng
        .observe(
            &AutoEvolveObservation {
                target: "api.example.com".into(),
                exit_name: "jp-fast".into(),
                ladder_tier: ProtocolTier::QuicHighThroughput,
                ttfb_ms: 0,
                loss_bps: 0,
                rst_count: 0,
                dpi_intercepted: false,
                now_ms: 1_000,
            },
            &[],
        )
        .unwrap_err();
    assert_eq!(err.code, flx_i18n::ResponseCode::InvalidArgument);

    let clean =
        normalize_evolve_target("https://alice:topsecret@API.Example.COM:443/v1?key=sk-123#frag")
            .unwrap();
    assert_eq!(clean, "api.example.com");
    assert!(!clean.contains("topsecret"));
    assert!(!clean.contains("sk-123"));
    assert_eq!(normalize_evolve_target("app:Cursor").unwrap(), "app:cursor");
}

#[test]
fn deterministic_scoring_rst_failover_strict_hold_and_human_priority() {
    let eng = AutoEvolveRoutingEngine::new(AutoEvolveConfig {
        switch_cooldown_ms: 1_000,
        ..AutoEvolveConfig::default()
    });
    let cands = vec![
        AutoEvolveCandidate {
            exit_name: "hk-quic".into(),
            ladder_tier: ProtocolTier::QuicHighThroughput,
        },
        AutoEvolveCandidate {
            exit_name: "jp-reality".into(),
            ladder_tier: ProtocolTier::StealthTcpUtls,
        },
        AutoEvolveCandidate {
            exit_name: "sg-covert".into(),
            ladder_tier: ProtocolTier::CovertTunnel,
        },
    ];

    let o1 = eng
        .observe(
            &AutoEvolveObservation {
                target: "api.openai.com".into(),
                exit_name: "sg-covert".into(),
                ladder_tier: ProtocolTier::CovertTunnel,
                ttfb_ms: 420,
                loss_bps: 200,
                rst_count: 0,
                dpi_intercepted: false,
                now_ms: 10_000,
            },
            &cands,
        )
        .unwrap();
    assert_eq!(o1.best_exit, "sg-covert");

    let o2 = eng
        .observe(
            &AutoEvolveObservation {
                target: "api.openai.com".into(),
                exit_name: "hk-quic".into(),
                ladder_tier: ProtocolTier::QuicHighThroughput,
                ttfb_ms: 28,
                loss_bps: 0,
                rst_count: 0,
                dpi_intercepted: false,
                now_ms: 12_000,
            },
            &cands,
        )
        .unwrap();
    assert!(o2.switched);
    assert_eq!(o2.best_exit, "hk-quic");
    assert_eq!(o2.score, compute_auto_evolve_score(28, 0, 0, 0, 0));

    // Observe jp-reality as healthy backup (55ms) so it ranks ahead of slower sg-covert (420ms).
    let _jp = eng
        .observe(
            &AutoEvolveObservation {
                target: "api.openai.com".into(),
                exit_name: "jp-reality".into(),
                ladder_tier: ProtocolTier::StealthTcpUtls,
                ttfb_ms: 55,
                loss_bps: 0,
                rst_count: 0,
                dpi_intercepted: false,
                now_ms: 12_500,
            },
            &cands,
        )
        .unwrap();

    let _rst1 = eng
        .observe(
            &AutoEvolveObservation {
                target: "api.openai.com".into(),
                exit_name: "hk-quic".into(),
                ladder_tier: ProtocolTier::QuicHighThroughput,
                ttfb_ms: 40,
                loss_bps: 0,
                rst_count: 1,
                dpi_intercepted: false,
                now_ms: 13_000,
            },
            &cands,
        )
        .unwrap();
    let rst2 = eng
        .observe(
            &AutoEvolveObservation {
                target: "api.openai.com".into(),
                exit_name: "hk-quic".into(),
                ladder_tier: ProtocolTier::QuicHighThroughput,
                ttfb_ms: 45,
                loss_bps: 0,
                rst_count: 1,
                dpi_intercepted: false,
                now_ms: 13_500,
            },
            &cands,
        )
        .unwrap();
    assert!(rst2.failover_triggered);
    assert!(rst2.switched);
    assert_eq!(rst2.best_exit, "jp-reality");
    assert_eq!(rst2.ladder_tier, ProtocolTier::StealthTcpUtls);
    assert!(rst2.escalated_tier);
    assert!(!rst2.escaped_to_direct);

    // Iron Law #1: 0ms human explicit rule ALWAYS wins over auto-evolve preference.
    let rules = vec![RouteRule {
        id: "user-pin-us".into(),
        expr: RuleExpr::DomainSuffix("openai.com".into()),
        outbound: "us-human".into(),
    }];
    let routing = RoutingEngine::compile(&rules, "default-proxy");
    let q = RouteQuery::new(Some("api.openai.com".into()), None);
    let dec = eng.resolve_with_human_priority(
        &routing,
        RoutingMode::Rule,
        "default-proxy",
        &q,
        &["hk-quic".into(), "jp-reality".into(), "us-human".into()],
    );
    assert_eq!(dec.outbound, "us-human");
    assert!(dec.yielded_to_human_rule);
    assert!(!dec.evolve_applied);

    let empty_routing = RoutingEngine::compile(&[], "default-proxy");
    let dec2 = eng.resolve_with_human_priority(
        &empty_routing,
        RoutingMode::Rule,
        "default-proxy",
        &q,
        &["hk-quic".into(), "jp-reality".into()],
    );
    assert_eq!(dec2.outbound, "jp-reality");
    assert!(dec2.evolve_applied);
    assert!(!dec2.yielded_to_human_rule);

    // StrictHold when ALL proxy candidates are exhausted: never escapes to plaintext direct.
    let solo_eng = AutoEvolveRoutingEngine::default();
    let solo_fail = solo_eng
        .observe(
            &AutoEvolveObservation {
                target: "blocked.example".into(),
                exit_name: "only-proxy".into(),
                ladder_tier: ProtocolTier::QuicHighThroughput,
                ttfb_ms: 80,
                loss_bps: 0,
                rst_count: 2,
                dpi_intercepted: true,
                now_ms: 20_000,
            },
            &[],
        )
        .unwrap();
    assert!(solo_fail.failover_triggered);
    assert!(solo_fail.strict_hold_exhausted);
    assert!(!solo_fail.escaped_to_direct);
    assert_ne!(solo_fail.best_exit, "direct");

    let (cleared, rem) = eng.reset(Some("api.openai.com")).unwrap();
    assert_eq!((cleared, rem), (1, 0));
}

#[test]
fn lru_evicts_oldest_target_at_capacity_and_persists_0600() {
    let eng = AutoEvolveRoutingEngine::new(AutoEvolveConfig {
        max_targets: 2,
        ..AutoEvolveConfig::default()
    });
    for (idx, host) in ["a.test", "b.test", "c.test"].iter().enumerate() {
        eng.observe(
            &AutoEvolveObservation {
                target: (*host).into(),
                exit_name: "jp-fast".into(),
                ladder_tier: ProtocolTier::StealthTcpUtls,
                ttfb_ms: 30 + idx as u32,
                loss_bps: 0,
                rst_count: 0,
                dpi_intercepted: false,
                now_ms: 10_000 + idx as u64 * 1_000,
            },
            &[],
        )
        .unwrap();
    }
    let st = eng.status_snapshot(10);
    assert_eq!(st.entry_count, 2);
    assert!(!st.preferences.iter().any(|p| p.target == "a.test"));

    let dir = std::env::temp_dir().join(format!("flx-w89b-core-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("auto-evolve-routing.json");
    save_auto_evolve_atomic(&file, &eng).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    let restored = AutoEvolveRoutingEngine::default();
    let _ = load_auto_evolve_with_recovery(&file, &restored).unwrap();
    assert_eq!(restored.status_snapshot(10).entry_count, 2);
    let _ = std::fs::remove_dir_all(&dir);
}
