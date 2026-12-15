//! Wave 18A-Core E2E & security regression tests for `flx-mesh`:
//! 1. Persistent one-device-one-permanent-code (`0600` `O_NOFOLLOW` `.bak` recovery) in 3 equivalent
//!    non-expiring forms (`pair_link`, `qr_payload`, `FLX-XXXX-XXXX`).
//! 2. `regenerate` invalidates old codes & stale pending requests while preserving all trusted peers.
//! 3. First-time `PendingApproval` blocks access until human `approve`; `reject` denies.
//! 4. 3-state peer lifecycle: `Connected` -> `disconnect` (cuts egress/Liquid immediately, retains trust)
//!    -> `reconnect` (no rescan) -> `forget` (revokes trust + live peer + Liquid + ACL).

use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};

use flx_core::config::backup_path_for;
use flx_mesh::{
    MeshEngine, MeshNetworkConfig, ParsedPermanentCode, PeerIdentity, PeerLifecycleState,
    SovereignPairManager, parse_permanent_code,
};

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_dir(prefix: &str) -> std::path::PathBuf {
    let n = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("flx-w18a-mesh-{prefix}-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn permanent_three_form_code_persistence_bak_recovery_and_regenerate_preserves_trusted() {
    let dir = temp_dir("perm");
    let state_path = dir.join("mesh-sovereign.json");

    // 1. First boot initializes and persists permanent credential (`0600`)
    let (mgr1, id1, meta1) = SovereignPairManager::load_or_init(
        &state_path,
        "https://relay.flx.example:443".to_string(),
        1_800_000_000,
    )
    .unwrap();
    assert!(!meta1.recovered_from_backup);
    let perm1 = mgr1.export_permanent_view(&id1, None).unwrap();
    assert!(perm1.never_expires);
    assert_eq!(perm1.expires_at, 0);
    assert!(perm1.pair_link.starts_with("flx://pair?"));
    assert!(perm1.qr_payload.starts_with("flx://pair/qr?"));
    assert!(perm1.short_code.starts_with("FLX-"));
    assert_eq!(perm1.short_code.len(), 13);
    // Debug MUST redact secrets
    let dbg = format!("{perm1:?}");
    assert!(dbg.contains("<redacted>"));
    assert!(!dbg.contains(&perm1.short_code));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&state_path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    // All 3 forms parse cleanly & verify in constant time
    assert!(matches!(
        parse_permanent_code(&perm1.short_code).unwrap(),
        ParsedPermanentCode::ShortCode(_)
    ));
    assert!(matches!(
        parse_permanent_code(&perm1.pair_link).unwrap(),
        ParsedPermanentCode::Uri {
            kind: "pair_link",
            ..
        }
    ));
    assert!(matches!(
        parse_permanent_code(&perm1.qr_payload).unwrap(),
        ParsedPermanentCode::Uri {
            kind: "qr_payload",
            ..
        }
    ));
    assert_eq!(
        mgr1.verify_presented_code(&id1, &perm1.short_code.to_ascii_lowercase())
            .unwrap(),
        "short_code"
    );
    assert_eq!(
        mgr1.verify_presented_code(&id1, &perm1.pair_link).unwrap(),
        "pair_link"
    );
    assert_eq!(
        mgr1.verify_presented_code(&id1, &perm1.qr_payload).unwrap(),
        "qr_payload"
    );

    // 2. Reload from disk returns the EXACT SAME identity & permanent 3-form codes
    let (mgr2, id2, meta2) = SovereignPairManager::load_or_init(
        &state_path,
        "https://other.example:443".to_string(),
        1_800_000_050,
    )
    .unwrap();
    assert!(!meta2.recovered_from_backup);
    assert_eq!(id1.pubkey_hex(), id2.pubkey_hex());
    let perm2 = mgr2.export_permanent_view(&id2, None).unwrap();
    assert_eq!(perm1.short_code, perm2.short_code);
    assert_eq!(perm1.pair_link, perm2.pair_link);
    assert_eq!(perm1.qr_payload, perm2.qr_payload);

    // 3. Pair peer A -> PendingApproval -> Approve -> Regenerate -> Old code rejected, Peer A intact!
    let mut engine = MeshEngine::from_sovereign(
        id2,
        mgr2,
        MeshNetworkConfig::zero_account("w18a-net", "secret"),
    );
    let peer_a = PeerIdentity::from_seed(&[11u8; 32]).unwrap();
    let peer_b = PeerIdentity::from_seed(&[22u8; 32]).unwrap();

    let req_a = engine
        .submit_permanent_pair_request(
            &perm1.short_code,
            peer_a.pubkey_hex(),
            "MacBook-Pro",
            1_800_000_100,
        )
        .unwrap();
    assert_eq!(req_a.state, PeerLifecycleState::PendingApproval);
    // Unapproved peer MUST NOT be in trusted peers or live MeshEngine peers!
    assert!(engine.sovereign.trusted_peer(&req_a.peer_id).is_none());
    assert!(engine.list_peers().is_empty());

    let approved_a = engine
        .approve_pending_peer(&req_a.request_id, true, 1_800_000_110)
        .unwrap();
    assert_eq!(approved_a.lifecycle_state, PeerLifecycleState::Connected);
    assert!(approved_a.is_own_device);
    assert!(approved_a.egress_allowed);
    assert_eq!(engine.list_peers().len(), 1);

    // Submit peer B with old code, then regenerate -> peer B pending invalidated, old codes rejected, peer A preserved!
    let _req_b = engine
        .submit_permanent_pair_request(
            &perm1.qr_payload,
            peer_b.pubkey_hex(),
            "Phone",
            1_800_000_120,
        )
        .unwrap();
    let perm_regen = engine
        .regenerate_permanent_pairing(None, 1_800_000_130)
        .unwrap();
    assert_eq!(perm_regen.pair_epoch, 2);
    assert_ne!(perm_regen.short_code, perm1.short_code);
    assert_ne!(perm_regen.pair_link, perm1.pair_link);
    assert!(engine.sovereign.list_pending().is_empty());
    // Old codes MUST fail!
    assert!(
        engine
            .submit_permanent_pair_request(
                &perm1.short_code,
                peer_b.pubkey_hex(),
                "Phone",
                1_800_000_140
            )
            .is_err()
    );
    assert!(
        engine
            .submit_permanent_pair_request(
                &perm1.pair_link,
                peer_b.pubkey_hex(),
                "Phone",
                1_800_000_140
            )
            .is_err()
    );
    // Trusted peer A MUST remain untouched!
    assert_eq!(
        engine
            .sovereign
            .trusted_peer(&approved_a.peer_id)
            .unwrap()
            .lifecycle_state,
        PeerLifecycleState::Connected
    );

    // 4. Corrupt primary file -> reload recovers healthy `.bak`!
    assert!(backup_path_for(&state_path).exists());
    fs::write(&state_path, b"{corrupt-json").unwrap();
    let (mgr_bak, id_bak, meta_bak) = SovereignPairManager::load_or_init(
        &state_path,
        "https://relay.flx.example:443".to_string(),
        1_800_000_200,
    )
    .unwrap();
    assert!(meta_bak.recovered_from_backup);
    assert_eq!(id_bak.pubkey_hex(), id1.pubkey_hex());
    assert!(mgr_bak.trusted_peer(&approved_a.peer_id).is_some());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn three_state_peer_lifecycle_disconnect_reconnect_forget_and_reject() {
    let mut engine = MeshEngine::default();
    let perm = engine.export_permanent_pairing(None).unwrap();
    let peer_friend = PeerIdentity::from_seed(&[33u8; 32]).unwrap();
    let peer_denied = PeerIdentity::from_seed(&[44u8; 32]).unwrap();

    // 1. Reject flow never admits peer
    let req_denied = engine
        .submit_permanent_pair_request(&perm.pair_link, peer_denied.pubkey_hex(), "Unknown", 100)
        .unwrap();
    let rejected = engine
        .sovereign
        .reject_pending(&req_denied.request_id)
        .unwrap();
    assert_eq!(rejected.peer_id, peer_denied.node_id());
    assert!(
        engine
            .sovereign
            .trusted_peer(peer_denied.node_id())
            .is_none()
    );

    // 2. Approve friend (`is_own_device = false`) + expose port ACL for friend
    let req = engine
        .submit_permanent_pair_request(&perm.qr_payload, peer_friend.pubkey_hex(), "Friend-PC", 200)
        .unwrap();
    let trusted = engine
        .approve_pending_peer(&req.request_id, false, 210)
        .unwrap();
    assert!(!trusted.is_own_device);
    assert_eq!(trusted.lifecycle_state, PeerLifecycleState::Connected);
    assert!(trusted.egress_allowed);
    engine
        .expose_port(18080, vec![trusted.peer_id.clone()], "demo", false)
        .unwrap();
    assert!(engine.acl.authorize(18080, &trusted.peer_id).is_ok());

    // 3. Disconnect cuts live Liquid egress immediately while keeping permanent trust record
    let disc = engine
        .disconnect_trusted_peer(&trusted.peer_id, 300)
        .unwrap();
    assert_eq!(disc.lifecycle_state, PeerLifecycleState::Disconnected);
    assert!(!disc.egress_allowed);
    assert_eq!(engine.liquid.status_snapshot(300_000).paired_nodes_count, 1); // local only

    // 4. Reconnect restores Connected state & Liquid peer with ZERO re-scanning
    let recon = engine
        .reconnect_trusted_peer(&trusted.peer_id, 400)
        .unwrap();
    assert_eq!(recon.lifecycle_state, PeerLifecycleState::Connected);
    assert!(recon.egress_allowed);
    assert_eq!(engine.liquid.status_snapshot(400_000).paired_nodes_count, 2); // local + friend

    // 5. Forget permanently revokes trust, live peer, Liquid graph & PortExposureAcl
    let forgotten = engine.forget_trusted_peer(&trusted.peer_id).unwrap();
    assert_eq!(forgotten.peer_id, trusted.peer_id);
    assert!(engine.sovereign.trusted_peer(&trusted.peer_id).is_none());
    assert!(engine.list_peers().is_empty());
    assert_eq!(engine.liquid.status_snapshot(500_000).paired_nodes_count, 1);
    // Subsequent reconnect MUST fail with NOT_FOUND!
    assert!(
        engine
            .reconnect_trusted_peer(&trusted.peer_id, 600)
            .is_err()
    );
}
