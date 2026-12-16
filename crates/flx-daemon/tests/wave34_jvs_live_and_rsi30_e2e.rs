//! Wave 34 Zero-Mock E2E Verification:
//! 1. Live `flx-daemon` 0600 atomic UDS startup, `status`/`heal.status` health discovery (<10ms).
//! 2. Simulated `jvs` double-`Esc` `human.preempt` emergency stop (active AI lease cleared + 2PC rollback).
//! 3. Four-contract byte-level parity (`flx-link-core`, `transfer-contract-vectors.json`,
//!    `ori-crdt-sync-vectors.json`, `feedback-contract-vectors.json`).
//! 4. Read-only live probe against host `jvs` CLI (if installed, zero config writes/popups).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use flx_core::{
    FEEDBACK_SCHEMA_VERSION, FeedbackDiagnostics, FeedbackDraft, FeedbackEndpoints, FeedbackEnv,
    FeedbackSanitizer, build_feedback_preview,
};
use flx_daemon::link_core::{
    LINK_CORE_API_VERSION, LinkCoreClient, SCHEMA_FEEDBACK_V1, SCHEMA_ORI_CRDT_SYNC_V1,
    SCHEMA_TRANSFER_V1,
};
use flx_daemon::{DaemonConfig, start_daemon};
use flx_i18n::ResponseCode;
use flx_mesh::{
    ChunkBitmap, DEFAULT_CHUNK_SIZE_BYTES, HlcTimestamp, ORI_SYNC_SCHEMA_V1, OriCrdtDelta,
    OriSyncFrame, OriSyncKey, SOVEREIGN_TRANSFER_SCHEMA_V1, compute_blake3_root, decode_hex,
    derive_owner_tag, encode_hex,
};
use serde_json::{Value, json};

fn unique_temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("flx-w34-{label}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    }
    dir
}

fn load_contract(filename: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../contracts")
        .join(filename);
    serde_json::from_str(&fs::read_to_string(&path).expect("read contract json"))
        .expect("parse contract json")
}

#[tokio::test]
async fn wave34_jvs_live_uds_health_and_double_esc_human_preempt() {
    let dir = unique_temp_dir("jvs-estop");
    let sock_path = dir.join("flx.sock");
    let token_path = dir.join("flx.token");

    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: token_path.clone(),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(10),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .expect("start_daemon on clean 0700 dir");

    #[cfg(unix)]
    {
        use std::os::unix::fs::{FileTypeExt, PermissionsExt};
        let meta = fs::symlink_metadata(&sock_path).expect("lstat socket");
        assert!(!meta.file_type().is_symlink());
        assert!(meta.file_type().is_socket());
        assert_eq!(meta.permissions().mode() & 0o7777, 0o600);
        // Atomic rename must leave zero `.flx.sock.tmp.*` residue.
        let leftover: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(".flx.sock.tmp.")
            })
            .collect();
        assert!(leftover.is_empty(), "leftover tmp sockets: {leftover:?}");
    }

    let link = LinkCoreClient::from_token_file(&sock_path, &token_path, Some("en".into()))
        .expect("LinkCoreClient discover 0600 token");

    // Warm up once, then measure live `status` and `heal.status` UDS discovery latency (<10ms).
    let warm = link.probe_health().await;
    assert!(warm.reachable && warm.code == ResponseCode::Ok);

    let t_status = Instant::now();
    let st = link.call("status", json!({})).await;
    let status_ms = t_status.elapsed().as_secs_f64() * 1000.0;
    assert!(st.ok && st.code == ResponseCode::Ok);

    let t_heal = Instant::now();
    let hs = link.call("heal.status", json!({})).await;
    let heal_ms = t_heal.elapsed().as_secs_f64() * 1000.0;
    assert!(hs.ok && hs.code == ResponseCode::Ok);
    assert!(
        status_ms < 10.0 && heal_ms < 10.0,
        "local UDS health probe too slow: status={status_ms:.2}ms heal.status={heal_ms:.2}ms"
    );

    // Simulate active AI lease + pending 2PC transaction, then jvs double-Esc `human.preempt`.
    let lease_add = link
        .call(
            "lease.add",
            json!({
                "expr": { "type": "domain_suffix", "value": "example.org" },
                "outbound": "direct",
                "ttl_secs": 120,
                "actor_kind": "ai",
                "actor_id": "jvs-agent"
            }),
        )
        .await;
    assert_eq!(lease_add.code, ResponseCode::Ok);

    let pending = link
        .call(
            "mode.set",
            json!({
                "mode": "global",
                "actor_kind": "ai",
                "actor_id": "jvs-agent"
            }),
        )
        .await;
    assert_eq!(pending.code, ResponseCode::ApprovalRequired);
    assert!(pending.facts["pending_tx"]["tx_id"].as_str().is_some());

    let leases_before = link.call("lease.list", json!({})).await;
    assert_eq!(leases_before.facts["leases"].as_array().unwrap().len(), 1);

    let preempt = link
        .call(
            "human.preempt",
            json!({
                "actor_kind": "human",
                "actor_id": "jvs-double-esc",
                "reason": "jvs double-esc emergency stop"
            }),
        )
        .await;
    assert_eq!(preempt.code, ResponseCode::Ok);
    assert!(
        preempt.facts["preempted"].as_u64().unwrap_or(0) >= 2,
        "expected >=2 preempted AI leases/txs: {:?}",
        preempt.facts
    );

    let leases_after = link.call("lease.list", json!({})).await;
    assert_eq!(leases_after.facts["leases"].as_array().unwrap().len(), 0);

    let st_after = link.call("status", json!({})).await;
    assert_eq!(st_after.facts["mode"], "rule");
    assert!(
        st_after.facts["pending_tx"].is_null(),
        "pending 2PC transaction must be rolled back on human.preempt"
    );

    let audit = link.call("audit.list", json!({})).await;
    assert!(
        audit.facts["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["stage"].as_str() == Some("human_preemption")),
        "audit log must record human_preemption"
    );

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave34_four_contracts_byte_level_parity() {
    // 1. flx-link-core runtime + schema constants parity
    assert_eq!(LINK_CORE_API_VERSION, "flx.link.core.v0.1");
    assert_eq!(SCHEMA_TRANSFER_V1, SOVEREIGN_TRANSFER_SCHEMA_V1);
    assert_eq!(SCHEMA_ORI_CRDT_SYNC_V1, ORI_SYNC_SCHEMA_V1);
    assert_eq!(SCHEMA_FEEDBACK_V1, FEEDBACK_SCHEMA_VERSION);

    let dir = unique_temp_dir("contracts");
    let handle = start_daemon(DaemonConfig {
        socket_path: dir.join("flx.sock"),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(300),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let link = LinkCoreClient::from_token_file(&handle.socket_path, &handle.token_file, None)
        .expect("link-core client");
    assert!(link.probe_health().await.reachable);
    assert_eq!(link.mesh_status().await.code, ResponseCode::Ok);
    assert_eq!(link.circle_list().await.code, ResponseCode::Ok);
    assert_eq!(link.transfer_status(None).await.code, ResponseCode::Ok);
    assert_eq!(
        link.feedback_preview("bug", "wave34 contract parity check")
            .await
            .code,
        ResponseCode::Ok
    );
    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);

    // 2. contracts/transfer-contract-vectors.json byte-level BLAKE3 & bitmap parity
    let tv = load_contract("transfer-contract-vectors.json");
    assert_eq!(tv["schema_version"], SOVEREIGN_TRANSFER_SCHEMA_V1);
    let c0 = vec![0x11u8; DEFAULT_CHUNK_SIZE_BYTES as usize];
    let c1 = vec![0x22u8; DEFAULT_CHUNK_SIZE_BYTES as usize];
    let c2 = vec![0x33u8; DEFAULT_CHUNK_SIZE_BYTES as usize];
    let h0 = *blake3::hash(&c0).as_bytes();
    let h1 = *blake3::hash(&c1).as_bytes();
    let h2 = *blake3::hash(&c2).as_bytes();
    let mut whole = blake3::Hasher::new();
    whole.update(&c0);
    whole.update(&c1);
    whole.update(&c2);
    let seed = &tv["deterministic_blake3_anchor"];
    assert_eq!(seed["chunk_hashes_hex"][0], encode_hex(&h0));
    assert_eq!(seed["chunk_hashes_hex"][1], encode_hex(&h1));
    assert_eq!(seed["chunk_hashes_hex"][2], encode_hex(&h2));
    assert_eq!(seed["file_blake3"], encode_hex(whole.finalize().as_bytes()));
    assert_eq!(
        seed["blake3_root"],
        encode_hex(&compute_blake3_root(&[h0, h1, h2]))
    );
    for bv in tv["bitmap_vectors"].as_array().unwrap() {
        let count = bv["chunk_count"].as_u64().unwrap() as u32;
        let enc = bv["chunk_bitmap"].as_str().unwrap();
        let bm = ChunkBitmap::from_base64url(enc, count).unwrap();
        assert_eq!(bm.to_base64url(), enc);
        let expected_missing: Vec<u32> = bv["missing_chunks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_u64().unwrap() as u32)
            .collect();
        assert_eq!(bm.missing_chunks(), expected_missing);
    }

    // 3. contracts/ori-crdt-sync-vectors.json byte-level E2EE & HLC parity
    let ov = load_contract("ori-crdt-sync-vectors.json");
    assert_eq!(ov["schema_version"], ORI_SYNC_SCHEMA_V1);
    for hv in ov["hlc_order_vectors"].as_array().unwrap() {
        let a = HlcTimestamp::parse_canonical(hv["a"].as_str().unwrap()).unwrap();
        let b = HlcTimestamp::parse_canonical(hv["b"].as_str().unwrap()).unwrap();
        match hv["expected_order"].as_str().unwrap() {
            "lt" => assert!(a < b),
            "gt" => assert!(a > b),
            "eq" => assert_eq!(a, b),
            other => panic!("unexpected expected_order: {other}"),
        }
    }
    let anchor = &ov["deterministic_e2ee_frame_anchor"];
    let master: [u8; 32] = decode_hex(anchor["master_secret_hex"].as_str().unwrap())
        .unwrap()
        .try_into()
        .unwrap();
    let nonce: [u8; 12] = decode_hex(anchor["nonce_hex"].as_str().unwrap())
        .unwrap()
        .try_into()
        .unwrap();
    let owner = anchor["owner_actor"].as_str().unwrap();
    let delta: OriCrdtDelta = serde_json::from_value(anchor["delta"].clone()).unwrap();
    let frame = OriSyncFrame::seal_with_nonce(
        &OriSyncKey::from_master_secret(&master),
        owner,
        anchor["epoch"].as_u64().unwrap(),
        anchor["seq"].as_u64().unwrap(),
        nonce,
        &delta,
    )
    .unwrap();
    assert_eq!(anchor["owner_tag_hex"], encode_hex(&frame.owner_tag));
    assert_eq!(anchor["ciphertext_hex"], encode_hex(&frame.ciphertext));
    assert_eq!(anchor["blake3_mac_hex"], encode_hex(&frame.blake3_mac));
    assert_eq!(derive_owner_tag(owner), frame.owner_tag);
    let wire_json = serde_json::to_string(&frame).unwrap();
    for forbidden in anchor["forbidden_plaintext_substrings"].as_array().unwrap() {
        assert!(!wire_json.contains(forbidden.as_str().unwrap()));
    }

    // 4. contracts/feedback-contract-vectors.json byte-level anchor & redaction parity
    let fv = load_contract("feedback-contract-vectors.json");
    assert_eq!(fv["schema_version"], FEEDBACK_SCHEMA_VERSION);
    let fa = &fv["three_route_submission_anchor"];
    let d = &fa["draft"];
    let draft = FeedbackDraft {
        source: serde_json::from_value(d["source"].clone()).unwrap(),
        product: serde_json::from_value(d["product"].clone()).unwrap(),
        kind: serde_json::from_value(d["kind"].clone()).unwrap(),
        summary: d["summary"].as_str().unwrap().to_string(),
        repro_steps: serde_json::from_value(d["repro_steps"].clone()).unwrap(),
        env: Some(serde_json::from_value::<FeedbackEnv>(d["env"].clone()).unwrap()),
        diagnostics: serde_json::from_value::<FeedbackDiagnostics>(d["diagnostics"].clone())
            .unwrap(),
        include_env: d["include_env"].as_bool().unwrap(),
        contact_optional: None,
    };
    let preview = build_feedback_preview(
        &draft,
        &FeedbackSanitizer::default(),
        &FeedbackEndpoints::default(),
    )
    .expect("feedback 3-route anchor");
    let exp = &fa["expected"];
    assert_eq!(preview.payload.schema, exp["schema"].as_str().unwrap());
    assert!(preview.payload.redaction_verified);
    assert_eq!(
        preview.channels.anonymous_relay.endpoint,
        exp["anonymous_relay"]["endpoint"].as_str().unwrap()
    );
    for rv in fv["redaction_vectors"].as_array().unwrap() {
        let terms: Vec<String> = rv["known_terms"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t.as_str().unwrap().to_string())
            .collect();
        let san = FeedbackSanitizer::new(terms);
        let max_c = rv["max_chars"].as_u64().unwrap() as usize;
        let (out, _) = san.sanitize_text(rv["raw_input"].as_str().unwrap(), max_c);
        assert_eq!(out, rv["expected_sanitized"].as_str().unwrap());
        for forbid in rv["forbidden_substrings"].as_array().unwrap() {
            assert!(!out.contains(forbid.as_str().unwrap()));
        }
    }
}

#[test]
fn wave34_host_jvs_readonly_live_probe() {
    let candidate = std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join(".local/bin/jvs"))
        .filter(|p| p.is_file())
        .or_else(|| {
            let p = Path::new("/Applications/Jvs.app/Contents/MacOS/jvs");
            p.is_file().then(|| p.to_path_buf())
        });
    let Some(jvs_bin) = candidate else {
        return;
    };
    let out = Command::new(&jvs_bin)
        .arg("status")
        .output()
        .expect("readonly jvs status probe");
    assert!(
        out.status.success(),
        "readonly `jvs status` failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("jvs v0.1") && stdout.contains("flx"),
        "unexpected `jvs status` output:\n{stdout}"
    );
}
