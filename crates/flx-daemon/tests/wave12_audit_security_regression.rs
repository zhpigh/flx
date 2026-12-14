//! Wave 12A Independent Audit Negative-Control Regression Suite (`flx-core` & `flx-daemon`):
//! - P1-1: Importing a 32-byte multi-byte UTF-8 VLESS UUID over daemon RPC never panics `reconcile_mixed_routing` or restart.
//! - P1-3a: Saving over a corrupt primary `profile.json` / `rules.json` NEVER overwrites a healthy `.bak`.
//! - P1-3b: Read-time secondary validation drops illegal hosts / port-0 nodes / invalid rules / Anti-Self-Lockout conflicts.
//! - P2-1: `AdaptiveNodeScorer` re-opens immediately on `HalfOpen` probe failure even when `failure_threshold > 1`.

use std::collections::BTreeMap;
use std::time::Duration;

use flx_core::{
    AdaptiveNodeScorer, AdaptiveScorerConfig, CircuitStateKind, OutboundNode, OutboundProtocol,
    Profile, UserRouteRule, UserRuleCondition, backup_path_for, load_user_rules_with_recovery,
    save_user_rules_atomic,
};
use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::json;

#[tokio::test]
async fn regression_p1_1_daemon_import_multibyte_utf8_vless_uuid_never_bricks_restart() {
    let dir = std::env::temp_dir().join(format!("flx-w12-p1-1-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("flx.sock");
    let tok = dir.join("flx.token");
    let profile_path = dir.join("profile.json");

    let h1 = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok.clone(),
        profile_path: Some(profile_path.clone()),
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: Some("127.0.0.1:0".parse().unwrap()),
    })
    .await
    .unwrap();
    let c1 = DaemonClient::new(&sock, h1.token.clone(), Some("en".into()));

    let bad_uuid = format!("a\u{00E9}{}", "a".repeat(29));
    assert_eq!(bad_uuid.len(), 32);
    let uri = format!("vless://{bad_uuid}@127.0.0.1:443?security=tls#Bad-UTF8-VLESS");
    let imp = c1
        .call(
            "nodes.import",
            json!({ "payload": uri, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(imp.code, ResponseCode::Ok);
    assert_eq!(c1.call("status", json!({})).await.code, ResponseCode::Ok);
    h1.shutdown().await;

    // Restarting daemon against persisted profile.json MUST NOT panic in start_mixed_inbound
    let h2 = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok,
        profile_path: Some(profile_path),
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: Some("127.0.0.1:0".parse().unwrap()),
    })
    .await
    .unwrap();
    let c2 = DaemonClient::new(&sock, h2.token.clone(), Some("en".into()));
    assert_eq!(c2.call("status", json!({})).await.code, ResponseCode::Ok);
    h2.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn regression_p1_3a_corrupt_primary_never_overwrites_healthy_bak_on_subsequent_save() {
    let dir = std::env::temp_dir().join(format!("flx-w12-p1-3a-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // 1. profile.json: Gen1 -> Gen2 (bak=Gen1) -> corrupt primary -> save Gen3 -> bak MUST remain Gen1!
    let p_path = dir.join("profile.json");
    let p1 = Profile {
        selected_outbound: "US-Gen1".into(),
        ..Profile::default()
    };
    let p2 = Profile {
        selected_outbound: "US-Gen2".into(),
        ..Profile::default()
    };
    let p3 = Profile {
        selected_outbound: "US-Gen3".into(),
        ..Profile::default()
    };
    p1.save_to_file(&p_path).unwrap();
    p2.save_to_file(&p_path).unwrap();
    std::fs::write(&p_path, "{corrupt-primary").unwrap();
    p3.save_to_file(&p_path).unwrap();

    let bak_profile: Profile =
        serde_json::from_str(&std::fs::read_to_string(backup_path_for(&p_path)).unwrap()).unwrap();
    assert_eq!(
        bak_profile.selected_outbound, "US-Gen1",
        "healthy profile.json.bak must NEVER be overwritten by corrupt primary bytes"
    );

    // 2. rules.json: Gen1 -> Gen2 (bak=Gen1) -> corrupt primary -> save Gen3 -> bak MUST remain Gen1!
    let r_path = dir.join("rules.json");
    let r1 = vec![UserRouteRule {
        id: "rule-gen1".into(),
        enabled: true,
        condition: UserRuleCondition::ServicePack {
            id: "gemini".into(),
        },
        outbound: "auto:US".into(),
        note: None,
    }];
    let r2 = vec![UserRouteRule {
        id: "rule-gen2".into(),
        enabled: true,
        condition: UserRuleCondition::ServicePack {
            id: "openai".into(),
        },
        outbound: "auto:US".into(),
        note: None,
    }];
    let r3 = vec![UserRouteRule {
        id: "rule-gen3".into(),
        enabled: true,
        condition: UserRuleCondition::ServicePack {
            id: "github".into(),
        },
        outbound: "auto:JP".into(),
        note: None,
    }];
    save_user_rules_atomic(&r_path, &r1).unwrap();
    save_user_rules_atomic(&r_path, &r2).unwrap();
    std::fs::write(&r_path, "CORRUPT_RULES").unwrap();
    save_user_rules_atomic(&r_path, &r3).unwrap();

    let bak_raw = std::fs::read_to_string(backup_path_for(&r_path)).unwrap();
    assert!(
        bak_raw.contains("rule-gen1") && !bak_raw.contains("CORRUPT_RULES"),
        "healthy rules.json.bak must NEVER be overwritten by corrupt primary bytes"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn regression_p1_3b_read_time_validation_drops_illegal_hosts_and_anti_self_lockout_rules() {
    let dir = std::env::temp_dir().join(format!("flx-w12-p1-3b-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // 1. Profile read-time validation: canonicalize URL host, drop spaces/empty/port-0 nodes
    let p_path = dir.join("profile.json");
    let mut prof = Profile {
        selected_outbound: "Illegal-Space-Host".into(),
        ..Profile::default()
    };
    prof.nodes.push(OutboundNode::new(
        "Good-Node",
        OutboundProtocol::Trojan,
        "1.1.1.1",
        443,
        None,
        BTreeMap::new(),
    ));
    prof.nodes.push(OutboundNode::new(
        "Url-Server-Node",
        OutboundProtocol::Trojan,
        "https://edge.example.com/path?q=1",
        443,
        None,
        BTreeMap::new(),
    ));
    prof.nodes.push(OutboundNode::new(
        "Illegal-Space-Host",
        OutboundProtocol::Trojan,
        "bad host with spaces",
        443,
        None,
        BTreeMap::new(),
    ));
    prof.nodes.push(OutboundNode::new(
        "Zero-Port-Node",
        OutboundProtocol::Trojan,
        "zero.example.com",
        0,
        None,
        BTreeMap::new(),
    ));
    std::fs::write(&p_path, serde_json::to_string_pretty(&prof).unwrap()).unwrap();

    let (loaded_prof, meta) = Profile::load_from_file_with_recovery(&p_path).unwrap();
    assert!(meta.sanitized_fields >= 3);
    assert!(loaded_prof.nodes.iter().any(|n| n.name == "Good-Node"));
    let url_node = loaded_prof
        .nodes
        .iter()
        .find(|n| n.name == "Url-Server-Node")
        .unwrap();
    assert_eq!(url_node.server, "edge.example.com");
    assert!(
        !loaded_prof
            .nodes
            .iter()
            .any(|n| n.name == "Illegal-Space-Host")
    );
    assert!(!loaded_prof.nodes.iter().any(|n| n.name == "Zero-Port-Node"));
    assert_eq!(loaded_prof.selected_outbound, "direct");

    // 2. Rules read-time validation: drop illegal host, invalid CIDR, bad outbound, & Anti-Self-Lockout rules
    let r_path = dir.join("rules.json");
    let raw_rules = json!({
        "version": 1,
        "rules": [
            {
                "id": "valid-url-rule",
                "enabled": true,
                "condition": { "type": "domain_suffix", "domain": "https://example.org/foo" },
                "outbound": "auto:us"
            },
            {
                "id": "bad-host-spaces",
                "enabled": true,
                "condition": { "type": "domain_suffix", "domain": "bad host spaces" },
                "outbound": "auto:US"
            },
            {
                "id": "loopback-hijack",
                "enabled": true,
                "condition": { "type": "domain_suffix", "domain": "localhost" },
                "outbound": "auto:US"
            },
            {
                "id": "llm-pin-reject",
                "enabled": true,
                "condition": { "type": "domain_suffix", "domain": "api.openai.com" },
                "outbound": "reject"
            },
            {
                "id": "bad-cidr",
                "enabled": true,
                "condition": { "type": "ip_cidr", "cidr": "999.999.999.999/99" },
                "outbound": "auto:US"
            },
            {
                "id": "bad-outbound",
                "enabled": true,
                "condition": { "type": "service_pack", "id": "gemini" },
                "outbound": "auto:12345"
            }
        ]
    });
    std::fs::write(&r_path, serde_json::to_string_pretty(&raw_rules).unwrap()).unwrap();

    let (loaded_rules, rmeta) = load_user_rules_with_recovery(&r_path).unwrap();
    assert_eq!(loaded_rules.len(), 1);
    assert_eq!(loaded_rules[0].id, "valid-url-rule");
    assert_eq!(loaded_rules[0].outbound, "auto:US");
    assert_eq!(
        loaded_rules[0].condition,
        UserRuleCondition::DomainSuffix {
            domain: "example.org".into()
        }
    );
    assert!(rmeta.sanitized_fields >= 5);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn regression_p2_1_half_open_probe_failure_reopens_immediately_when_threshold_gt_1() {
    let scorer = AdaptiveNodeScorer::with_config(AdaptiveScorerConfig {
        max_nodes: 64,
        failure_threshold: 3,
        base_cooldown: Duration::from_millis(40),
        max_cooldown: Duration::from_millis(160),
        ema_alpha: 0.30,
        half_open_probe_timeout: Duration::from_secs(30),
    });

    // Trip circuit after 3 failures
    for _ in 0..3 {
        scorer.record_failure("US-Thresh3");
    }
    assert_eq!(scorer.circuit_state("US-Thresh3"), CircuitStateKind::Open);

    // Network recovery sets HalfOpen { probe_in_flight: false } with consecutive_failures = 1
    assert_eq!(scorer.reset_for_network_recovery(), 1);
    assert_eq!(
        scorer.circuit_state("US-Thresh3"),
        CircuitStateKind::HalfOpen
    );

    // Single probe fails (consecutive_failures becomes 2 < threshold 3): MUST re-open immediately!
    assert!(scorer.try_begin_attempt("US-Thresh3"));
    scorer.record_failure("US-Thresh3");
    assert_eq!(
        scorer.circuit_state("US-Thresh3"),
        CircuitStateKind::Open,
        "failed HalfOpen probe must re-open immediately instead of staying stuck in probe_in_flight"
    );

    // After cooldown expires (40ms << 30s probe_timeout), transitions cleanly to HalfOpen and recovers
    std::thread::sleep(Duration::from_millis(55));
    assert_eq!(
        scorer.circuit_state("US-Thresh3"),
        CircuitStateKind::HalfOpen
    );
    assert!(scorer.try_begin_attempt("US-Thresh3"));
    scorer.record_success("US-Thresh3", 25);
    assert_eq!(scorer.circuit_state("US-Thresh3"), CircuitStateKind::Closed);
}
