//! Wave 43 zero-mock security & state-machine remediation tests for `flx-core`:
//! - P0-1: Info-node name spoofing cannot bypass `validate_and_sanitize_node` or `reject_non_global_hosts`
//! - P0-2: Parsing-time anti-OOM caps (`MAX_SUBSCRIPTION_NODES` / `MAX_SUBSCRIPTION_RULES`) in Surge/Clash
//!   and Base64-decoded NUL byte rejection
//! - P1-1: `ProtocolLadder::record_signal_at` ignores non-active tier failures for `active_tier` & `degraded`
//! - P2-4: Control-char checks in Sing-box groups & Surge groups/rules, sensitive transport option redaction,
//!   and `ProtocolLadderStatusView.all_tiers_degraded` alignment.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flx_core::config::clash::parse_clash_yaml_report;
use flx_core::config::surge::parse_surge_conf;
use flx_core::config::{OutboundNode, OutboundProtocol, is_sensitive_transport_option_key};
use flx_core::subscription::{
    MAX_SUBSCRIPTION_NODES, MAX_SUBSCRIPTION_RULES, SubscriptionImportOptions,
    import_subscription_auto, import_subscription_with_options, parse_singbox_json_report,
};
use flx_core::{
    AdaptiveNodeScorer, LadderConfig, LadderFailureSignal, LadderSelectionOutcome, LadderTierState,
    LadderTransition, OutagePolicy, ProtocolLadder, ProtocolTier,
};

#[test]
fn p0_1_forged_info_node_cannot_bypass_ssrf_or_validation_when_filter_disabled() {
    let opts = SubscriptionImportOptions {
        filter_info_nodes: false,
        reject_non_global_hosts: true,
        ..Default::default()
    };

    for (name, server, port) in [
        ("官网-Node", "64:ff9b::127.0.0.1", 443u16),
        ("官网-Meta", "169.254.169.254", 443),
        ("Remaining-01", "fe80::1%eth0", 443),
        ("剩余流量-ULA", "fc00::1", 443),
        ("Traffic Reset: Private", "10.0.0.1", 443),
        ("Expire Date: Localhost", "localhost.", 443),
        ("官网-Loopback", "127.0.0.1", 443),
        ("官网-ZeroPort", "198.51.100.10", 0),
    ] {
        let yaml = format!(
            "proxies:\n  - {{ name: \"{name}\", type: ss, server: \"{server}\", port: {port}, cipher: aes-256-gcm, password: pw }}\n"
        );
        assert!(
            import_subscription_with_options(&yaml, opts).is_err(),
            "forged info node '{name}' -> {server}:{port} MUST be rejected when filter_info_nodes=false"
        );
    }

    // Reserved transport options on an info-named node with a public IP must still be stripped
    let yaml_reserved = "proxies:\n  - { name: \"官网-Public\", type: vless, server: 198.51.100.22, port: 443, uuid: 550e8400-e29b-41d4-a716-446655440000, protocol_plugin: evil, dialer_override: bad }\n";
    let res = import_subscription_with_options(yaml_reserved, opts)
        .expect("public IP info node allowed when filter_info_nodes=false");
    assert_eq!(res.nodes.len(), 1);
    assert!(
        !res.nodes[0]
            .transport_options
            .contains_key("protocol_plugin")
    );
    assert!(
        !res.nodes[0]
            .transport_options
            .contains_key("dialer_override")
    );
}

#[test]
fn p0_2_surge_and_clash_enforce_anti_oom_caps_and_b64_nul_rejection() {
    // 1. Surge > MAX_SUBSCRIPTION_NODES (2049) fail-fast
    let mut surge_many_nodes = String::from("[Proxy]\n");
    for i in 0..=MAX_SUBSCRIPTION_NODES {
        surge_many_nodes.push_str(&format!("n{i} = ss, 198.51.100.1, 443, aes-256-gcm, pw\n"));
    }
    assert!(
        parse_surge_conf(&surge_many_nodes).is_err(),
        "Surge > {MAX_SUBSCRIPTION_NODES} proxies must fail-fast"
    );

    // 2. Surge > MAX_SUBSCRIPTION_RULES (4097) fail-fast
    let mut surge_many_rules =
        String::from("[Proxy]\nn0 = ss, 198.51.100.1, 443, aes-256-gcm, pw\n[Rule]\n");
    for i in 0..=MAX_SUBSCRIPTION_RULES {
        surge_many_rules.push_str(&format!("DOMAIN,h{i}.t,DIRECT\n"));
    }
    assert!(
        parse_surge_conf(&surge_many_rules).is_err(),
        "Surge > {MAX_SUBSCRIPTION_RULES} rules must fail-fast"
    );

    // 3. Clash > MAX_SUBSCRIPTION_NODES (2049) fail-fast
    let mut clash_many_nodes = String::from("proxies:\n");
    for i in 0..=MAX_SUBSCRIPTION_NODES {
        clash_many_nodes.push_str(&format!(
            "- {{name: n{i}, type: ss, server: 198.51.100.1, port: 443, cipher: aes-256-gcm, password: p}}\n"
        ));
    }
    assert!(
        parse_clash_yaml_report(&clash_many_nodes).is_err(),
        "Clash > {MAX_SUBSCRIPTION_NODES} proxies must fail-fast"
    );

    // 4. Clash > MAX_SUBSCRIPTION_RULES (4097) fail-fast
    let mut clash_many_rules = String::from(
        "proxies:\n- {name: n0, type: ss, server: 198.51.100.1, port: 443, cipher: aes-256-gcm, password: p}\nrules:\n",
    );
    for i in 0..=MAX_SUBSCRIPTION_RULES {
        clash_many_rules.push_str(&format!("- DOMAIN,h{i}.t,DIRECT\n"));
    }
    assert!(
        parse_clash_yaml_report(&clash_many_rules).is_err(),
        "Clash > {MAX_SUBSCRIPTION_RULES} rules must fail-fast"
    );

    // 5. Base64-wrapped payload with embedded NUL byte rejected
    let b64_nul = STANDARD.encode("trojan://pw@198.51.100.5:443#OK\n#bad\0comment\n");
    assert!(
        import_subscription_auto(&b64_nul).is_err(),
        "Base64 decoded NUL byte must be rejected"
    );
}

fn mk_node(name: &str, proto: OutboundProtocol, opts: &[(&str, &str)]) -> OutboundNode {
    let map: BTreeMap<String, String> = opts
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect();
    OutboundNode::new(name, proto, "198.51.100.10", 443, Some("sec".into()), map)
}

#[test]
fn p1_1_inactive_tier_failures_never_demote_promote_or_mark_degraded() {
    let cfg = LadderConfig {
        demote_threshold: 2,
        quic_block_weight: 2,
        recovery_probes_required: 2,
        base_cooldown: Duration::from_secs(30),
        max_cooldown: Duration::from_secs(120),
        min_dwell_time: Duration::from_secs(15),
        max_scopes: 16,
    };
    let ladder = ProtocolLadder::with_config(cfg);
    let scorer = AdaptiveNodeScorer::new();
    let nodes = vec![
        mk_node("Hy2", OutboundProtocol::Hysteria2, &[]),
        mk_node("AnyTLS", OutboundProtocol::AnyTls, &[]),
        mk_node("Trojan", OutboundProtocol::Trojan, &[]),
        mk_node("WG", OutboundProtocol::WireGuard, &[]),
    ];
    let t0 = Instant::now();

    // Case 1: active_tier == QuicHighThroughput (healthy); 2x CovertTunnel timeouts must NOT demote active_tier
    let r1 = ladder.record_signal_at(
        "s1",
        ProtocolTier::CovertTunnel,
        LadderFailureSignal::ConsecutiveTimeout,
        t0,
    );
    assert!(matches!(r1, LadderTransition::HeldByHysteresis { .. }));
    let r2 = ladder.record_signal_at(
        "s1",
        ProtocolTier::CovertTunnel,
        LadderFailureSignal::ConsecutiveTimeout,
        t0,
    );
    assert!(matches!(
        r2,
        LadderTransition::HeldByCooldown {
            tier: ProtocolTier::CovertTunnel,
            ..
        }
    ));

    // Case 3: 2x Fallback failures while QuicHighThroughput is healthy must NOT mark degraded=true
    for _ in 0..2 {
        ladder.record_signal_at(
            "s1",
            ProtocolTier::Fallback,
            LadderFailureSignal::ConsecutiveTimeout,
            t0,
        );
    }
    let snap = ladder.status_snapshot_at("s1", None, None, &nodes, &scorer, None, t0);
    assert_eq!(snap.active_tier, ProtocolTier::QuicHighThroughput);
    assert!(!snap.degraded);
    assert_eq!(snap.last_demotion_reason, None);
    assert_eq!(snap.demotions_count, 0);
    assert_eq!(snap.transitions_count, 0);
    assert_eq!(
        snap.tiers[ProtocolTier::CovertTunnel.index()].state,
        LadderTierState::Cooldown
    );
    assert_eq!(
        snap.tiers[ProtocolTier::CovertTunnel.index()].strike_count,
        1
    );

    // Case 2: active_tier == CovertTunnel, StealthTcpUtls cooldown expires (ProbeReady),
    // late QuicBlocked on QuicHighThroughput MUST NOT promote active_tier upward to StealthTcpUtls!
    let t1 = t0;
    ladder.record_signal_at(
        "s2",
        ProtocolTier::QuicHighThroughput,
        LadderFailureSignal::QuicBlocked,
        t1,
    );
    // Active is now StealthTcpUtls; demote it to CovertTunnel
    for _ in 0..2 {
        ladder.record_signal_at(
            "s2",
            ProtocolTier::StealthTcpUtls,
            LadderFailureSignal::DpiReset,
            t1 + Duration::from_secs(1),
        );
    }
    let before_late = ladder.status_snapshot_at(
        "s2",
        None,
        None,
        &nodes,
        &scorer,
        None,
        t1 + Duration::from_secs(35),
    );
    assert_eq!(before_late.active_tier, ProtocolTier::CovertTunnel);
    assert_eq!(
        before_late.tiers[ProtocolTier::StealthTcpUtls.index()].state,
        LadderTierState::ProbeReady
    );
    let prev_demotions = before_late.demotions_count;
    let prev_transitions = before_late.transitions_count;

    // Late QuicBlocked on inactive QuicHighThroughput
    let late = ladder.record_signal_at(
        "s2",
        ProtocolTier::QuicHighThroughput,
        LadderFailureSignal::QuicBlocked,
        t1 + Duration::from_secs(36),
    );
    assert!(matches!(
        late,
        LadderTransition::HeldByCooldown {
            tier: ProtocolTier::QuicHighThroughput,
            ..
        }
    ));
    let after_late = ladder.status_snapshot_at(
        "s2",
        None,
        None,
        &nodes,
        &scorer,
        None,
        t1 + Duration::from_secs(36),
    );
    assert_eq!(after_late.active_tier, ProtocolTier::CovertTunnel);
    assert_eq!(after_late.demotions_count, prev_demotions);
    assert_eq!(after_late.transitions_count, prev_transitions);
}

#[test]
fn p2_4_control_char_redaction_and_all_tiers_degraded_alignment() {
    // 1. Sing-box group options reject control chars
    let bad_sb = r#"{
        "outbounds": [
            { "type": "urltest", "tag": "Auto", "outbounds": ["N1"], "url": "http://cp.cloudflare.com\r\nX:1" },
            { "type": "trojan", "tag": "N1", "server": "198.51.100.1", "server_port": 443, "password": "pw" }
        ]
    }"#;
    assert!(parse_singbox_json_report(bad_sb).is_err());

    // 2. Surge [Proxy Group] and [Rule] reject control chars
    let bad_surge_grp = "[Proxy]\nN1 = ss, 198.51.100.1, 443, aes-256-gcm, pw\n[Proxy Group]\nG1 = select, N1, url=http://a.test/\x07bad\n";
    assert!(parse_surge_conf(bad_surge_grp).is_err());
    let bad_surge_rule = "[Proxy]\nN1 = ss, 198.51.100.1, 443, aes-256-gcm, pw\n[Rule]\nDOMAIN-SUFFIX,bad\x1f.com,N1\n";
    assert!(parse_surge_conf(bad_surge_rule).is_err());

    // 3. Sensitive transport option keys redacted in both OutboundNodeView and Debug
    let mut opts = BTreeMap::new();
    opts.insert("obfs_password".into(), "SECRET_OBFS_PW_1".into());
    opts.insert("salamander_password".into(), "SECRET_SALAMANDER_2".into());
    opts.insert(
        "ws_header_authorization".into(),
        "Bearer SECRET_BEARER_3".into(),
    );
    opts.insert("sni".into(), "edge.example.com".into());
    for k in [
        "obfs_password",
        "obfs-password",
        "salamander_password",
        "ws_header_authorization",
        "ws-header-authorization",
    ] {
        assert!(
            is_sensitive_transport_option_key(k),
            "key {k} must be sensitive"
        );
    }
    let node = OutboundNode::new(
        "Hy2-Obfs",
        OutboundProtocol::Hysteria2,
        "198.51.100.9",
        443,
        Some("MAIN_PW".into()),
        opts,
    );
    let view_json = serde_json::to_string(&node.to_redacted_view()).unwrap();
    let dbg_str = format!("{node:?}");
    for secret in [
        "SECRET_OBFS_PW_1",
        "SECRET_SALAMANDER_2",
        "SECRET_BEARER_3",
        "MAIN_PW",
    ] {
        assert!(!view_json.contains(secret), "view leaked {secret}");
        assert!(!dbg_str.contains(secret), "debug leaked {secret}");
    }
    assert!(view_json.contains("edge.example.com"));

    // 4. ProtocolLadderStatusView.all_tiers_degraded aligns with selection when only populated tiers cool down
    let ladder = ProtocolLadder::new();
    let scorer = AdaptiveNodeScorer::new();
    let only_quic = vec![mk_node("Only-Hy2", OutboundProtocol::Hysteria2, &[])];
    let t0 = Instant::now();
    ladder.record_signal_at(
        "partial",
        ProtocolTier::QuicHighThroughput,
        LadderFailureSignal::QuicBlocked,
        t0,
    );
    let snap = ladder.status_snapshot_at(
        "partial",
        None,
        Some(OutagePolicy::FallbackDefault),
        &only_quic,
        &scorer,
        None,
        t0 + Duration::from_secs(1),
    );
    assert!(matches!(
        snap.selection,
        LadderSelectionOutcome::Selected {
            all_tiers_degraded: true,
            ..
        }
    ));
    assert!(
        snap.all_tiers_degraded,
        "top-level all_tiers_degraded must align with selection.all_tiers_degraded"
    );
    assert!(snap.degraded);
}
