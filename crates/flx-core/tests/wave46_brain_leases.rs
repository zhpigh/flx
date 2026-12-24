//! Wave 46 zero-mock negative-control regression suite for Capabilities 2, 3, and 4 (wearable relay):
//! Pure-inference zero-tool sandbox, zero-key API proxy (`[REDACTED]` Debug + `zeroize`),
//! expiry/quota/rate-limit/clock-rollback fail-closed, Private Bot SSRF/allowlist, and Wearable cascade.

use flx_core::{
    Actor, BrainDeviceKind, BrainLeaseKind, BrainLeaseManager, BrainLeaseSpec,
    BrainLeaseVerifyRequest, BrainSyncStore, UpstreamSecretSlot,
};

fn human() -> Actor {
    Actor::Human("owner".into())
}

#[test]
fn cap2_and_cap3_sandbox_zero_key_debug_redact_expiry_quota_rollback_and_ssrf() {
    let secret = [0x22u8; 32];
    let mut sync = BrainSyncStore::new("human:owner", "host-mac", &secret, 10_000).unwrap();
    sync.register_device("phone-1", BrainDeviceKind::Primary, None, &human())
        .unwrap();
    sync.register_device(
        "watch-1",
        BrainDeviceKind::Wearable,
        Some("phone-1"),
        &human(),
    )
    .unwrap();

    let mut mgr = BrainLeaseManager::new();
    let mut slot =
        UpstreamSecretSlot::new("slot-openai", "openai", "sk-proj-SUPERSECRET999").unwrap();
    let slot_dbg = format!("{slot:?}");
    assert!(slot_dbg.contains("[REDACTED]"));
    assert!(!slot_dbg.contains("sk-proj-SUPERSECRET999"));
    mgr.register_api_slot(slot.clone());
    assert!(slot.scrub());

    // 1. Pure-inference sandbox rejects pure_inference_no_tools=false at issuance.
    let bad_spec = BrainLeaseSpec {
        kind: BrainLeaseKind::PureInferenceSandbox,
        subject_id: "friend-bob".into(),
        device_id: None,
        parent_device_id: None,
        allowed_models: vec!["qwen2.5-72b".into()],
        allowed_targets: Vec::new(),
        max_calls: 2,
        ttl_secs: 60,
        rate_limit_per_min: Some(2),
        pure_inference_no_tools: Some(false),
        api_slot_id: None,
        circle_id: None,
    };
    assert_eq!(
        mgr.issue_lease_at(bad_spec, &human(), &sync, 10_000)
            .unwrap_err()
            .error_code(),
        "brain_sandbox_tool_escalation_denied"
    );

    // 2. Valid sandbox lease: Debug redaction, zeroize, anti-Pass-the-Hash, tool escalation block.
    let mut issued = mgr
        .issue_lease_at(
            BrainLeaseSpec {
                kind: BrainLeaseKind::PureInferenceSandbox,
                subject_id: "friend-bob".into(),
                device_id: None,
                parent_device_id: None,
                allowed_models: vec!["qwen2.5-72b".into()],
                allowed_targets: Vec::new(),
                max_calls: 2,
                ttl_secs: 60,
                rate_limit_per_min: Some(10),
                pure_inference_no_tools: None,
                api_slot_id: Some("slot-openai".into()),
                circle_id: None,
            },
            &human(),
            &sync,
            10_000,
        )
        .unwrap();
    assert!(issued.lease.pure_inference_no_tools);
    assert!(issued.lease.zero_key_only);
    let tok_dbg = format!("{:?}", issued.token);
    assert!(tok_dbg.contains("[REDACTED]"));
    assert!(!tok_dbg.contains(issued.token.as_str()));

    // Fingerprint passed as token MUST be rejected (anti-Pass-the-Hash L-013).
    assert_eq!(
        mgr.verify_and_consume_at(
            &issued.lease.token_fingerprint,
            &BrainLeaseVerifyRequest {
                model: Some("qwen2.5-72b".into()),
                consume: true,
                ..Default::default()
            },
            &sync,
            11_000,
        )
        .unwrap_err()
        .error_code(),
        "brain_invalid_lease_token"
    );

    // Tool / shell / filesystem / raw-key escalation all fail closed.
    for (tools, shell, fs, raw_key, expected) in [
        (
            true,
            false,
            false,
            false,
            "brain_sandbox_tool_escalation_denied",
        ),
        (
            false,
            true,
            false,
            false,
            "brain_sandbox_tool_escalation_denied",
        ),
        (
            false,
            false,
            true,
            false,
            "brain_sandbox_tool_escalation_denied",
        ),
        (false, false, false, true, "brain_key_exposure_forbidden"),
    ] {
        let err = mgr
            .verify_and_consume_at(
                issued.token.as_str(),
                &BrainLeaseVerifyRequest {
                    model: Some("qwen2.5-72b".into()),
                    request_tools: tools,
                    request_shell: shell,
                    request_filesystem: fs,
                    request_raw_key: raw_key,
                    consume: true,
                    ..Default::default()
                },
                &sync,
                11_000,
            )
            .unwrap_err();
        assert_eq!(err.error_code(), expected);
    }

    // Consume call 1 at 12_000, then wall-clock rollback at 11_500 MUST fail closed!
    let ok1 = mgr
        .verify_and_consume_at(
            issued.token.as_str(),
            &BrainLeaseVerifyRequest {
                model: Some("qwen2.5-72b".into()),
                consume: true,
                ..Default::default()
            },
            &sync,
            12_000,
        )
        .unwrap();
    assert_eq!(ok1.remaining_calls, 1);

    assert_eq!(
        mgr.verify_and_consume_at(
            issued.token.as_str(),
            &BrainLeaseVerifyRequest {
                model: Some("qwen2.5-72b".into()),
                consume: true,
                ..Default::default()
            },
            &sync,
            11_500,
        )
        .unwrap_err()
        .error_code(),
        "brain_clock_rollback_detected"
    );

    // Expiry check at issued_at(10_000) + 60_000 = 70_000 fails closed.
    assert_eq!(
        mgr.verify_and_consume_at(
            issued.token.as_str(),
            &BrainLeaseVerifyRequest {
                model: Some("qwen2.5-72b".into()),
                consume: true,
                ..Default::default()
            },
            &sync,
            70_000,
        )
        .unwrap_err()
        .error_code(),
        "brain_lease_expired"
    );

    // Exhaust quota (call 2 succeeds, call 3 fails with LeaseQuotaExhausted).
    let ok2 = mgr
        .verify_and_consume_at(
            issued.token.as_str(),
            &BrainLeaseVerifyRequest {
                model: Some("qwen2.5-72b".into()),
                consume: true,
                ..Default::default()
            },
            &sync,
            13_000,
        )
        .unwrap();
    assert_eq!(ok2.remaining_calls, 0);
    assert_eq!(
        mgr.verify_and_consume_at(
            issued.token.as_str(),
            &BrainLeaseVerifyRequest {
                model: Some("qwen2.5-72b".into()),
                consume: true,
                ..Default::default()
            },
            &sync,
            14_000,
        )
        .unwrap_err()
        .error_code(),
        "brain_lease_quota_exhausted"
    );
    assert!(issued.token.scrub());

    // 3. Private Bot Bridge: allowlist + per-lease rate limit.
    let bot = mgr
        .issue_lease_at(
            BrainLeaseSpec {
                kind: BrainLeaseKind::PrivateBotBridge,
                subject_id: "collab-bot".into(),
                device_id: None,
                parent_device_id: None,
                allowed_models: Vec::new(),
                allowed_targets: vec!["https://bot.example.com/hook".into()],
                max_calls: 10,
                ttl_secs: 300,
                rate_limit_per_min: Some(1),
                pure_inference_no_tools: None,
                api_slot_id: None,
                circle_id: None,
            },
            &human(),
            &sync,
            15_000,
        )
        .unwrap();
    assert_eq!(
        mgr.verify_and_consume_at(
            bot.token.as_str(),
            &BrainLeaseVerifyRequest {
                target_url: Some("https://evil.example.org/hook".into()),
                consume: true,
                ..Default::default()
            },
            &sync,
            15_100,
        )
        .unwrap_err()
        .error_code(),
        "brain_bot_target_not_allowed"
    );
    let bot_ok = mgr
        .verify_and_consume_at(
            bot.token.as_str(),
            &BrainLeaseVerifyRequest {
                target_url: Some("https://bot.example.com/v1/reply".into()),
                consume: true,
                ..Default::default()
            },
            &sync,
            15_200,
        )
        .unwrap();
    assert_eq!(
        bot_ok.canonical_bot_target.as_deref(),
        Some("bot.example.com")
    );
    assert_eq!(
        mgr.verify_and_consume_at(
            bot.token.as_str(),
            &BrainLeaseVerifyRequest {
                target_url: Some("https://bot.example.com/v1/reply".into()),
                consume: true,
                ..Default::default()
            },
            &sync,
            15_300,
        )
        .unwrap_err()
        .error_code(),
        "brain_rate_limit_exceeded"
    );

    // 4. Wearable zero-key multi-hop relay: parent offline -> fail-closed; parent revoke -> cascade!
    let watch_lease = mgr
        .issue_lease_at(
            BrainLeaseSpec {
                kind: BrainLeaseKind::WearableRelay,
                subject_id: "my-watch".into(),
                device_id: Some("watch-1".into()),
                parent_device_id: Some("phone-1".into()),
                allowed_models: vec!["gpt-4o-mini".into()],
                allowed_targets: Vec::new(),
                max_calls: 10,
                ttl_secs: 300,
                rate_limit_per_min: None,
                pure_inference_no_tools: None,
                api_slot_id: None,
                circle_id: None,
            },
            &human(),
            &sync,
            16_000,
        )
        .unwrap();
    let w_ok = mgr
        .verify_and_consume_at(
            watch_lease.token.as_str(),
            &BrainLeaseVerifyRequest {
                model: Some("gpt-4o-mini".into()),
                consume: true,
                ..Default::default()
            },
            &sync,
            16_100,
        )
        .unwrap();
    assert!(w_ok.wearable_relay.as_ref().unwrap().zero_key_enforced);

    sync.set_device_online("phone-1", false).unwrap();
    assert_eq!(
        mgr.verify_and_consume_at(
            watch_lease.token.as_str(),
            &BrainLeaseVerifyRequest {
                model: Some("gpt-4o-mini".into()),
                consume: true,
                ..Default::default()
            },
            &sync,
            16_200,
        )
        .unwrap_err()
        .error_code(),
        "brain_wearable_parent_unavailable"
    );
    let r = sync
        .revoke_device("phone-1", "lost_phone", &human())
        .unwrap();
    assert_eq!(r.cascaded_wearables, vec!["watch-1".to_string()]);
    assert_eq!(
        mgr.verify_and_consume_at(
            watch_lease.token.as_str(),
            &BrainLeaseVerifyRequest {
                model: Some("gpt-4o-mini".into()),
                consume: true,
                ..Default::default()
            },
            &sync,
            16_300,
        )
        .unwrap_err()
        .error_code(),
        "brain_device_revoked"
    );
}
