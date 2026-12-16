//! Wave 21 Zero-Mock Core Regression Suite:
//! - P2-1: `AdaptiveNodeScorer` NaN/Inf finite guard & `Duration::MAX` checked_add safety
//! - P2-3: `vmess://` strict JSON failure (no fallback to `parse_standard_uri`)
//! - `AutoQuarantine`: consecutive failure & high-jitter quarantine, backoff cooldown,
//!   auto-skip from `auto:fastest` / default outbound, half-open probe recovery, and
//!   multi-subscription health summary
//! - `DnsHealthWatchdog`: timeout / poisoned / Fake-IP loopback detection, clean
//!   bootstrap fallback, and automatic switchback after clean recovery probes

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use flx_core::{
    AdaptiveNodeScorer, AdaptiveScorerConfig, AutoQuarantineConfig, CircuitStateKind,
    DnsAnomalyKind, DnsHealthState, DnsHealthWatchdog, DnsWatchdogConfig, OutboundNode,
    OutboundProtocol, QuarantineReason, UnifiedDnsEngine, config::uri::parse_share_uri,
    resolve_policy_target_adaptive, select_best_outbound_adaptive,
    summarize_subscription_health_at,
};

fn proxy_node(name: &str, group: &str) -> OutboundNode {
    OutboundNode {
        name: name.to_string(),
        protocol: OutboundProtocol::Vless,
        server: "203.0.113.10".to_string(),
        port: 443,
        credential_ref: None,
        group: Some(group.to_string()),
        last_rtt_ms: Some(40),
        transport_options: Default::default(),
    }
}

#[test]
fn p2_1_adaptive_scorer_guards_nan_inf_and_huge_cooldown_without_panic() {
    let scorer = AdaptiveNodeScorer::with_config(AdaptiveScorerConfig {
        max_nodes: 16,
        failure_threshold: 1,
        base_cooldown: Duration::MAX,
        max_cooldown: Duration::MAX,
        ema_alpha: f64::NAN,
        half_open_probe_timeout: Duration::from_secs(10),
    })
    .with_hysteresis_margin(f64::NAN)
    .with_jitter_weight(f64::INFINITY)
    .with_quarantine_config(AutoQuarantineConfig {
        consecutive_failure_threshold: 2,
        max_jitter_ms: f64::NAN,
        base_cooldown: Duration::MAX,
        max_cooldown: Duration::MAX,
    });

    let t0 = Instant::now();
    scorer.record_success_at("US-NaN-Check", 80, t0);
    scorer.record_success_at("US-NaN-Check", 120, t0);
    let score = scorer.composite_score_at("US-NaN-Check", None, t0);
    assert!(score.is_finite(), "score must remain finite, got {score}");
    assert!(
        score > 100.0 && score < 950.0,
        "NaN ema_alpha must NOT collapse RTT to 0.0ms (score={score})"
    );

    // Duration::MAX cooldown MUST NOT panic on `now + cooldown`
    scorer.record_failure_at("US-NaN-Check", t0);
    scorer.record_failure_at("US-NaN-Check", t0);
    assert_eq!(
        scorer.circuit_state_at("US-NaN-Check", t0),
        CircuitStateKind::Open
    );
}

#[test]
fn p2_3_vmess_duplicate_key_or_malformed_json_fails_closed_without_uri_fallback() {
    let dup_json = r#"{"v":"2","ps":"dup","add":"1.1.1.1","add":"2.2.2.2","port":443,"id":"abc"}"#;
    let dup_uri = format!("vmess://{}", STANDARD_NO_PAD.encode(dup_json));
    let err = parse_share_uri(&dup_uri).expect_err("duplicate-key vmess JSON must fail closed");
    assert!(err.to_string().contains("invalid vmess JSON"));

    let bad_json = r#"{"v":"2","add":"1.1.1.1", broken"#;
    let bad_uri = format!("vmess://{}", STANDARD_NO_PAD.encode(bad_json));
    let err2 = parse_share_uri(&bad_uri).expect_err("malformed vmess JSON must fail closed");
    assert!(err2.to_string().contains("invalid vmess JSON"));
}

#[test]
fn auto_quarantine_isolates_failing_and_jittery_nodes_and_recovers_after_cooldown() {
    let scorer = AdaptiveNodeScorer::with_config(AdaptiveScorerConfig {
        max_nodes: 32,
        failure_threshold: 2,
        base_cooldown: Duration::from_secs(5),
        max_cooldown: Duration::from_secs(30),
        ema_alpha: 0.30,
        half_open_probe_timeout: Duration::from_secs(10),
    })
    .with_quarantine_config(AutoQuarantineConfig {
        consecutive_failure_threshold: 3,
        max_jitter_ms: 120.0,
        base_cooldown: Duration::from_secs(30),
        max_cooldown: Duration::from_secs(240),
    });

    let t0 = Instant::now();
    let nodes = vec![
        proxy_node("US-Healthy", "sub-a"),
        proxy_node("US-Failing", "sub-a"),
        proxy_node("JP-Jittery", "sub-b"),
        proxy_node("Traffic Reset: 10 Days Left", "sub-b"),
    ];
    let lat = HashMap::from([
        ("US-Healthy".to_string(), 45),
        ("US-Failing".to_string(), 20),
        ("JP-Jittery".to_string(), 25),
    ]);

    scorer.record_success_at("US-Healthy", 45, t0);
    scorer.record_success_at("US-Healthy", 46, t0);

    // 3 consecutive failures quarantine US-Failing for 30s
    for _ in 0..3 {
        scorer.record_failure_at("US-Failing", t0);
    }
    assert!(scorer.is_quarantined_at("US-Failing", t0));
    assert_eq!(
        scorer.quarantine_reason("US-Failing"),
        Some(QuarantineReason::ConsecutiveFailures)
    );

    // Extreme jitter oscillation quarantines JP-Jittery with HighJitter
    for rtt in [20u64, 900, 15, 950, 20, 920] {
        scorer.record_success_at("JP-Jittery", rtt, t0);
    }
    assert!(scorer.is_quarantined_at("JP-Jittery", t0));
    assert_eq!(
        scorer.quarantine_reason("JP-Jittery"),
        Some(QuarantineReason::HighJitter)
    );

    // Default outbound & auto:fastest MUST skip quarantined nodes and banners
    assert_eq!(
        select_best_outbound_adaptive(&nodes, None, &lat, &scorer).as_deref(),
        Some("US-Healthy")
    );
    let outcome =
        resolve_policy_target_adaptive("auto:fastest", &nodes, &lat, &HashSet::new(), &scorer);
    assert_eq!(outcome.resolved_outbound.as_deref(), Some("US-Healthy"));
    assert_eq!(outcome.fallback_candidates, vec!["US-Healthy".to_string()]);

    // Multi-subscription health summary accurately reports healthy & quarantined counts
    let summary = summarize_subscription_health_at(&scorer, &nodes, t0);
    assert_eq!(summary.total_nodes, 3);
    assert_eq!(summary.healthy_count, 1);
    assert_eq!(summary.quarantined_count, 2);
    assert_eq!(summary.groups.len(), 2);

    // After 30s cooldown, US-Failing becomes HalfOpen for single probe
    let t_probe1 = t0 + Duration::from_secs(30);
    assert!(!scorer.is_quarantined_at("US-Failing", t_probe1));
    assert_eq!(
        scorer.circuit_state_at("US-Failing", t_probe1),
        CircuitStateKind::HalfOpen
    );
    assert!(scorer.try_begin_attempt_at("US-Failing", t_probe1));
    assert!(!scorer.try_begin_attempt_at("US-Failing", t_probe1));

    // Probe failure re-quarantines with 2x backoff (60s)
    scorer.record_failure_at("US-Failing", t_probe1);
    assert!(scorer.is_quarantined_at("US-Failing", t_probe1 + Duration::from_secs(45)));
    let t_probe2 = t_probe1 + Duration::from_secs(60);
    assert_eq!(
        scorer.circuit_state_at("US-Failing", t_probe2),
        CircuitStateKind::HalfOpen
    );

    // Clean probe recovers node back to Closed & clears quarantine
    scorer.record_success_at("US-Failing", 22, t_probe2);
    assert!(!scorer.is_quarantined_at("US-Failing", t_probe2));
    assert_eq!(
        scorer.circuit_state_at("US-Failing", t_probe2),
        CircuitStateKind::Closed
    );
    assert_eq!(scorer.quarantine_reason("US-Failing"), None);

    // High-jitter node also recovers cleanly after cooldown + clean probe
    scorer.record_success_at("JP-Jittery", 30, t_probe1);
    assert!(!scorer.is_quarantined_at("JP-Jittery", t_probe1));
    assert_eq!(
        scorer.circuit_state_at("JP-Jittery", t_probe1),
        CircuitStateKind::Closed
    );
}

#[test]
fn dns_health_watchdog_detects_timeout_pollution_fakeip_and_auto_recovers() {
    let wd = DnsHealthWatchdog::new(DnsWatchdogConfig {
        failure_threshold: 2,
        recovery_success_threshold: 2,
        fallback_cooldown: Duration::from_secs(20),
        bootstrap_upstreams: vec!["223.5.5.5:53".into()],
        ..DnsWatchdogConfig::default()
    });
    let primary = vec!["https://1.1.1.1/dns-query".to_string()];
    let t0 = Instant::now();

    assert_eq!(wd.snapshot_at(t0).state, DnsHealthState::Healthy);
    assert_eq!(wd.effective_upstreams_at(&primary, t0), primary);

    // 1. Fake-IP loopback (198.18.x.x) triggers immediate FallbackBootstrap
    let err = wd
        .observe_upstream_answer_at(IpAddr::V4(Ipv4Addr::new(198, 18, 0, 42)), true, t0)
        .unwrap_err();
    assert_eq!(err, DnsAnomalyKind::FakeIpLoopback);
    let snap = wd.snapshot_at(t0);
    assert_eq!(snap.state, DnsHealthState::FallbackBootstrap);
    assert!(snap.using_bootstrap_fallback);
    assert_eq!(snap.total_fake_ip_loopbacks, 1);
    assert_eq!(
        wd.effective_upstreams_at(&primary, t0),
        vec!["223.5.5.5:53".to_string()]
    );

    // 2. Poisoned bogon answer (127.0.0.1 for public host) also detected
    let err_p = wd
        .observe_upstream_answer_at(IpAddr::V4(Ipv4Addr::LOCALHOST), true, t0)
        .unwrap_err();
    assert_eq!(err_p, DnsAnomalyKind::PoisonedAnswer);
    assert_eq!(wd.snapshot_at(t0).total_poisoned_detected, 1);

    // 3. After cooldown -> ProbingRecovery; 2 clean probes restore Healthy & switch back to primary
    let t_rec = t0 + Duration::from_secs(20);
    assert_eq!(wd.snapshot_at(t_rec).state, DnsHealthState::ProbingRecovery);
    assert_eq!(
        wd.observe_upstream_answer_at(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)), true, t_rec),
        Ok(DnsHealthState::ProbingRecovery)
    );
    assert_eq!(
        wd.observe_upstream_answer_at(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)), true, t_rec),
        Ok(DnsHealthState::Healthy)
    );
    let recovered = wd.snapshot_at(t_rec);
    assert_eq!(recovered.state, DnsHealthState::Healthy);
    assert!(!recovered.using_bootstrap_fallback);
    assert_eq!(recovered.recovery_switches, 1);
    assert_eq!(wd.effective_upstreams_at(&primary, t_rec), primary);

    // 4. UnifiedDnsEngine routes overseas fallback through encrypted overseas bootstrap upstreams
    //    (NEVER silently downgrading overseas domains to plaintext domestic UDP).
    let engine = UnifiedDnsEngine::default();
    engine.watchdog().record_upstream_timeout();
    engine.watchdog().record_upstream_timeout();
    let res = engine.resolve("example.com").unwrap();
    assert_eq!(
        res.upstream_servers,
        engine.config().overseas_fallback_upstreams
    );
    assert_ne!(res.upstream_servers, engine.config().china_upstreams);
    assert!(
        res.upstream_servers
            .iter()
            .all(|u| u.starts_with("https://")
                || u.starts_with("tls://")
                || u.starts_with("quic://"))
    );
    assert_eq!(
        engine.watchdog_snapshot().state,
        DnsHealthState::FallbackBootstrap
    );
}
