//! Wave 28 E2E: Zero-relay-plaintext `ori` CRDT E2EE sync channel + authoritative
//! `contracts/ori-crdt-sync-vectors.json` byte-for-byte parity gate.

use std::fs;
use std::path::PathBuf;

use flx_mesh::{
    DEFAULT_MAX_CLOCK_DRIFT_MS, HlcTimestamp, MAX_ORI_ENTRY_KEY_BYTES, MAX_ORI_SYNC_FRAME_BYTES,
    ORI_FRAME_DOMAIN_PREFIX, ORI_MAC_DOMAIN_PREFIX, ORI_SYNC_SCHEMA_V1, OriCrdtDelta, OriCrdtEntry,
    OriCrdtStore, OriEntryPayload, OriNamespace, OriSyncChannel, OriSyncFrame, OriSyncKey,
    SyncActorRole, VaultCiphertext, VaultSecretBytes, decode_hex, derive_owner_tag, encode_hex,
};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[test]
fn wave28_ori_crdt_sync_contract_vectors_byte_parity() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contracts/ori-crdt-sync-vectors.json");
    let v: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();

    assert_eq!(v["schema_version"], ORI_SYNC_SCHEMA_V1);
    assert_eq!(v["constants"]["max_frame_bytes"], MAX_ORI_SYNC_FRAME_BYTES);
    assert_eq!(
        v["constants"]["max_entry_key_bytes"],
        MAX_ORI_ENTRY_KEY_BYTES
    );
    assert_eq!(
        v["constants"]["default_max_clock_drift_ms"],
        DEFAULT_MAX_CLOCK_DRIFT_MS
    );
    assert_eq!(
        v["constants"]["frame_domain_prefix"],
        ORI_FRAME_DOMAIN_PREFIX
    );
    assert_eq!(v["constants"]["mac_domain_prefix"], ORI_MAC_DOMAIN_PREFIX);

    let ns_list: Vec<&str> = v["constants"]["namespaces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap())
        .collect();
    let expected_ns: Vec<&str> = OriNamespace::ALL.iter().map(|n| n.as_str()).collect();
    assert_eq!(ns_list, expected_ns);

    // 1. Verify deterministic HLC ordering vectors
    for hv in v["hlc_order_vectors"].as_array().unwrap() {
        let a = HlcTimestamp::parse_canonical(hv["a"].as_str().unwrap()).unwrap();
        let b = HlcTimestamp::parse_canonical(hv["b"].as_str().unwrap()).unwrap();
        assert_eq!(a.to_canonical_string(), hv["a"].as_str().unwrap());
        assert_eq!(b.to_canonical_string(), hv["b"].as_str().unwrap());
        match hv["expected_order"].as_str().unwrap() {
            "lt" => assert!(a < b),
            "gt" => assert!(a > b),
            "eq" => assert_eq!(a, b),
            other => panic!("unexpected order: {other}"),
        }
    }

    // 2. Verify deterministic E2EE frame anchor byte-for-byte + zero plaintext leak
    let anchor = &v["deterministic_e2ee_frame_anchor"];
    let master_vec = decode_hex(anchor["master_secret_hex"].as_str().unwrap()).unwrap();
    let master: [u8; 32] = master_vec.try_into().unwrap();
    let key = OriSyncKey::from_master_secret(&master);
    let owner = anchor["owner_actor"].as_str().unwrap();
    let epoch = anchor["epoch"].as_u64().unwrap();
    let seq = anchor["seq"].as_u64().unwrap();
    let nonce_vec = decode_hex(anchor["nonce_hex"].as_str().unwrap()).unwrap();
    let nonce: [u8; 12] = nonce_vec.try_into().unwrap();
    let delta: OriCrdtDelta = serde_json::from_value(anchor["delta"].clone()).unwrap();

    let frame = OriSyncFrame::seal_with_nonce(&key, owner, epoch, seq, nonce, &delta).unwrap();
    let actual_owner_tag = encode_hex(&frame.owner_tag);
    let actual_ct = encode_hex(&frame.ciphertext);
    let actual_mac = encode_hex(&frame.blake3_mac);

    assert_eq!(
        anchor["owner_tag_hex"], actual_owner_tag,
        "owner_tag_hex mismatch (actual={actual_owner_tag})"
    );
    assert_eq!(
        anchor["ciphertext_hex"], actual_ct,
        "ciphertext_hex mismatch (actual={actual_ct} mac={actual_mac})"
    );
    assert_eq!(
        anchor["blake3_mac_hex"], actual_mac,
        "blake3_mac_hex mismatch (actual={actual_mac})"
    );
    assert_eq!(derive_owner_tag(owner), frame.owner_tag);

    // Zero plaintext leak check against wire frame bytes
    let wire_json = serde_json::to_string(&frame).unwrap();
    for forbidden in anchor["forbidden_plaintext_substrings"].as_array().unwrap() {
        let needle = forbidden.as_str().unwrap();
        assert!(
            !wire_json.contains(needle),
            "wire frame leaked plaintext substring: {needle}"
        );
    }

    // Round-trip open matches exact delta
    let opened = frame.open(&key, owner).unwrap();
    assert_eq!(opened, delta);

    // 3. Verify all negative contract error codes
    let mut codes = Vec::new();
    let mut store = OriCrdtStore::new(owner, "node-a", 1_700_000_000_000).unwrap();
    let err_vault = store
        .put(
            OriNamespace::SovereignVault,
            "api-key",
            OriEntryPayload::Utf8Text {
                value: "plaintext-forbidden".into(),
            },
            SyncActorRole::Human,
            "human:alice",
            1_700_000_000_001,
        )
        .unwrap_err();
    codes.push(("vault_plaintext_rejected", err_vault.error_code()));

    let err_ai_pause = store.pause_ai_sync(SyncActorRole::Ai).unwrap_err();
    codes.push(("ai_attempt_pause_control", err_ai_pause.error_code()));

    store.pause_ai_sync(SyncActorRole::Human).unwrap();
    let err_paused = store
        .put(
            OriNamespace::PersonalLexicon,
            "term:flx",
            OriEntryPayload::Utf8Text {
                value: "sovereign mesh".into(),
            },
            SyncActorRole::Ai,
            "ai:ori-agent",
            1_700_000_000_002,
        )
        .unwrap_err();
    codes.push(("ai_write_while_human_paused", err_paused.error_code()));

    let err_tenant = frame.open(&key, "did:flx:owner:bob-other").unwrap_err();
    codes.push(("cross_tenant_owner_mismatch", err_tenant.error_code()));

    let mut tampered = frame.clone();
    tampered.ciphertext[0] ^= 0xFF;
    let err_mac = tampered.open(&key, owner).unwrap_err();
    codes.push(("tampered_frame_mac", err_mac.error_code()));

    let mut rx_chan = OriSyncChannel::new(owner, key.clone(), 1).unwrap();
    rx_chan.open_frame(&frame).unwrap();
    let err_replay = rx_chan.open_frame(&frame).unwrap_err();
    codes.push(("replayed_frame_same_epoch_seq", err_replay.error_code()));

    let epoch2_frame =
        OriSyncFrame::seal_with_nonce(&key, owner, 2, 1, [0x33u8; 12], &delta).unwrap();
    rx_chan.open_frame(&epoch2_frame).unwrap();
    let err_stale = rx_chan.open_frame(&frame).unwrap_err();
    codes.push(("stale_epoch_rollback", err_stale.error_code()));

    for nv in v["negative_vectors"].as_array().unwrap() {
        let name = nv["name"].as_str().unwrap();
        let expected = nv["expected_error_code"].as_str().unwrap();
        let actual = codes
            .iter()
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("missing negative check for {name}"))
            .1;
        assert_eq!(actual, expected, "negative vector '{name}' code mismatch");
    }
}

#[tokio::test]
async fn wave28_ori_crdt_multi_device_zero_relay_plaintext_and_human_preemption() {
    let owner = "did:flx:owner:alice-sovereign";
    let mut sync_key = OriSyncKey::generate().unwrap();
    let vault_key = [0x77u8; 32];

    // Device A (Mac) and Device B (Phone) start with independent HLC stores
    let mut dev_a = OriCrdtStore::new(owner, "mac-a", 1_750_000_000_000).unwrap();
    let mut dev_b = OriCrdtStore::new(owner, "phone-b", 1_750_000_000_000).unwrap();
    let mut tx_a = OriSyncChannel::new(owner, sync_key.clone(), 1).unwrap();
    let mut rx_b = OriSyncChannel::new(owner, sync_key.clone(), 1).unwrap();

    // 1. Write across all 3 ori namespaces: clipboard, lexicon, and E2EE sovereign_vault
    dev_a
        .put(
            OriNamespace::ClipboardHistory,
            "clip:001",
            OriEntryPayload::Utf8Text {
                value: "CLIPBOARD-SECRET-ALPHA-99".into(),
            },
            SyncActorRole::Human,
            "human:alice",
            1_750_000_000_100,
        )
        .unwrap();
    dev_a
        .put(
            OriNamespace::PersonalLexicon,
            "lex:ori",
            OriEntryPayload::Utf8Text {
                value: "Personal AI OS".into(),
            },
            SyncActorRole::Ai,
            "ai:ori-indexer",
            1_750_000_000_105,
        )
        .unwrap();

    let mut raw_secret = VaultSecretBytes::new(b"VAULT-MASTER-SEED-DO-NOT-LEAK".to_vec());
    let vault_env = VaultCiphertext::seal(
        &vault_key,
        owner,
        "vault:seed",
        1,
        [0x55u8; 12],
        &mut raw_secret,
    )
    .unwrap();
    // Sealing automatically zeroized raw_secret!
    assert!(raw_secret.as_bytes().iter().all(|&b| b == 0));

    dev_a
        .put(
            OriNamespace::SovereignVault,
            "vault:seed",
            OriEntryPayload::VaultEncrypted {
                envelope: vault_env,
            },
            SyncActorRole::Human,
            "human:alice",
            1_750_000_000_110,
        )
        .unwrap();

    // Concurrent edit on Device B at higher HLC for clipboard
    dev_b
        .put(
            OriNamespace::ClipboardHistory,
            "clip:001",
            OriEntryPayload::Utf8Text {
                value: "CLIPBOARD-NEWER-BETA".into(),
            },
            SyncActorRole::Human,
            "human:alice",
            1_750_000_000_200,
        )
        .unwrap();

    // 2. Real loopback TCP blind relay forwards serialized E2EE frame without any key
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let relay_addr = listener.local_addr().unwrap();
    let frame_a = tx_a.seal_delta(&dev_a.export_full_delta()).unwrap();
    let wire_bytes = serde_json::to_vec(&frame_a).unwrap();

    // Blind relay inspects every byte on the wire -> zero plaintext leakage!
    let wire_str = String::from_utf8_lossy(&wire_bytes);
    assert!(!wire_str.contains("CLIPBOARD-SECRET-ALPHA-99"));
    assert!(!wire_str.contains("Personal AI OS"));
    assert!(!wire_str.contains("VAULT-MASTER-SEED-DO-NOT-LEAK"));
    assert!(!wire_str.contains(owner));

    let relay_task = tokio::spawn(async move {
        let (mut s_in, _) = listener.accept().await.unwrap();
        let mut buf = Vec::new();
        s_in.read_to_end(&mut buf).await.unwrap();
        buf
    });

    let mut client = TcpStream::connect(relay_addr).await.unwrap();
    client.write_all(&wire_bytes).await.unwrap();
    client.shutdown().await.unwrap();

    let relayed_bytes = relay_task.await.unwrap();
    let received_frame: OriSyncFrame = serde_json::from_slice(&relayed_bytes).unwrap();
    let delta_from_a = rx_b.open_frame(&received_frame).unwrap();

    // 3. Conflict-free merge on Device B + commutativity check on Device A
    dev_b.merge_delta(&delta_from_a, 1_750_000_000_250).unwrap();
    dev_a
        .merge_delta(&dev_b.export_full_delta(), 1_750_000_000_250)
        .unwrap();

    // Both devices converge to exact same live entries!
    assert_eq!(
        dev_a.get_live(OriNamespace::ClipboardHistory, "clip:001"),
        dev_b.get_live(OriNamespace::ClipboardHistory, "clip:001")
    );
    match &dev_b
        .get_live(OriNamespace::ClipboardHistory, "clip:001")
        .unwrap()
        .payload
    {
        OriEntryPayload::Utf8Text { value } => assert_eq!(value, "CLIPBOARD-NEWER-BETA"),
        other => panic!("unexpected payload: {other:?}"),
    }

    // Decrypt synced vault item on Device B and verify zeroize scrub
    match &dev_b
        .get_live(OriNamespace::SovereignVault, "vault:seed")
        .unwrap()
        .payload
    {
        OriEntryPayload::VaultEncrypted { envelope } => {
            let mut opened = envelope.open(&vault_key, owner, "vault:seed").unwrap();
            assert_eq!(opened.as_bytes(), b"VAULT-MASTER-SEED-DO-NOT-LEAK");
            assert!(opened.scrub());
        }
        other => panic!("unexpected vault payload: {other:?}"),
    }

    // 4. 0ms Human revoke preemption beats equal-HLC AI write + pauses further AI sync
    let tie_hlc = HlcTimestamp::new(1_750_000_000_500, 0, "node-tie");
    let ai_entry = OriCrdtEntry {
        namespace: OriNamespace::PersonalLexicon,
        key: "lex:ori".into(),
        payload: OriEntryPayload::Utf8Text {
            value: "AI-overwrite".into(),
        },
        hlc: tie_hlc.clone(),
        actor_role: SyncActorRole::Ai,
        actor_id: "ai:z-high-id".into(),
        deleted: false,
        human_preempted: false,
    };
    let human_revoke = OriCrdtEntry {
        namespace: OriNamespace::PersonalLexicon,
        key: "lex:ori".into(),
        payload: OriEntryPayload::Tombstone,
        hlc: tie_hlc,
        actor_role: SyncActorRole::Human,
        actor_id: "human:a-low-id".into(),
        deleted: true,
        human_preempted: true,
    };
    dev_b
        .merge_delta(
            &OriCrdtDelta {
                owner_actor: owner.into(),
                entries: vec![ai_entry, human_revoke],
            },
            1_750_000_000_510,
        )
        .unwrap();
    assert!(
        dev_b
            .get_live(OriNamespace::PersonalLexicon, "lex:ori")
            .is_none()
    );
    assert!(
        dev_b
            .get_raw(OriNamespace::PersonalLexicon, "lex:ori")
            .unwrap()
            .human_preempted
    );

    // 0ms human pause immediately blocks AI writes while allowing Human writes
    dev_b.pause_ai_sync(SyncActorRole::Human).unwrap();
    assert!(dev_b.is_ai_paused());
    assert!(
        dev_b
            .put(
                OriNamespace::PersonalLexicon,
                "lex:blocked",
                OriEntryPayload::Utf8Text {
                    value: "blocked".into()
                },
                SyncActorRole::Ai,
                "ai:ori",
                1_750_000_000_600
            )
            .is_err()
    );
    assert!(
        dev_b
            .put(
                OriNamespace::PersonalLexicon,
                "lex:human-ok",
                OriEntryPayload::Utf8Text {
                    value: "allowed".into()
                },
                SyncActorRole::Human,
                "human:alice",
                1_750_000_000_601
            )
            .is_ok()
    );
    dev_b.resume_ai_sync(SyncActorRole::Human).unwrap();
    assert!(!dev_b.is_ai_paused());
    assert!(sync_key.scrub());
}
