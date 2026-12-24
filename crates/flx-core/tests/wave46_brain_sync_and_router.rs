//! Wave 46 zero-mock regression suite for `sovereign.brain.v1` Capability 1 (CRDT sync &
//! lost-device revocation), Capability 4 (smart model router & StrictHold), and authoritative
//! `contracts/sovereign-brain-vectors.json` byte-for-byte parity.

use std::collections::BTreeMap;
use std::time::Instant;

use flx_core::{
    Actor, AdaptiveNodeScorer, BRAIN_SCHEMA_V1, BrainDeviceKind, BrainError, BrainKeySlotEnvelope,
    BrainLeaseToken, BrainModelRouter, BrainRouteMode, BrainRouteQuery, BrainRouteTarget,
    BrainSyncPayload, BrainSyncStore, OutagePolicy, OutboundGroupSpec, OutboundGroupStore,
    OutboundGroupStrategy, OutboundNode, OutboundProtocol, ProtocolLadder, validate_bot_target,
};
use serde_json::Value;

fn hex_of(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

fn human() -> Actor {
    Actor::Human("owner".into())
}

fn sample_node(name: &str) -> OutboundNode {
    OutboundNode {
        name: name.to_string(),
        protocol: OutboundProtocol::Hysteria2,
        server: "198.51.100.42".to_string(),
        port: 443,
        credential_ref: Some("pw".to_string()),
        group: Some("us-pool".to_string()),
        transport_options: BTreeMap::new(),
        last_rtt_ms: None,
    }
}

#[test]
fn cap1_crdt_sync_key_slot_plaintext_rejection_and_lost_device_revocation() {
    let secret = [0x11u8; 32];
    let mut store =
        BrainSyncStore::new("human:alice", "mac-studio", &secret, 1_700_000_000_000).unwrap();
    store
        .register_device("iphone-16", BrainDeviceKind::Primary, None, &human())
        .unwrap();
    store
        .register_device(
            "watch-ultra",
            BrainDeviceKind::Wearable,
            Some("iphone-16"),
            &human(),
        )
        .unwrap();

    // Plaintext config bundle into `key_slot:*` MUST be rejected fail-closed.
    let err = store
        .put_entry(
            "mac-studio",
            "key_slot:openai:main",
            BrainSyncPayload::ConfigBundle {
                config_json: r#"{"api_key":"sk-live-secret"}"#.into(),
            },
            1_700_000_001_000,
        )
        .unwrap_err();
    assert_eq!(err.error_code(), "brain_key_slot_plaintext_forbidden");

    // Valid MAC-authenticated ciphertext key slot succeeds; wearable cannot write or pull key slots.
    let env = BrainKeySlotEnvelope::from_sealed(
        store.mac_key(),
        store.owner_actor(),
        "key_slot:openai:main",
        1,
        [0x33u8; 12],
        vec![0x44u8; 32],
    )
    .unwrap();
    let w_err = store
        .put_entry(
            "watch-ultra",
            "key_slot:openai:main",
            BrainSyncPayload::EncryptedKeySlot {
                envelope: env.clone(),
            },
            1_700_000_001_500,
        )
        .unwrap_err();
    assert_eq!(w_err.error_code(), "brain_wearable_key_injection_forbidden");

    store
        .put_entry(
            "mac-studio",
            "key_slot:openai:main",
            BrainSyncPayload::EncryptedKeySlot { envelope: env },
            1_700_000_002_000,
        )
        .unwrap();
    store
        .put_entry(
            "mac-studio",
            "profile:default",
            BrainSyncPayload::ConfigBundle {
                config_json: r#"{"primary":"gpt-4o"}"#.into(),
            },
            1_700_000_002_500,
        )
        .unwrap();

    // Wearable pull strips all encrypted key slots (zero-key invariant).
    let watch_entries = store.pull_for_device("watch-ultra", 1).unwrap();
    assert_eq!(watch_entries.len(), 1);
    assert_eq!(watch_entries[0].key, "profile:default");

    // AI cannot revoke device.
    let ai_err = store
        .revoke_device("iphone-16", "stolen", &Actor::Ai("agent".into()))
        .unwrap_err();
    assert_eq!(ai_err.error_code(), "brain_human_only");

    // Human one-click revocation bumps epoch, cascades to watch-ultra, lists key slots to rotate.
    let receipt = store
        .revoke_device("iphone-16", "lost_on_train", &human())
        .unwrap();
    assert_eq!(receipt.new_epoch, 2);
    assert_eq!(receipt.cascaded_wearables, vec!["watch-ultra".to_string()]);
    assert_eq!(
        receipt.key_slots_to_rotate,
        vec!["key_slot:openai:main".to_string()]
    );

    // Revoked primary & cascaded wearable are immediately denied pull/push; stale epoch denied.
    assert_eq!(
        store
            .pull_for_device("iphone-16", 2)
            .unwrap_err()
            .error_code(),
        "brain_device_revoked"
    );
    assert_eq!(
        store
            .pull_for_device("watch-ultra", 2)
            .unwrap_err()
            .error_code(),
        "brain_device_revoked"
    );
    assert_eq!(
        store
            .pull_for_device("mac-studio", 1)
            .unwrap_err()
            .error_code(),
        "brain_stale_sync_epoch"
    );
    assert_eq!(store.pull_for_device("mac-studio", 2).unwrap().len(), 2);
}

#[test]
fn cap4_model_router_strict_hold_and_contract_vectors_parity() {
    let raw = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../contracts/sovereign-brain-vectors.json"
    ))
    .expect("read sovereign-brain-vectors.json");
    let v: Value = serde_json::from_str(&raw).expect("valid vectors JSON");
    assert_eq!(v["schema_version"], BRAIN_SCHEMA_V1);

    let groups = OutboundGroupStore::new();
    let scorer = AdaptiveNodeScorer::new();
    let ladder = ProtocolLadder::new();
    let nodes = vec![sample_node("us-hy2-1")];
    let now = Instant::now();

    for vec_item in v["model_routing_vectors"].as_array().unwrap() {
        let q = BrainRouteQuery {
            model: vec_item["model"].as_str().map(String::from),
            endpoint: vec_item["endpoint"].as_str().map(String::from),
            override_mode: BrainRouteMode::parse(vec_item["override_mode"].as_str().unwrap())
                .unwrap(),
            outbound_group_id: None,
            scope: None,
            privacy_sensitive: vec_item["privacy_sensitive"].as_bool().unwrap(),
        };
        let dec = BrainModelRouter::evaluate_at(
            &q,
            &groups,
            &scorer,
            &ladder,
            &nodes,
            Some("us-hy2-1"),
            now,
        )
        .unwrap();
        let dec_json = dec.to_json();
        assert_eq!(
            dec_json["target"], vec_item["expected_target"],
            "{}",
            vec_item["name"]
        );
        assert_eq!(
            dec_json["region"], vec_item["expected_region"],
            "{}",
            vec_item["name"]
        );
        assert_eq!(
            dec_json["matched_provider"], vec_item["expected_provider"],
            "{}",
            vec_item["name"]
        );
    }

    // StrictHold pool boundary: when all pool nodes are quarantined, NEVER escape pool.
    let mut strict_groups = OutboundGroupStore::new();
    strict_groups
        .upsert_group(OutboundGroupSpec {
            group_id: "ai-us-pool".into(),
            name: "AI US Pool".into(),
            enabled: true,
            node_ids: vec!["us-hy2-1".into()],
            strategy: OutboundGroupStrategy::Fastest,
            outage_policy: OutagePolicy::StrictHold,
            bindings: Vec::new(),
        })
        .unwrap();
    let q_us = BrainRouteQuery {
        model: Some("claude-sonnet-4-5".into()),
        outbound_group_id: Some("ai-us-pool".into()),
        ..Default::default()
    };
    let nodes_with_default = vec![sample_node("us-hy2-1"), sample_node("default-ok")];
    for _ in 0..4 {
        scorer.record_failure_at("us-hy2-1", now);
    }
    let blocked = BrainModelRouter::evaluate_at(
        &q_us,
        &strict_groups,
        &scorer,
        &ladder,
        &nodes_with_default,
        Some("default-ok"),
        now,
    )
    .unwrap();
    assert_eq!(blocked.target, BrainRouteTarget::FlxProxy);
    assert!(blocked.blocked);
    assert!(blocked.strict_hold_enforced);
    assert_eq!(blocked.selected_outbound, None);

    // Every SSRF blocked bot target vector
    let allow = vec!["bot.example.com".to_string()];
    for bad_target in v["ssrf_blocked_bot_targets"].as_array().unwrap() {
        let t = bad_target.as_str().unwrap();
        let err = validate_bot_target(t, &allow).unwrap_err();
        assert_eq!(
            err.error_code(),
            "brain_bot_target_ssrf_blocked",
            "target={t}"
        );
    }

    // Deterministic BLAKE3 cryptographic anchors match vectors byte-for-byte
    let anchors = &v["deterministic_crypto_anchors"];
    let store = BrainSyncStore::new(
        anchors["owner_actor"].as_str().unwrap(),
        "anchor-host",
        &[0x11u8; 32],
        1_700_000_000_000,
    )
    .unwrap();
    let owner_tag_hex = hex_of(&store.owner_tag());
    let sample_tok = anchors["sample_lease_token"].as_str().unwrap();
    let verifier_hex = hex_of(&BrainLeaseToken::derive_verifier(sample_tok));
    let fp_hex = BrainLeaseToken::derive_fingerprint_hex(sample_tok);
    let mac_hex = hex_of(&BrainKeySlotEnvelope::compute_mac(
        store.mac_key(),
        store.owner_actor(),
        anchors["sample_key_slot_key"].as_str().unwrap(),
        anchors["sample_key_slot_epoch"].as_u64().unwrap(),
        &[0x33u8; 12],
        &[0x44u8; 32],
    ));
    assert_eq!(
        owner_tag_hex,
        anchors["expected_owner_tag_hex"].as_str().unwrap(),
        "ANCHORS: owner_tag={owner_tag_hex} verifier={verifier_hex} fp={fp_hex} mac={mac_hex}"
    );
    assert_eq!(
        verifier_hex,
        anchors["expected_lease_verifier_hex"].as_str().unwrap()
    );
    assert_eq!(
        fp_hex,
        anchors["expected_lease_fingerprint_hex"].as_str().unwrap()
    );
    assert_eq!(
        mac_hex,
        anchors["expected_key_slot_mac_hex"].as_str().unwrap()
    );
    let _ = BrainError::RngFailure;
}
