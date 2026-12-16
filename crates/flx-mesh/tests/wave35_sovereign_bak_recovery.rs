//! Wave 35 P1-3 zero-mock `.bak` recovery regression test for `sovereign-mesh.json`.

use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

use flx_core::config::backup_path_for;
use flx_mesh::{MeshEngine, MeshNetworkConfig, PeerIdentity, SovereignPairManager};
use serde_json::{Value, json};

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_dir(label: &str) -> std::path::PathBuf {
    let n = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("flx-w35-mesh-{label}-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn p1_3_sovereign_mesh_type_corrupt_trusted_and_pending_trigger_bak_recovery() {
    let dir = temp_dir("sovereign-bak");
    let state_path = dir.join("sovereign-mesh.json");

    let (mgr, id, meta0) = SovereignPairManager::load_or_init(
        &state_path,
        "https://relay.flx.example:443".into(),
        1_800_000_000,
    )
    .unwrap();
    assert!(!meta0.recovered_from_backup);
    let perm = mgr.export_permanent_view(&id, None).unwrap();

    let mut engine = MeshEngine::from_sovereign(
        id,
        mgr,
        MeshNetworkConfig::zero_account("w35-net", "secret"),
    );
    let peer_a = PeerIdentity::from_seed(&[33u8; 32]).unwrap();
    let req_a = engine
        .submit_permanent_pair_request(
            &perm.short_code,
            peer_a.pubkey_hex(),
            "peer-mac",
            1_800_000_010,
        )
        .unwrap();
    let approved = engine
        .approve_pending_peer(&req_a.request_id, true, 1_800_000_020)
        .unwrap();
    // Second persist rotates the healthy trusted state into `sovereign-mesh.json.bak`.
    engine.sovereign.set_state_path(state_path.clone()).unwrap();
    let bak_path = backup_path_for(&state_path);
    assert!(bak_path.is_file());

    // 1. Corrupt `"trusted"` from array to string in primary file (type mismatch).
    let mut corrupt_trusted: Value =
        serde_json::from_slice(&fs::read(&state_path).unwrap()).unwrap();
    corrupt_trusted["trusted"] = json!("corrupt");
    fs::write(&state_path, serde_json::to_vec(&corrupt_trusted).unwrap()).unwrap();

    let (rec1, _id1, meta1) = SovereignPairManager::load_or_init(
        &state_path,
        "https://relay.flx.example:443".into(),
        1_800_000_030,
    )
    .unwrap();
    assert!(
        meta1.recovered_from_backup,
        "type-corrupt trusted must trigger .bak recovery"
    );
    assert_eq!(rec1.list_trusted().len(), 1);
    assert_eq!(rec1.list_trusted()[0].peer_id, approved.peer_id);

    // 2. Corrupt `"pending"` from array to integer in primary file (type mismatch).
    let mut corrupt_pending: Value = serde_json::from_slice(&fs::read(&bak_path).unwrap()).unwrap();
    corrupt_pending["pending"] = json!(42);
    fs::write(&state_path, serde_json::to_vec(&corrupt_pending).unwrap()).unwrap();

    let (rec2, _id2, meta2) = SovereignPairManager::load_or_init(
        &state_path,
        "https://relay.flx.example:443".into(),
        1_800_000_040,
    )
    .unwrap();
    assert!(
        meta2.recovered_from_backup,
        "type-corrupt pending must trigger .bak recovery"
    );
    assert_eq!(rec2.list_trusted().len(), 1);

    let _ = fs::remove_dir_all(&dir);
}
