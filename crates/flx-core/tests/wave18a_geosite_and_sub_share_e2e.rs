//! Wave 18A-Core E2E & security regression tests for `flx-core`:
//! 1. GeoIP/GeoSite safe rule-pack loader (SHA-256 verification, pre-read `meta.len()` OOM guard,
//!    symlink `O_NOFOLLOW` refusal, `0600` `.bak` atomic persistence & disaster recovery, hot-reload).
//! 2. Sovereign subscription sharing (`is_own_device`, `SubSummaryView` redaction, `nodes_only` URL
//!    stripping, `full` encrypted bundle seal/unseal, instant revocation, `0600` `.bak` persistence).

use std::collections::BTreeMap;
use std::fs;
use std::net::IpAddr;
use std::sync::atomic::{AtomicU64, Ordering};

use flx_core::{
    GeoPackSnapshot, GeoPackSource, GeoPackStore, MAX_GEO_PACK_BYTES, OutboundNode,
    OutboundProtocol, SubShareMode, SubShareRequestState, SubShareStore, SubscriptionMeta,
    backup_path_for, load_geo_pack_with_recovery, load_sub_share_store_with_recovery,
    save_geo_pack_atomic, save_sub_share_store_atomic, unseal_full_sync_bundle,
};

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_dir(prefix: &str) -> std::path::PathBuf {
    let n = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("flx-w18a-core-{prefix}-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn geosite_sha256_oom_guard_symlink_refusal_atomic_bak_and_hot_reload() {
    let dir = temp_dir("geosite");
    let pack_path = dir.join("geo-pack.json");

    // 1. Built-in verified bundle works out of the box
    let store = GeoPackStore::default();
    let base_view = store.status_view();
    assert!(base_view.loaded && base_view.integrity_verified);
    assert_eq!(base_view.source, GeoPackSource::Builtin);
    assert_eq!(base_view.sha256.len(), 64);
    assert_eq!(store.snapshot().lookup_domain("www.baidu.com"), Some("CN"));
    assert_eq!(
        store
            .snapshot()
            .lookup_ip("114.114.114.114".parse::<IpAddr>().unwrap()),
        Some("CN")
    );

    // 2. Build v2 pack, save atomically (0600), hot-reload with expected SHA-256
    let v2 = GeoPackSnapshot::build_verified(
        "2026.12.16-v2",
        1_800_000_000,
        &[("198.51.100.0/24", "CUSTOM_US"), ("2001:db8::/32", "LAB6")],
        &[("custom.example", "CUSTOM_US"), ("openai.com", "AI")],
        GeoPackSource::Disk,
        false,
    )
    .unwrap();
    let v2_bytes = v2.to_canonical_json_bytes().unwrap();
    store.set_path(pack_path.clone());
    let reloaded = store
        .hot_reload_from_bytes(&v2_bytes, Some(&v2.sha256), true)
        .unwrap();
    assert_eq!(reloaded.pack_version, "2026.12.16-v2");
    assert_eq!(reloaded.source, GeoPackSource::Disk);
    assert_eq!(
        store.snapshot().lookup_domain("api.custom.example"),
        Some("CUSTOM_US")
    );
    assert_eq!(
        store
            .snapshot()
            .lookup_ip("198.51.100.42".parse::<IpAddr>().unwrap()),
        Some("CUSTOM_US")
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&pack_path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    // 3. Save v3 so v2 rotates into `.bak`, then tamper primary -> MUST reject SHA-256 mismatch & recover `.bak`!
    let v3 = GeoPackSnapshot::build_verified(
        "2026.12.16-v3",
        1_800_000_100,
        &[("203.0.113.0/24", "JP")],
        &[("jp.example", "JP")],
        GeoPackSource::Disk,
        false,
    )
    .unwrap();
    save_geo_pack_atomic(&pack_path, &v3).unwrap();
    assert!(backup_path_for(&pack_path).exists());

    // Tamper 1 byte in primary JSON domain without updating payload_sha256
    let tampered = fs::read_to_string(&pack_path)
        .unwrap()
        .replace("jp.example", "xx.example");
    fs::write(&pack_path, tampered.as_bytes()).unwrap();

    // Direct byte reload MUST fail closed & leave active store untouched!
    assert!(
        store
            .hot_reload_from_bytes(tampered.as_bytes(), None, false)
            .is_err()
    );
    assert_eq!(store.status_view().pack_version, "2026.12.16-v2");

    // Disk load MUST detect primary SHA-256 tamper and recover healthy v2 from `.bak`!
    let recovered = load_geo_pack_with_recovery(&pack_path, None)
        .unwrap()
        .expect("recovered from .bak");
    assert!(recovered.recovered_from_backup);
    assert_eq!(recovered.source, GeoPackSource::DiskBakRecovered);
    assert_eq!(recovered.pack_version, "2026.12.16-v2");

    // 4. Pre-read `meta.len() > MAX_GEO_PACK_BYTES` OOM guard (sparse oversized file)
    let huge_path = dir.join("huge-geo.json");
    let f = fs::File::create(&huge_path).unwrap();
    f.set_len(MAX_GEO_PACK_BYTES + 4096).unwrap();
    drop(f);
    let huge_err = load_geo_pack_with_recovery(&huge_path, None).unwrap_err();
    assert!(huge_err.to_string().contains("exceeds cap"));

    // 5. Symlink `O_NOFOLLOW` refusal (fail-closed, never falls back on PermissionDenied)
    #[cfg(unix)]
    {
        let target = dir.join("real.json");
        save_geo_pack_atomic(&target, &v2).unwrap();
        let sym = dir.join("sym-geo.json");
        std::os::unix::fs::symlink(&target, &sym).unwrap();
        let err = load_geo_pack_with_recovery(&sym, None).unwrap_err();
        assert!(flx_core::config::is_permission_refusal(&err));
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn sovereign_sub_share_redaction_nodes_only_full_seal_and_revoke() {
    let dir = temp_dir("subshare");
    let secret_token = "SUPER_SECRET_SUB_TOKEN_987654321";
    let secret_url = format!("https://private-airport.example/sub?token={secret_token}");
    let subs = vec![
        SubscriptionMeta::new("VIP-Global", &secret_url, 1, None, 1_800_000_000, 86_400).unwrap(),
    ];

    let mut opts = BTreeMap::new();
    opts.insert("sni".into(), "edge.example.com".into());
    opts.insert("password".into(), "NODE_SECRET_PW_XYZ".into());
    opts.insert("subscription_url".into(), secret_url.clone());
    opts.insert(
        "origin_url".into(),
        format!("https://leak.example/?token={secret_token}"),
    );
    let nodes = vec![OutboundNode {
        name: "US-Edge-01".into(),
        protocol: OutboundProtocol::Vless,
        server: "us-edge.example.com".into(),
        port: 443,
        credential_ref: Some("NODE_SECRET_PW_XYZ".into()),
        transport_options: opts,
        group: Some("VIP-Global".into()),
        last_rtt_ms: Some(42),
    }];

    let mut store = SubShareStore::default();
    // 1. SubSummaryView for non-own peer MUST NOT leak URL, host, token, or password
    let summaries = store.build_summaries(&subs, &nodes, "flx://peer/friend", false);
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].group, "VIP-Global");
    assert_eq!(summaries[0].node_count, 1);
    assert!(!summaries[0].auto_sync_eligible);
    let sum_json = serde_json::to_string(&summaries).unwrap();
    for forbidden in [
        secret_token,
        "private-airport.example",
        "https://",
        "NODE_SECRET_PW_XYZ",
    ] {
        assert!(
            !sum_json.contains(forbidden),
            "SubSummaryView leaked forbidden secret '{forbidden}': {sum_json}"
        );
    }

    // 2. Request + nodes_only approval strictly strips subscription URL/token/passwords!
    let req = store
        .create_request("flx://peer/friend", "VIP-Global", false, 1_800_000_010)
        .unwrap();
    assert_eq!(req.state, SubShareRequestState::Pending);
    assert!(!req.auto_sync_eligible);

    let seal_key = [0x42u8; 32];
    let nodes_only = store
        .respond_request(
            &req.request_id,
            SubShareMode::NodesOnly,
            &subs,
            &nodes,
            &seal_key,
            1_800_000_020,
        )
        .unwrap();
    assert!(nodes_only.url_stripped);
    assert!(!nodes_only.subscription_url_included);
    assert!(nodes_only.encrypted_sync_bundle.is_none());
    assert_eq!(nodes_only.delivered_nodes.len(), 1);
    assert_eq!(nodes_only.delivered_nodes[0].name, "US-Edge-01");
    assert_eq!(
        nodes_only.delivered_nodes[0]
            .transport_options
            .get("sni")
            .map(String::as_str),
        Some("edge.example.com")
    );
    let nodes_only_json = serde_json::to_string(&nodes_only).unwrap();
    for forbidden in [
        secret_token,
        "private-airport.example",
        "leak.example",
        "NODE_SECRET_PW_XYZ",
    ] {
        assert!(
            !nodes_only_json.contains(forbidden),
            "nodes_only delivery leaked '{forbidden}': {nodes_only_json}"
        );
    }

    // 3. Full mode for own device seals authenticated encrypted bundle (never plaintext in JSON!)
    let own_req = store
        .create_request("flx://peer/my-laptop", "VIP-Global", true, 1_800_000_030)
        .unwrap();
    assert!(own_req.auto_sync_eligible);
    let full = store
        .respond_request(
            &own_req.request_id,
            SubShareMode::Full,
            &subs,
            &nodes,
            &seal_key,
            1_800_000_040,
        )
        .unwrap();
    assert!(full.subscription_url_included);
    let bundle = full.encrypted_sync_bundle.as_deref().unwrap();
    assert!(!bundle.contains(secret_token));
    let decrypted =
        unseal_full_sync_bundle(&seal_key, "flx://peer/my-laptop", "VIP-Global", bundle).unwrap();
    assert_eq!(decrypted, secret_url);
    // Wrong key or wrong peer_id MUST fail MAC verification!
    assert!(
        unseal_full_sync_bundle(&[0x99u8; 32], "flx://peer/my-laptop", "VIP-Global", bundle)
            .is_err()
    );
    assert!(unseal_full_sync_bundle(&seal_key, "flx://peer/other", "VIP-Global", bundle).is_err());

    // 4. Atomic 0600 persistence & revocation
    let store_path = dir.join("mesh-sub-shares.json");
    save_sub_share_store_atomic(&store_path, &store).unwrap();
    let (loaded, meta) = load_sub_share_store_with_recovery(&store_path).unwrap();
    assert!(!meta.recovered_from_backup);
    assert_eq!(loaded.list_grants().len(), 2);

    let rev = store
        .revoke(
            None,
            Some("flx://peer/friend"),
            Some("VIP-Global"),
            1_800_000_050,
        )
        .unwrap();
    assert_eq!(rev.revoked_grant_ids.len(), 1);
    assert_eq!(rev.cleared_delivered_nodes_count, 1);
    assert_eq!(rev.remaining_grants_count, 1);

    let _ = fs::remove_dir_all(&dir);
}
