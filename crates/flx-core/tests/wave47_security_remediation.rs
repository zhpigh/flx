//! Wave 47 zero-mock negative-control regression suite covering P0-2, P1-1, P1-4, P2-1, P2-2,
//! and P2-4 across `BrainSyncStore`, `BrainLeaseManager`, and `canonicalize_public_bot_host`.

use flx_core::{
    Actor, BrainCrdtEntry, BrainDeviceKind, BrainHlc, BrainKeySlotEnvelope, BrainLeaseKind,
    BrainLeaseManager, BrainLeaseSpec, BrainLeaseToken, BrainLeaseVerifyRequest, BrainSyncPayload,
    BrainSyncStore, MAX_BRAIN_LEASES, MAX_BRAIN_SYNC_ENTRIES, UpstreamSecretSlot,
    validate_bot_target,
};

fn human() -> Actor {
    Actor::Human("owner".into())
}

fn base_spec(kind: BrainLeaseKind, subject_id: &str) -> BrainLeaseSpec {
    BrainLeaseSpec {
        kind,
        subject_id: subject_id.into(),
        device_id: None,
        parent_device_id: None,
        allowed_models: vec!["gpt-4o-mini".into()],
        allowed_targets: Vec::new(),
        max_calls: 5,
        ttl_secs: 60,
        rate_limit_per_min: None,
        pure_inference_no_tools: None,
        api_slot_id: None,
        circle_id: None,
    }
}

#[test]
fn p0_2_merge_remote_rejects_stale_key_epoch_wearable_deleted_bypass_case_and_partial_overflow() {
    let secret = [0x5Au8; 32];
    let mut store = BrainSyncStore::new("human:alice", "mac-host", &secret, 10_000).unwrap();
    store
        .register_device("ipad-pro", BrainDeviceKind::Primary, None, &human())
        .unwrap();
    store
        .register_device("iphone-lost", BrainDeviceKind::Primary, None, &human())
        .unwrap();
    store
        .register_device(
            "watch-1",
            BrainDeviceKind::Wearable,
            Some("ipad-pro"),
            &human(),
        )
        .unwrap();

    // Seed an epoch-1 encrypted key slot.
    let env_e1 = BrainKeySlotEnvelope::from_sealed(
        store.mac_key(),
        store.owner_actor(),
        "key_slot:openai:main",
        1,
        [0x11u8; 12],
        vec![0x22u8; 32],
    )
    .unwrap();
    store
        .put_entry(
            "mac-host",
            "key_slot:openai:main",
            BrainSyncPayload::EncryptedKeySlot {
                envelope: env_e1.clone(),
            },
            10_100,
        )
        .unwrap();

    // Revoke iphone-lost -> sync_epoch advances to 2.
    let receipt = store
        .revoke_device("iphone-lost", "lost", &human())
        .unwrap();
    assert_eq!(receipt.new_epoch, 2);

    // (a) Re-wrapping epoch-1 BrainKeySlotEnvelope inside an epoch-2 BrainCrdtEntry MUST fail.
    let downgrade_entry = BrainCrdtEntry {
        key: "key_slot:openai:main".into(),
        payload: BrainSyncPayload::EncryptedKeySlot {
            envelope: env_e1.clone(),
        },
        hlc: BrainHlc::new(10_500, 1, "ipad-pro"),
        epoch: 2,
        deleted: false,
    };
    let err_downgrade = store
        .merge_remote_entries("ipad-pro", 2, &[downgrade_entry], 10_500)
        .unwrap_err();
    assert_eq!(err_downgrade.error_code(), "brain_stale_sync_epoch");

    // Valid epoch-2 envelope succeeds for primary device.
    let env_e2 = BrainKeySlotEnvelope::from_sealed(
        store.mac_key(),
        store.owner_actor(),
        "key_slot:openai:main",
        2,
        [0x33u8; 12],
        vec![0x44u8; 32],
    )
    .unwrap();

    // (b1) Wearable sender attempting to inject EncryptedKeySlot MUST fail.
    let wearable_sender_entry = BrainCrdtEntry {
        key: "key_slot:openai:main".into(),
        payload: BrainSyncPayload::EncryptedKeySlot {
            envelope: env_e2.clone(),
        },
        hlc: BrainHlc::new(10_600, 1, "ipad-pro"),
        epoch: 2,
        deleted: false,
    };
    let err_ws = store
        .merge_remote_entries("watch-1", 2, &[wearable_sender_entry], 10_600)
        .unwrap_err();
    assert_eq!(
        err_ws.error_code(),
        "brain_wearable_key_injection_forbidden"
    );

    // (b2) Primary sender relaying an EncryptedKeySlot authored by a wearable MUST fail.
    let wearable_author_entry = BrainCrdtEntry {
        key: "key_slot:openai:main".into(),
        payload: BrainSyncPayload::EncryptedKeySlot {
            envelope: env_e2.clone(),
        },
        hlc: BrainHlc::new(10_600, 1, "watch-1"),
        epoch: 2,
        deleted: false,
    };
    let err_wa = store
        .merge_remote_entries("ipad-pro", 2, &[wearable_author_entry], 10_600)
        .unwrap_err();
    assert_eq!(
        err_wa.error_code(),
        "brain_wearable_key_injection_forbidden"
    );

    // (c) `deleted: true` with non-Tombstone payload MUST fail (no unauthenticated bypass).
    let bogus_deleted_slot = BrainCrdtEntry {
        key: "key_slot:openai:main".into(),
        payload: BrainSyncPayload::EncryptedKeySlot {
            envelope: BrainKeySlotEnvelope {
                key_epoch: 2,
                nonce: [0u8; 12],
                ciphertext: vec![0u8; 2],
                blake3_mac: [0u8; 32],
            },
        },
        hlc: BrainHlc::new(10_700, 1, "ipad-pro"),
        epoch: 2,
        deleted: true,
    };
    let err_del_slot = store
        .merge_remote_entries("ipad-pro", 2, &[bogus_deleted_slot], 10_700)
        .unwrap_err();
    assert_eq!(err_del_slot.error_code(), "brain_invalid_argument");

    let bogus_deleted_cfg = BrainCrdtEntry {
        key: "profile:default".into(),
        payload: BrainSyncPayload::ConfigBundle {
            config_json: "{}".into(),
        },
        hlc: BrainHlc::new(10_700, 2, "ipad-pro"),
        epoch: 2,
        deleted: true,
    };
    let err_del_cfg = store
        .merge_remote_entries("ipad-pro", 2, &[bogus_deleted_cfg], 10_700)
        .unwrap_err();
    assert_eq!(err_del_cfg.error_code(), "brain_invalid_argument");

    // (d) ASCII case-insensitive `key_slot:` prefix check blocks `KEY_SLOT:` / `Key_Slot:`.
    for key_variant in ["KEY_SLOT:openai:main", "Key_Slot:anthropic:alt"] {
        let err_put = store
            .put_entry(
                "mac-host",
                key_variant,
                BrainSyncPayload::ConfigBundle {
                    config_json: r#"{"api_key":"sk-leak"}"#.into(),
                },
                10_800,
            )
            .unwrap_err();
        assert_eq!(err_put.error_code(), "brain_key_slot_plaintext_forbidden");
    }

    // (e) Atomic capacity check: overflowing batch must NOT partially mutate earlier entries.
    let mut cap_store = BrainSyncStore::new("human:alice", "mac-host", &secret, 20_000).unwrap();
    cap_store
        .register_device("ipad-pro", BrainDeviceKind::Primary, None, &human())
        .unwrap();
    for idx in 0..(MAX_BRAIN_SYNC_ENTRIES - 1) {
        cap_store
            .put_entry(
                "mac-host",
                format!("cfg:{idx}"),
                BrainSyncPayload::ConfigBundle {
                    config_json: "{}".into(),
                },
                20_000 + idx as u64,
            )
            .unwrap();
    }
    let overflow_batch = vec![
        BrainCrdtEntry {
            key: "cfg:fits-alone".into(),
            payload: BrainSyncPayload::ConfigBundle {
                config_json: r#"{"v":1}"#.into(),
            },
            hlc: BrainHlc::new(25_000, 0, "ipad-pro"),
            epoch: 1,
            deleted: false,
        },
        BrainCrdtEntry {
            key: "cfg:overflows".into(),
            payload: BrainSyncPayload::ConfigBundle {
                config_json: r#"{"v":2}"#.into(),
            },
            hlc: BrainHlc::new(25_001, 0, "ipad-pro"),
            epoch: 1,
            deleted: false,
        },
    ];
    let err_cap = cap_store
        .merge_remote_entries("ipad-pro", 1, &overflow_batch, 25_005)
        .unwrap_err();
    assert_eq!(err_cap.error_code(), "brain_capacity_exceeded");
    assert!(
        cap_store.get_live("cfg:fits-alone").is_none(),
        "atomic pre-check must prevent partial batch application"
    );
    assert_eq!(
        cap_store.status_view().live_entries,
        MAX_BRAIN_SYNC_ENTRIES - 1
    );
}

#[test]
fn p1_1_ssrf_parser_differential_vectors_blocked() {
    let allow = vec!["bot.example.com".to_string()];
    let bad_targets = [
        "http://%31%32%37.0.0.1/hook",
        "http://local%68ost/hook",
        "http://127\u{3002}0\u{3002}0\u{3002}1/hook",
        "http://\u{FF11}\u{FF12}\u{FF17}.\u{FF10}.\u{FF10}.\u{FF11}/hook",
        "http://127.0.0.1@bot.example.com/hook",
        "https://user:pass@bot.example.com/hook",
        "https://home.arpa/hook",
        "https://router.home.arpa/hook",
        "https://-leading.example.com/hook",
        "https://trailing-.example.com/hook",
        "https://bad_underscore.example.com/hook",
    ];
    for target in bad_targets {
        let err = validate_bot_target(target, &allow).unwrap_err();
        assert_eq!(
            err.error_code(),
            "brain_bot_target_ssrf_blocked",
            "expected SSRF block for {target}"
        );
    }
    assert_eq!(
        validate_bot_target("https://bot.example.com/v1/hook", &allow).unwrap(),
        "bot.example.com"
    );
}

#[test]
fn p1_4_p2_1_p2_2_p2_4_lease_hardening_and_reclamation() {
    let secret = [0x33u8; 32];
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

    // P2-1: pure_inference_no_tools=Some(false) rejected uniformly across non-own-device kinds.
    for kind in [
        BrainLeaseKind::PureInferenceSandbox,
        BrainLeaseKind::ZeroKeyApiProxy,
        BrainLeaseKind::PrivateBotBridge,
        BrainLeaseKind::WearableRelay,
    ] {
        let mut spec = base_spec(kind, "guest");
        spec.pure_inference_no_tools = Some(false);
        spec.rate_limit_per_min = Some(2);
        if kind == BrainLeaseKind::WearableRelay {
            spec.device_id = Some("watch-1".into());
            spec.parent_device_id = Some("phone-1".into());
        } else if kind == BrainLeaseKind::PrivateBotBridge {
            spec.allowed_targets = vec!["https://bot.example.com/hook".into()];
        }
        let err = mgr
            .issue_lease_at(spec, &human(), &sync, 10_000)
            .unwrap_err();
        assert_eq!(
            err.error_code(),
            "brain_sandbox_tool_escalation_denied",
            "kind={kind:?}"
        );
    }

    // P1-4a: consume=false still counts toward rate_limit_per_min without depleting max_calls.
    let mut probe_spec = base_spec(BrainLeaseKind::PureInferenceSandbox, "probe-guard");
    probe_spec.max_calls = 10;
    probe_spec.rate_limit_per_min = Some(2);
    let issued = mgr
        .issue_lease_at(probe_spec, &human(), &sync, 10_100)
        .unwrap();
    let probe_req = BrainLeaseVerifyRequest {
        model: Some("gpt-4o-mini".into()),
        consume: false,
        ..Default::default()
    };
    assert_eq!(
        mgr.verify_and_consume_at(issued.token.as_str(), &probe_req, &sync, 10_200)
            .unwrap()
            .remaining_calls,
        10
    );
    assert_eq!(
        mgr.verify_and_consume_at(issued.token.as_str(), &probe_req, &sync, 10_300)
            .unwrap()
            .remaining_calls,
        10
    );
    let err_rl = mgr
        .verify_and_consume_at(issued.token.as_str(), &probe_req, &sync, 10_400)
        .unwrap_err();
    assert_eq!(err_rl.error_code(), "brain_rate_limit_exceeded");

    // P1-4b: revoked parent_device_id rejected at issuance even for non-wearable lease kinds.
    sync.revoke_device("phone-1", "lost", &human()).unwrap();
    let mut parent_spec = base_spec(BrainLeaseKind::ZeroKeyApiProxy, "sub-1");
    parent_spec.parent_device_id = Some("phone-1".into());
    let err_parent = mgr
        .issue_lease_at(parent_spec, &human(), &sync, 10_500)
        .unwrap_err();
    assert_eq!(err_parent.error_code(), "brain_device_revoked");

    // P2-2: Constant-time PartialEq on BrainLeaseToken and UpstreamSecretSlot.
    let tok_a = BrainLeaseToken::from_raw("flxbl_aaaa".into());
    let tok_b = BrainLeaseToken::from_raw("flxbl_aaaa".into());
    let tok_c = BrainLeaseToken::from_raw("flxbl_aaab".into());
    assert_eq!(tok_a, tok_b);
    assert_ne!(tok_a, tok_c);
    let slot_a = UpstreamSecretSlot::new("s1", "openai", "sk-1111").unwrap();
    let slot_b = UpstreamSecretSlot::new("s1", "openai", "sk-1111").unwrap();
    let slot_c = UpstreamSecretSlot::new("s1", "openai", "sk-1112").unwrap();
    assert_eq!(slot_a, slot_b);
    assert_ne!(slot_a, slot_c);

    // P2-4: Reclaim revoked and expired leases when at MAX_BRAIN_LEASES.
    let mut cap_mgr = BrainLeaseManager::new();
    let mk_spec = |i: usize, ttl_secs: u64| {
        let mut s = base_spec(BrainLeaseKind::ZeroKeyApiProxy, &format!("sub-{i}"));
        s.ttl_secs = ttl_secs;
        s
    };
    let mut first_id = String::new();
    for i in 0..MAX_BRAIN_LEASES {
        let out = cap_mgr
            .issue_lease_at(mk_spec(i, 10), &human(), &sync, 50_000)
            .unwrap();
        if i == 0 {
            first_id = out.lease.lease_id;
        }
    }
    assert_eq!(
        cap_mgr
            .issue_lease_at(mk_spec(999, 10), &human(), &sync, 50_001)
            .unwrap_err()
            .error_code(),
        "brain_capacity_exceeded"
    );
    // Revoking one frees a slot via reclamation.
    cap_mgr
        .revoke_lease(&first_id, "cleanup", &human(), 50_002)
        .unwrap();
    cap_mgr
        .issue_lease_at(mk_spec(1000, 10), &human(), &sync, 50_003)
        .unwrap();
    // Advancing past TTL expiry reclaims all expired leases (no permanent lockout).
    cap_mgr
        .issue_lease_at(mk_spec(1001, 60), &human(), &sync, 70_000)
        .unwrap();
    assert_eq!(cap_mgr.counts(), (1, 0));
}
