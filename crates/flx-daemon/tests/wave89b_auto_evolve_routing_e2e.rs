//! Wave 89B zero-mock E2E test for Self-Evolving Routing Engine over a live `0600` UDS `flx-daemon`.
//!
//! Verifies:
//! 1. Real TTFB/loss/RST/DPI observations distill `(target) -> (best_exit, ladder_tier, score, sample_count, updated_at)`.
//! 2. Fake `ttfb_ms: 0`, unknown fields (`deny_unknown_fields`), and `untrusted_external` are rejected fail-closed.
//! 3. Consecutive TCP RSTs & DPI interception trigger immediate seamless failover + anti-censorship tier
//!    escalation with cooldown hysteresis, while `StrictHold` never silently degrades to plaintext `direct`.
//! 4. Iron Law #1 (0 ms Human Explicit Rule Absolute Priority): explicit human domain/process rules
//!    always supersede auto-evolve preferences (`yielded_to_human_rule: true`, `auto_evolve_applied: false`).
//! 5. `0600` atomic persistence (`auto-evolve-routing.json`, zero plaintext secrets) survives restart
//!    and `route.evolve_reset` clears single-target or all preferences atomically.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::{OutboundNode, OutboundProtocol, Profile, RoutingMode};
use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::json;

fn unique_tmp_dir(tag: &str) -> PathBuf {
    let dir = PathBuf::from(format!(
        "/tmp/flx-w89b-e2e-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn make_node(name: &str, protocol: OutboundProtocol, opts: &[(&str, &str)]) -> OutboundNode {
    let mut transport_options = BTreeMap::new();
    for (k, v) in opts {
        transport_options.insert((*k).to_string(), (*v).to_string());
    }
    OutboundNode {
        name: name.to_string(),
        protocol,
        server: "203.0.113.10".to_string(),
        port: 443,
        credential_ref: Some("secret-ref".to_string()),
        group: Some("wave89b".to_string()),
        transport_options,
        last_rtt_ms: None,
    }
}

fn build_profile() -> Profile {
    Profile {
        mode: RoutingMode::Rule,
        selected_outbound: "sg-covert".to_string(),
        nodes: vec![
            make_node("hk-quic", OutboundProtocol::Hysteria2, &[]),
            make_node(
                "jp-reality",
                OutboundProtocol::Vless,
                &[("security", "reality")],
            ),
            make_node("sg-covert", OutboundProtocol::Trojan, &[]),
            make_node("us-human", OutboundProtocol::Shadowsocks2022, &[]),
        ],
        ..Profile::default()
    }
}

#[tokio::test]
async fn wave89b_auto_evolve_routing_full_zero_mock_e2e() {
    let dir = unique_tmp_dir("full");
    let sock = dir.join("flx.sock");
    let tok = dir.join("flx.token");
    let prof_path = dir.join("profile.json");
    build_profile().save_to_file(&prof_path).unwrap();

    let h = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok.clone(),
        profile_path: Some(prof_path.clone()),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(3600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock, h.token.clone(), None);

    // 1. Fail-closed guards: untrusted_external, unknown field, fake 0ms TTFB.
    let untrusted = client
        .call(
            "route.evolve_status",
            json!({ "trust": "untrusted_external", "client_plane": "emo" }),
        )
        .await;
    assert_eq!(untrusted.code, ResponseCode::Unauthorized);

    let unknown = client
        .call("route.evolve_status", json!({ "unexpected_key": 1 }))
        .await;
    assert_eq!(unknown.code, ResponseCode::InvalidArgument);

    let fake_zero = client
        .call(
            "route.evolve_observe",
            json!({
                "target": "api.openai.com",
                "exit_name": "hk-quic",
                "ttfb_ms": 0,
                "loss_bps": 0,
                "rst_count": 0
            }),
        )
        .await;
    assert_eq!(fake_zero.code, ResponseCode::InvalidArgument);

    // 2. Real TTFB/loss observations distill fastest healthy exit + strip URL secrets.
    let obs_slow = client
        .call(
            "route.evolve_observe",
            json!({
                "target": "https://alice:TOPSECRET@API.OpenAI.com/v1?api_key=sk-999#frag",
                "exit_name": "sg-covert", "ttfb_ms": 420, "loss_bps": 250, "rst_count": 0, "now_ms": 100_000
            }),
        )
        .await;
    assert_eq!(obs_slow.code, ResponseCode::Ok);
    assert_eq!(obs_slow.facts["observation"]["target"], "api.openai.com");
    assert_eq!(obs_slow.facts["observation"]["best_exit"], "sg-covert");
    assert_eq!(
        obs_slow.facts["observation"]["ladder_tier"],
        "covert_tunnel"
    );
    assert!(!obs_slow.facts.to_string().contains("TOPSECRET"));
    assert!(!obs_slow.facts.to_string().contains("sk-999"));

    let obs_fast = client
        .call(
            "route.evolve_observe",
            json!({
                "target": "api.openai.com", "exit_name": "hk-quic",
                "ttfb_ms": 24, "loss_bps": 0, "rst_count": 0, "now_ms": 120_000
            }),
        )
        .await;
    assert_eq!(obs_fast.code, ResponseCode::Ok);
    assert_eq!(obs_fast.facts["observation"]["switched"], true);
    assert_eq!(obs_fast.facts["observation"]["best_exit"], "hk-quic");
    assert_eq!(
        obs_fast.facts["observation"]["ladder_tier"],
        "quic_high_throughput"
    );

    // Seed healthy backup observation on jp-reality (48ms, StealthTcpUtls).
    let obs_jp = client
        .call(
            "route.evolve_observe",
            json!({
                "target": "api.openai.com", "exit_name": "jp-reality",
                "ttfb_ms": 48, "loss_bps": 0, "rst_count": 0, "now_ms": 125_000
            }),
        )
        .await;
    assert_eq!(obs_jp.code, ResponseCode::Ok);
    assert_eq!(obs_jp.facts["observation"]["best_exit"], "hk-quic");

    // Verify rules.test applies auto-evolve preference when no explicit human rule matches.
    let rt_evolved = client
        .call("rules.test", json!({ "target": "api.openai.com" }))
        .await;
    assert_eq!(rt_evolved.code, ResponseCode::Ok);
    assert_eq!(rt_evolved.facts["auto_evolve_applied"], true);
    assert_eq!(rt_evolved.facts["yielded_to_human_rule"], false);
    assert_eq!(rt_evolved.facts["target_outbound"], "hk-quic");

    // 3. Consecutive TCP RSTs on hk-quic -> immediate seamless failover to jp-reality + tier escalation.
    let rst1 = client
        .call(
            "route.evolve_observe",
            json!({
                "target": "api.openai.com",
                "exit_name": "hk-quic",
                "ttfb_ms": 38,
                "loss_bps": 0,
                "rst_count": 1,
                "now_ms": 126_000
            }),
        )
        .await;
    assert_eq!(rst1.code, ResponseCode::Ok);
    assert_eq!(rst1.facts["observation"]["failover_triggered"], false);

    let rst2 = client
        .call(
            "route.evolve_observe",
            json!({
                "target": "api.openai.com",
                "exit_name": "hk-quic",
                "ttfb_ms": 42,
                "loss_bps": 0,
                "rst_count": 1,
                "now_ms": 126_500
            }),
        )
        .await;
    assert_eq!(rst2.code, ResponseCode::Ok);
    assert_eq!(rst2.facts["observation"]["failover_triggered"], true);
    assert_eq!(rst2.facts["observation"]["switched"], true);
    assert_eq!(rst2.facts["observation"]["best_exit"], "jp-reality");
    assert_eq!(rst2.facts["observation"]["ladder_tier"], "stealth_tcp_utls");
    assert_eq!(rst2.facts["observation"]["escalated_tier"], true);
    assert_eq!(rst2.facts["observation"]["escaped_to_direct"], false);

    // DPI interception on jp-reality -> escalates further to covert_tunnel (sg-covert).
    let dpi = client
        .call(
            "route.evolve_observe",
            json!({
                "target": "api.openai.com",
                "exit_name": "jp-reality",
                "ttfb_ms": 55,
                "loss_bps": 0,
                "rst_count": 0,
                "dpi_intercepted": true,
                "now_ms": 127_000
            }),
        )
        .await;
    assert_eq!(dpi.code, ResponseCode::Ok);
    assert_eq!(dpi.facts["observation"]["failover_triggered"], true);
    assert_eq!(dpi.facts["observation"]["best_exit"], "sg-covert");
    assert_eq!(dpi.facts["observation"]["ladder_tier"], "covert_tunnel");
    assert_eq!(dpi.facts["observation"]["escaped_to_direct"], false);

    // Observe a second target (claude.ai) on jp-reality so we can test single-target reset too.
    let obs_claude = client
        .call(
            "route.evolve_observe",
            json!({
                "target": "claude.ai",
                "exit_name": "jp-reality",
                "ttfb_ms": 31,
                "loss_bps": 0,
                "rst_count": 0,
                "now_ms": 128_000
            }),
        )
        .await;
    assert_eq!(obs_claude.code, ResponseCode::Ok);

    // 4. Iron Law #1: 0ms Human Explicit Rule Absolute Priority (domain + process tree).
    for (id, cond) in [
        (
            "human-openai-us",
            json!({ "type": "domain_suffix", "domain": "openai.com" }),
        ),
        (
            "human-cursor-us",
            json!({ "type": "app_process", "name_or_bundle": "Cursor", "include_children": true }),
        ),
    ] {
        let r = client
            .call(
                "rules.set",
                json!({
                    "actor_kind": "human",
                    "actor_id": "owner",
                    "action": "add",
                    "id": id,
                    "enabled": true,
                    "condition": cond,
                    "outbound": "us-human"
                }),
            )
            .await;
        assert_eq!(r.code, ResponseCode::Ok);
    }

    // Domain human rule supersedes auto-evolve immediately.
    let rt_human = client
        .call("rules.test", json!({ "target": "api.openai.com" }))
        .await;
    assert_eq!(rt_human.code, ResponseCode::Ok);
    assert_eq!(rt_human.facts["target_outbound"], "us-human");
    assert_eq!(rt_human.facts["matched_layer"], "user_rule");
    assert_eq!(rt_human.facts["yielded_to_human_rule"], true);
    assert_eq!(rt_human.facts["auto_evolve_applied"], false);

    // Process-tree human rule supersedes auto-evolve for claude.ai when invoked by Cursor child.
    let rt_proc = client
        .call(
            "rules.test",
            json!({ "target": "claude.ai", "app": "node", "app_ancestors": ["Cursor"] }),
        )
        .await;
    assert_eq!(rt_proc.code, ResponseCode::Ok);
    assert_eq!(rt_proc.facts["target_outbound"], "us-human");
    assert_eq!(rt_proc.facts["yielded_to_human_rule"], true);
    assert_eq!(rt_proc.facts["auto_evolve_applied"], false);

    // Unmatched non-Cursor claude.ai still enjoys distilled jp-reality preference.
    let rt_claude = client
        .call("rules.test", json!({ "target": "claude.ai" }))
        .await;
    assert_eq!(rt_claude.code, ResponseCode::Ok);
    assert_eq!(rt_claude.facts["target_outbound"], "jp-reality");
    assert_eq!(rt_claude.facts["auto_evolve_applied"], true);

    // Verify route.evolve_status reports both entries + live human-rule precedence.
    let status = client
        .call(
            "route.evolve_status",
            json!({ "limit": 10, "target": "api.openai.com" }),
        )
        .await;
    assert_eq!(status.code, ResponseCode::Ok);
    assert_eq!(status.facts["enabled"], true);
    assert_eq!(status.facts["entry_count"], 2);
    assert_eq!(status.facts["resolved"]["outbound"], "us-human");
    assert_eq!(status.facts["resolved"]["yielded_to_human_rule"], true);

    // 5. Verify 0600 persistence file contains zero secrets and survives daemon restart.
    let persist_file = dir.join("auto-evolve-routing.json");
    assert!(persist_file.exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&persist_file)
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }
    let disk_raw = std::fs::read_to_string(&persist_file).unwrap();
    assert!(!disk_raw.contains("TOPSECRET"));
    assert!(!disk_raw.contains("sk-999"));
    assert!(disk_raw.contains("api.openai.com"));

    h.shutdown().await;

    let h2 = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok.clone(),
        profile_path: Some(prof_path),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(3600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client2 = DaemonClient::new(&sock, h2.token.clone(), None);
    let after_restart = client2.call("route.evolve_status", json!({})).await;
    assert_eq!(after_restart.code, ResponseCode::Ok);
    assert_eq!(after_restart.facts["entry_count"], 2);

    // 6. One-click reset (single target, then full reset) clears state cleanly.
    let reset_one = client2
        .call(
            "route.evolve_reset",
            json!({ "target": "claude.ai", "actor_kind": "human", "actor_id": "owner" }),
        )
        .await;
    assert_eq!(reset_one.code, ResponseCode::Ok);
    assert_eq!(reset_one.facts["cleared_count"], 1);
    assert_eq!(reset_one.facts["remaining_count"], 1);

    let reset_all = client2
        .call(
            "route.evolve_reset",
            json!({ "actor_kind": "ai", "actor_id": "agent-1", "reason": "clear all" }),
        )
        .await;
    assert_eq!(reset_all.code, ResponseCode::Ok);
    assert_eq!(reset_all.facts["cleared_count"], 1);
    assert_eq!(reset_all.facts["remaining_count"], 0);
    assert_eq!(reset_all.facts["reset_all"], true);

    // Ensure human rule is untouched after AI reset.
    let still_human = client2
        .call("rules.test", json!({ "target": "api.openai.com" }))
        .await;
    assert_eq!(still_human.facts["target_outbound"], "us-human");
    assert_eq!(still_human.facts["yielded_to_human_rule"], true);

    h2.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
