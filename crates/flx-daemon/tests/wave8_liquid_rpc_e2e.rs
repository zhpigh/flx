//! Wave 8A Daemon UDS JSON-RPC 2.0 E2E tests for:
//! - `liquid.status`, `liquid.route`, `liquid.policy` (L-010/L-011/L-014, human preemption, audit)
//! - `pair.create`, `pair.inspect` (strict L-013/L-014 domain separation: zero plaintext token or wire_auth in audit)

use std::time::Duration;

use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use flx_i18n::ResponseCode;
use flx_mesh::pairing::derive_wire_auth;
use flx_mesh::{EgressTruth, LinkMetrics, LiquidMedium, UpstreamProxyCandidate, encode_hex};
use serde_json::json;

fn temp_daemon_config(name: &str) -> DaemonConfig {
    let dir = std::env::temp_dir().join(format!("flx-w8a-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    DaemonConfig {
        socket_path: dir.join("flx.sock"),
        token_file: dir.join("flx.token"),
        profile_path: None,
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(3600),
        mixed_listen_addr: None,
    }
}

#[tokio::test]
async fn wave8_liquid_rpc_status_route_policy_and_preemption_e2e() {
    let cfg = temp_daemon_config("liquid-rpc");
    let handle = start_daemon(cfg).await.unwrap();
    let client = DaemonClient::new(&handle.socket_path, handle.token.clone(), Some("en".into()));

    // 1. liquid.status returns verified local egress snapshot
    let st = client.call("liquid.status", json!({})).await;
    assert_eq!(st.code, ResponseCode::Ok);
    assert_eq!(st.facts["liquid"]["share_egress"], "auto");
    assert_eq!(st.facts["liquid"]["end_state_truth"], "verified");
    assert_eq!(st.facts["liquid"]["paired_nodes_count"], 1);

    // 2. liquid.route succeeds for canonical targets & QoS classes
    let r = client
        .call(
            "liquid.route",
            json!({ "target": "github.com", "qos_class": "ControlTunnel" }),
        )
        .await;
    assert_eq!(r.code, ResponseCode::Ok);
    assert_eq!(r.facts["decision"]["target"], "github.com");
    assert_eq!(r.facts["decision"]["qos_class"], "control_tunnel");
    assert_eq!(r.facts["decision"]["selected_kind"], "local_direct");
    assert_eq!(r.facts["decision"]["end_state_truth"], "verified");

    // 3. liquid.route fail-closes on control chars (L-011/L-014) and bad qos_class (L-010)
    for bad_target in [
        "\r\ngithub.com",
        "https://user\0@github.com",
        " github.com ",
        "\u{2028}github.com",
    ] {
        let err = client
            .call("liquid.route", json!({ "target": bad_target }))
            .await;
        assert_eq!(
            err.code,
            ResponseCode::InvalidArgument,
            "target={bad_target:?}"
        );
    }
    let bad_qos = client
        .call(
            "liquid.route",
            json!({ "target": "github.com", "qos_class": "nonexistent_lane" }),
        )
        .await;
    assert_eq!(bad_qos.code, ResponseCode::InvalidArgument);
    let non_str_qos = client
        .call(
            "liquid.route",
            json!({ "target": "github.com", "qos_class": 42 }),
        )
        .await;
    assert_eq!(non_str_qos.code, ResponseCode::InvalidArgument);

    // 4. liquid.policy rejects UntrustedExternal (L-010) and Anti-Self-Lockout pins for AI
    let tainted = client
        .call(
            "liquid.policy",
            json!({
                "share_egress": "off",
                "actor_kind": "ai",
                "actor_id": "ext-agent",
                "trust": "untrusted_external"
            }),
        )
        .await;
    assert_eq!(tainted.code, ResponseCode::Unauthorized);

    let ai_pinned_llm = client
        .call(
            "liquid.policy",
            json!({
                "pin_target": "api.openai.com",
                "pin_peer_id": "local",
                "actor_kind": "ai",
                "actor_id": "agent-1"
            }),
        )
        .await;
    assert_eq!(ai_pinned_llm.code, ResponseCode::PinnedByAntiSelfLockout);
    // Atomic check: failed pin MUST NOT have mutated share_egress!
    let st_after_fail = client.call("liquid.status", json!({})).await;
    assert_eq!(st_after_fail.facts["liquid"]["share_egress"], "auto");

    // 5. AI sets TTL pin -> human.preempt clears it in 0ms -> Human pin blocks AI override
    let ai_pin = client
        .call(
            "liquid.policy",
            json!({
                "pin_target": "api.example.org",
                "pin_peer_id": "local",
                "ttl_secs": 120,
                "actor_kind": "ai",
                "actor_id": "agent-1",
                "client_plane": "ori"
            }),
        )
        .await;
    assert_eq!(ai_pin.code, ResponseCode::Ok);
    assert_eq!(ai_pin.facts["liquid"]["active_pins_count"], 1);

    let preempt = client
        .call("human.preempt", json!({ "actor_id": "owner" }))
        .await;
    assert_eq!(preempt.code, ResponseCode::Ok);
    assert_eq!(preempt.facts["preempted_liquid_pins"], 1);

    let human_pol = client
        .call(
            "liquid.policy",
            json!({
                "share_egress": "always",
                "pin_target": "api.example.org",
                "pin_peer_id": "local",
                "actor_kind": "human",
                "actor_id": "owner"
            }),
        )
        .await;
    assert_eq!(human_pol.code, ResponseCode::Ok);
    assert_eq!(human_pol.facts["liquid"]["share_egress"], "always");

    let ai_override = client
        .call(
            "liquid.policy",
            json!({
                "pin_target": "API.EXAMPLE.ORG",
                "pin_peer_id": "local",
                "actor_kind": "ai",
                "actor_id": "agent-1"
            }),
        )
        .await;
    assert_eq!(ai_override.code, ResponseCode::Unauthorized);

    // P1-3(c): AI actor MUST NEVER mutate permanent share_egress sovereignty policy
    let ai_share = client
        .call(
            "liquid.policy",
            json!({
                "share_egress": "off",
                "actor_kind": "ai",
                "actor_id": "agent-1",
                "trust": "trusted_user"
            }),
        )
        .await;
    assert_eq!(ai_share.code, ResponseCode::Unauthorized);
    assert_eq!(
        client.call("liquid.status", json!({})).await.facts["liquid"]["share_egress"],
        "always"
    );

    // P1-3(b): Strict atomicity — failing clear_pin on Human pin MUST NOT leak pin_target mutation!
    let atomic_fail = client
        .call(
            "liquid.policy",
            json!({
                "pin_target": "brand-new.example",
                "pin_peer_id": "local",
                "clear_pin_target": "API.EXAMPLE.ORG",
                "actor_kind": "ai",
                "actor_id": "agent-1"
            }),
        )
        .await;
    assert_eq!(atomic_fail.code, ResponseCode::Unauthorized);
    assert_eq!(
        client.call("liquid.status", json!({})).await.facts["liquid"]["active_pins_count"],
        1,
        "partial pin_target mutation leaked after UNAUTHORIZED clear_pin_target"
    );

    // P1-3(d): AntiSelfLockoutPins force PinnedBypass in daemon liquid.route
    for pinned in ["127.0.0.1", "::1", "localhost", "api.openai.com"] {
        let p_route = client
            .call("liquid.route", json!({ "target": pinned }))
            .await;
        assert_eq!(p_route.code, ResponseCode::Ok);
        assert_eq!(p_route.facts["decision"]["selected_kind"], "pinned_bypass");
        assert_eq!(
            p_route.facts["decision"]["reason_code"],
            "anti_self_lockout_pinned_bypass"
        );
    }

    // P2-4: Stale upstreams no longer in ControlPlane are purged on liquid.route
    handle
        .runtime
        .mesh
        .write()
        .await
        .liquid
        .upsert_upstream(UpstreamProxyCandidate {
            name: "Stale-Deleted-Node".into(),
            region_tags: vec![],
            metrics: LinkMetrics::new(5, 1, 0, 100_000, LiquidMedium::LanDirect, 100),
            truth: EgressTruth::Verified,
            target_metrics: vec![],
        });
    let after_sync = client
        .call("liquid.route", json!({ "target": "github.com" }))
        .await;
    let alts_str =
        serde_json::to_string(&after_sync.facts["decision"]["alternatives_considered"]).unwrap();
    assert!(
        !alts_str.contains("Stale-Deleted-Node"),
        "stale upstream was not purged: {alts_str}"
    );

    let audit = client.call("audit.list", json!({})).await;
    let entries = audit.facts["entries"].as_array().unwrap();
    assert!(entries.iter().any(|e| e["stage"] == "liquid_policy"));

    handle.shutdown().await;
}

#[tokio::test]
async fn wave8_pair_rpc_domain_separation_and_zero_audit_plaintext_e2e() {
    let cfg = temp_daemon_config("pair-rpc");
    let handle = start_daemon(cfg).await.unwrap();
    let client = DaemonClient::new(&handle.socket_path, handle.token.clone(), Some("en".into()));

    // 1. UntrustedExternal cannot mint pairing URIs (L-010)
    let tainted = client
        .call(
            "pair.create",
            json!({
                "relay_url": "https://relay.example.com",
                "ttl_secs": 120,
                "actor_kind": "ai",
                "trust": "untrusted_external"
            }),
        )
        .await;
    assert_eq!(tainted.code, ResponseCode::Unauthorized);

    // 2. Control characters in relay_url are rejected
    let bad_url = client
        .call(
            "pair.create",
            json!({ "relay_url": "https://relay.example.com\r\n", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(bad_url.code, ResponseCode::InvalidArgument);

    // 3. Create & inspect pairing URI; verify audit log contains fingerprint ONLY (zero plaintext / wire_auth)
    let created = client
        .call(
            "pair.create",
            json!({
                "relay_url": "https://relay.example.com",
                "ttl_secs": 180,
                "actor_kind": "human",
                "actor_id": "owner"
            }),
        )
        .await;
    assert_eq!(created.code, ResponseCode::Ok);
    let uri = created.facts["uri"].as_str().unwrap();
    let fp = created.facts["token_fingerprint_sha256"].as_str().unwrap();
    assert!(uri.starts_with("flx://pair?relay="));
    assert_eq!(created.facts["zero_audit_plaintext"], true);
    assert_eq!(created.facts["auth_domain_separated"], true);

    let raw_token = uri
        .split('&')
        .find_map(|kv| kv.strip_prefix("token="))
        .expect("raw token in pairing uri");
    let wire_auth = encode_hex(&derive_wire_auth(raw_token.as_bytes()));
    assert_ne!(fp, wire_auth);

    let inspected = client.call("pair.inspect", json!({ "uri": uri })).await;
    assert_eq!(inspected.code, ResponseCode::Ok);
    assert_eq!(inspected.facts["valid"], true);
    assert_eq!(inspected.facts["token_fingerprint_sha256"], fp);
    assert!(
        !serde_json::to_string(&inspected)
            .unwrap()
            .contains(raw_token)
    );
    assert!(
        !serde_json::to_string(&inspected)
            .unwrap()
            .contains(&wire_auth)
    );

    let audit = client.call("audit.list", json!({})).await;
    let audit_str = serde_json::to_string(&audit).unwrap();
    assert!(
        audit_str.contains(fp),
        "audit must record token_fingerprint"
    );
    assert!(
        !audit_str.contains(raw_token),
        "audit MUST NOT leak raw pairing token"
    );
    assert!(
        !audit_str.contains("flx://pair?"),
        "audit MUST NOT leak plaintext URI"
    );
    assert!(
        !audit_str.contains(&wire_auth),
        "audit MUST NOT leak wire_auth"
    );

    handle.shutdown().await;
}
