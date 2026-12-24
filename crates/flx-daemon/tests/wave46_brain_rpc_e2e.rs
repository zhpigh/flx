//! Wave 46 zero-mock live UDS daemon E2E tests for all 6 `brain.*` RPC methods:
//! `brain.route_model`, `brain.lease.issue`, `brain.lease.revoke`, `brain.lease.verify`,
//! `brain.device.revoke`, and `brain.sync.status`.

use std::time::Duration;

use flx_core::{Actor, BrainDeviceKind, OutagePolicy, OutboundGroupSpec, OutboundGroupStrategy};
use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use flx_i18n::ResponseCode;
use flx_mesh::{OriCrdtDelta, OriSyncError};
use serde_json::{Value, json};

async fn spawn_test_daemon() -> (flx_daemon::DaemonHandle, DaemonClient, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "flx-w46-daemon-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("flx.sock");
    let tok_file = dir.join("flx.token");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok_file.clone(),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let token = std::fs::read_to_string(&tok_file)
        .unwrap()
        .trim()
        .to_string();
    let client = DaemonClient::new(sock.to_str().unwrap(), token, Some("en-US".into()));
    (handle, client, dir)
}

#[tokio::test]
async fn wave46_brain_rpc_full_lifecycle_security_and_negative_controls() {
    let (handle, client, dir) = spawn_test_daemon().await;

    // 1. Seed a Sing-box node & StrictHold outbound group so brain.route_model exercises real pool.
    let imp = client
        .call(
            "nodes.import",
            json!({
                "payload": r#"{"outbounds":[{"type":"hysteria2","tag":"US-Hy2","server":"198.51.100.10","server_port":443,"password":"pw"}]}"#,
                "actor_kind": "human",
                "actor_id": "owner"
            }),
        )
        .await;
    assert_eq!(imp.code, ResponseCode::Ok);

    handle
        .runtime
        .wave31
        .groups
        .write()
        .await
        .upsert_group(OutboundGroupSpec {
            group_id: "overseas-ai".into(),
            name: "Overseas AI".into(),
            enabled: true,
            node_ids: vec!["US-Hy2".into()],
            strategy: OutboundGroupStrategy::Fastest,
            outage_policy: OutagePolicy::StrictHold,
            bindings: Vec::new(),
        })
        .unwrap();

    // 2. brain.route_model: CN direct vs overseas flx + deny_unknown + trim + untrusted taint guard.
    let r_cn = client
        .call(
            "brain.route_model",
            json!({ "model": "deepseek-r1", "endpoint": "https://api.deepseek.com/v1" }),
        )
        .await;
    assert_eq!(r_cn.code, ResponseCode::Ok);
    assert_eq!(r_cn.facts["decision"]["target"], "direct");
    assert_eq!(r_cn.facts["decision"]["region"], "domestic_cn");

    let r_us = client
        .call(
            "brain.route_model",
            json!({ "model": "claude-sonnet-4-5", "outbound_group_id": "overseas-ai" }),
        )
        .await;
    assert_eq!(r_us.code, ResponseCode::Ok);
    assert_eq!(r_us.facts["decision"]["target"], "flx_proxy");
    assert_eq!(r_us.facts["decision"]["selected_outbound"], "US-Hy2");
    assert_eq!(r_us.facts["decision"]["strict_hold_enforced"], true);

    // Unknown param key rejected (deny_unknown)
    let r_unk = client
        .call(
            "brain.route_model",
            json!({ "model": "gpt-4o", "injected": true }),
        )
        .await;
    assert_eq!(r_unk.code, ResponseCode::InvalidArgument);

    // Untrimmed model rejected
    let r_trim = client
        .call("brain.route_model", json!({ "model": " gpt-4o " }))
        .await;
    assert_eq!(r_trim.code, ResponseCode::InvalidArgument);

    // Untrusted external caller rejected (taint guard)
    let r_taint = client
        .call(
            "brain.route_model",
            json!({ "model": "gpt-4o", "trust": "untrusted_external" }),
        )
        .await;
    assert_eq!(r_taint.code, ResponseCode::Unauthorized);

    // 3. brain.lease.issue: AI actor rejected (human-only), untrusted rejected (taint-guarded).
    let ai_issue = client
        .call(
            "brain.lease.issue",
            json!({
                "actor_kind": "ai",
                "actor_id": "agent",
                "kind": "pure_inference_sandbox",
                "subject_id": "guest-1",
                "allowed_models": ["qwen-max"],
                "max_calls": 3,
                "ttl_secs": 120
            }),
        )
        .await;
    assert_eq!(ai_issue.code, ResponseCode::Unauthorized);

    // Pure-inference sandbox rejects pure_inference_no_tools=false
    let bad_sb = client
        .call(
            "brain.lease.issue",
            json!({
                "actor_kind": "human",
                "actor_id": "owner",
                "kind": "pure_inference_sandbox",
                "subject_id": "guest-1",
                "allowed_models": ["qwen-max"],
                "max_calls": 3,
                "ttl_secs": 120,
                "pure_inference_no_tools": false
            }),
        )
        .await;
    assert_eq!(bad_sb.code, ResponseCode::Unauthorized);
    assert_eq!(
        bad_sb.facts["brain_error_code"],
        "brain_sandbox_tool_escalation_denied"
    );

    // Issue valid pure-inference sandbox lease
    let issued = client
        .call(
            "brain.lease.issue",
            json!({
                "actor_kind": "human",
                "actor_id": "owner",
                "kind": "pure_inference_sandbox",
                "subject_id": "guest-1",
                "allowed_models": ["qwen-max"],
                "max_calls": 2,
                "ttl_secs": 120
            }),
        )
        .await;
    assert_eq!(issued.code, ResponseCode::Ok);
    let tok = issued.facts["token"].as_str().unwrap().to_string();
    let lease_id = issued.facts["lease"]["lease_id"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(issued.facts["lease"]["pure_inference_no_tools"], true);
    assert_eq!(issued.facts["lease"]["zero_key_only"], true);

    // Audit trail MUST NEVER leak the raw bearer token
    let audit = client.call("audit.list", json!({})).await;
    let audit_str = serde_json::to_string(&audit.facts).unwrap();
    assert!(!audit_str.contains(&tok));

    // Verify tool escalation & raw-key request fail closed
    let esc = client
        .call(
            "brain.lease.verify",
            json!({ "token": tok, "model": "qwen-max", "request_shell": true }),
        )
        .await;
    assert_eq!(esc.code, ResponseCode::Unauthorized);
    assert_eq!(
        esc.facts["brain_error_code"],
        "brain_sandbox_tool_escalation_denied"
    );

    let key_req = client
        .call(
            "brain.lease.verify",
            json!({ "token": tok, "model": "qwen-max", "request_raw_key": true }),
        )
        .await;
    assert_eq!(key_req.code, ResponseCode::Unauthorized);
    assert_eq!(
        key_req.facts["brain_error_code"],
        "brain_key_exposure_forbidden"
    );

    // Valid verify consumes 1 call, then manual revoke invalidates immediately.
    let v1 = client
        .call(
            "brain.lease.verify",
            json!({ "token": tok, "model": "qwen-max" }),
        )
        .await;
    assert_eq!(v1.code, ResponseCode::Ok);
    assert_eq!(v1.facts["verification"]["remaining_calls"], 1);

    let rev = client
        .call(
            "brain.lease.revoke",
            json!({
                "actor_kind": "human",
                "actor_id": "owner",
                "lease_id": lease_id,
                "reason": "done"
            }),
        )
        .await;
    assert_eq!(rev.code, ResponseCode::Ok);

    let v_after = client
        .call(
            "brain.lease.verify",
            json!({ "token": tok, "model": "qwen-max" }),
        )
        .await;
    assert_eq!(v_after.code, ResponseCode::Unauthorized);
    assert_eq!(v_after.facts["brain_error_code"], "brain_lease_revoked");

    // 4. Private Bot Bridge SSRF rejection via RPC
    let ssrf_issue = client
        .call(
            "brain.lease.issue",
            json!({
                "actor_kind": "human",
                "actor_id": "owner",
                "kind": "private_bot_bridge",
                "subject_id": "bot-friend",
                "allowed_targets": ["http://169.254.169.254/latest/meta-data/"],
                "max_calls": 5,
                "ttl_secs": 120
            }),
        )
        .await;
    assert_eq!(ssrf_issue.code, ResponseCode::InvalidArgument);
    assert_eq!(
        ssrf_issue.facts["brain_error_code"],
        "brain_bot_target_ssrf_blocked"
    );

    // 5. Wearable relay + parent device revocation cascade + OriSyncChannel epoch rotation
    {
        let mut g = handle.runtime.brain.inner.write().await;
        let owner = Actor::Human("owner".into());
        g.sync
            .register_device("phone-lost", BrainDeviceKind::Primary, None, &owner)
            .unwrap();
        g.sync
            .register_device(
                "watch-child",
                BrainDeviceKind::Wearable,
                Some("phone-lost"),
                &owner,
            )
            .unwrap();
    }
    let w_lease = client
        .call(
            "brain.lease.issue",
            json!({
                "actor_kind": "human",
                "actor_id": "owner",
                "kind": "wearable_relay",
                "subject_id": "watch-user",
                "device_id": "watch-child",
                "parent_device_id": "phone-lost",
                "allowed_models": ["gpt-4o-mini"],
                "max_calls": 5,
                "ttl_secs": 300
            }),
        )
        .await;
    assert_eq!(w_lease.code, ResponseCode::Ok);
    let w_tok = w_lease.facts["token"].as_str().unwrap().to_string();
    let w_lid = w_lease.facts["lease"]["lease_id"]
        .as_str()
        .unwrap()
        .to_string();

    let stale_epoch1_frame = {
        let mut g = handle.runtime.brain.inner.write().await;
        g.ori_channel
            .seal_delta(&OriCrdtDelta {
                owner_actor: "human:owner".into(),
                entries: Vec::new(),
            })
            .unwrap()
    };
    assert_eq!(stale_epoch1_frame.epoch, 1);

    let d_rev = client
        .call(
            "brain.device.revoke",
            json!({
                "actor_kind": "human",
                "actor_id": "owner",
                "device_id": "phone-lost",
                "reason": "lost_phone"
            }),
        )
        .await;
    assert_eq!(d_rev.code, ResponseCode::Ok);
    assert_eq!(d_rev.facts["receipt"]["new_epoch"], 2);
    assert_eq!(
        d_rev.facts["receipt"]["cascaded_wearables"],
        json!(["watch-child"])
    );
    assert_eq!(d_rev.facts["revoked_lease_ids"], json!([w_lid]));
    assert_eq!(d_rev.facts["ori_crdt_epoch"], 2);

    // P0-1: epoch-1 frame sealed before brain.device.revoke MUST fail with StaleEpoch immediately.
    {
        let mut g = handle.runtime.brain.inner.write().await;
        assert_eq!(
            g.ori_channel.open_frame(&stale_epoch1_frame).unwrap_err(),
            OriSyncError::StaleEpoch
        );
    }

    // Wearable relay token fails immediately after parent revocation
    let w_after = client
        .call(
            "brain.lease.verify",
            json!({ "token": w_tok, "model": "gpt-4o-mini" }),
        )
        .await;
    assert_eq!(w_after.code, ResponseCode::Unauthorized);

    // 6. brain.sync.status reflects epoch 2 and revoked devices
    let st = client.call("brain.sync.status", json!({})).await;
    assert_eq!(st.code, ResponseCode::Ok);
    assert_eq!(st.facts["sync"]["schema_version"], "sovereign.brain.v1");
    assert_eq!(st.facts["sync"]["sync_epoch"], 2);
    assert_eq!(st.facts["sync"]["revoked_devices"], 2);
    assert_eq!(st.facts["ori_crdt_epoch"], 2);
    assert_eq!(st.facts["ori_crdt_stats"]["stale_epochs_rejected"], 1);
    let _ = Value::Null;

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
