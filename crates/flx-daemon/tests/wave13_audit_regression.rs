//! Wave 13A Independent Audit Negative-Control Regression Suite (`flx-daemon` & `flx-core`):
//! - P1-2: `UnifiedDnsEngine` rejects leading/trailing control & whitespace characters BEFORE
//!   trimming, enforces strict RFC-1035 domain label syntax, and blocks bare `flx.mesh`
//!   / `.flx.mesh` from ever entering the Fake-IP pool.
//! - P1-3: `dns.resolve` enforces L-010 fail-closed `parse_plane_context` and rejects
//!   `UntrustedExternal` callers (`UNAUTHORIZED`) before mutating/evicting `FakeIpPool`,
//!   matched against `contracts/rpc-contract-vectors.json`; `dns.stats` validates plane
//!   context fail-closed.
//! - P2-3: `sync_mesh_dns_records` prunes removed/revoked Mesh peers from `*.flx.mesh` while
//!   preserving explicitly registered private records.

use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;
use std::time::Duration;

use flx_core::{DnsResolutionSource, UnifiedDnsEngine};
use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use flx_i18n::ResponseCode;
use flx_mesh::{MeshLinkTruth, MeshPeerRecord, PublicPeerIdentity, UniversalMeshProvider};
use serde_json::{Value, json};

async fn spawn_daemon(dir: PathBuf) -> (DaemonHandle, DaemonClient) {
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("flx.sock");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_millis(200),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock, handle.token.clone(), Some("en".to_string()));
    (handle, client)
}

#[test]
fn regression_p1_2_unified_dns_pretrim_controls_rfc1035_and_bare_flx_mesh_guards() {
    let engine = UnifiedDnsEngine::default();
    let overlong_label = format!("{}.example.com", "a".repeat(64));
    let overlong_domain = format!(
        "{}.{}.{}.{}.com",
        "a".repeat(63),
        "b".repeat(63),
        "c".repeat(63),
        "d".repeat(63)
    );

    // 1. Pre-trim control/whitespace chars & malformed RFC-1035 strings MUST fail with InvalidArgument
    let invalid_inputs: &[&str] = &[
        "",
        "   ",
        "gemini.google.com\r\n",
        "\ngemini.google.com",
        " gemini.google.com",
        "gemini.google.com ",
        "\tgemini.google.com",
        "gemini.google.com\u{0085}",
        "gemini.google.com\u{2028}",
        "gemini\x00.google.com",
        ".flx.mesh",
        "..flx.mesh",
        ".example.com",
        "example.com..",
        ".",
        "a..b.example.com",
        "-leading.example.com",
        "trailing-.example.com",
        "bad_underscore.example.com",
        "http://evil.example.com/path",
        "user@evil.example.com",
        "evil.example.com:443",
        "evil.example.com?q=1",
        "evil.example.com#frag",
        "evil\\slash.example.com",
        &overlong_label,
        &overlong_domain,
    ];
    for raw in invalid_inputs {
        let err = engine
            .resolve(raw)
            .expect_err(&format!("expected InvalidArgument for {raw:?}"));
        assert_eq!(
            err.code,
            ResponseCode::InvalidArgument,
            "input {raw:?} must fail with InvalidArgument"
        );
        assert!(
            engine.allocate_fake_ip(raw).is_err(),
            "allocate_fake_ip must reject {raw:?}"
        );
    }

    // 2. Bare `flx.mesh` / `flx.mesh.` and private apexes MUST NEVER enter Fake-IP pool
    for bare_private in ["flx.mesh", "flx.mesh.", "FLX.MESH", "local", "internal"] {
        let err = engine
            .resolve(bare_private)
            .expect_err(&format!("bare private {bare_private:?} must not resolve"));
        assert_eq!(err.code, ResponseCode::NotFound);
        assert!(engine.allocate_fake_ip(bare_private).is_err());
    }

    assert_eq!(
        engine.stats().fake_ip_entries,
        0,
        "no invalid or bare private input may ever allocate a Fake-IP entry"
    );

    // 3. Valid FQDN trailing dot & IP literals still work cleanly
    let fqdn = engine.resolve("Gemini.Google.COM.").unwrap();
    assert_eq!(fqdn.canonical_host, "gemini.google.com");
    assert!(fqdn.fake_ip);
    let v4 = engine.resolve("127.0.0.1").unwrap();
    assert_eq!(v4.source, DnsResolutionSource::IpLiteral);
    let v6 = engine.resolve("::1").unwrap();
    assert_eq!(v6.source, DnsResolutionSource::IpLiteral);
}

#[tokio::test]
async fn regression_p1_3_and_p2_3_dns_taint_guard_plane_validation_and_mesh_pruning() {
    let dir = std::env::temp_dir().join(format!("flx-w13-audit-{}", std::process::id()));
    let (handle, client) = spawn_daemon(dir.clone()).await;

    let vectors_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contracts/rpc-contract-vectors.json");
    let vectors: Value =
        serde_json::from_str(&std::fs::read_to_string(&vectors_path).unwrap()).unwrap();
    let res_spec = &vectors["rpc_methods"]["dns.resolve"];

    // 1. Contract vector taint rejection: UntrustedExternal MUST return UNAUTHORIZED
    let tainted = client
        .call("dns.resolve", res_spec["taint_rejection_params"].clone())
        .await;
    assert_eq!(tainted.code, ResponseCode::Unauthorized);
    assert_eq!(
        serde_json::to_value(tainted.code).unwrap(),
        res_spec["taint_expected_code"]
    );

    // Untrusted flood cannot allocate or evict ANY Fake-IP entry
    for i in 0..10usize {
        let r = client
            .call(
                "dns.resolve",
                json!({
                    "domain": format!("flood-{i}.evil.example"),
                    "actor_kind": "ai",
                    "actor_id": "ext",
                    "trust": "untrusted_external"
                }),
            )
            .await;
        assert_eq!(r.code, ResponseCode::Unauthorized);
    }
    let stats_after_taint = handle.runtime.dns.stats();
    assert_eq!(stats_after_taint.fake_ip_entries, 0);
    assert_eq!(stats_after_taint.total_queries, 0);

    // 2. Fail-closed L-010 plane context validation on BOTH `dns.resolve` and `dns.stats`
    for bad_plane in [
        json!({ "domain": "gemini.google.com", "trust": 123 }),
        json!({ "domain": "gemini.google.com", "trust": "bogus_trust" }),
        json!({ "domain": "gemini.google.com", "client_plane": 42 }),
        json!({ "domain": "gemini.google.com", "qos_class": "nonexistent_qos" }),
    ] {
        assert_eq!(
            client.call("dns.resolve", bad_plane.clone()).await.code,
            ResponseCode::InvalidArgument
        );
        assert_eq!(
            client.call("dns.stats", bad_plane).await.code,
            ResponseCode::InvalidArgument
        );
    }

    // 3. P2-3: Removed/revoked Mesh peers MUST be pruned from `*.flx.mesh` on sync,
    //    while manually registered private Mesh entries remain preserved.
    handle
        .runtime
        .dns
        .register_mesh_peer("manual-nas", IpAddr::V4(Ipv4Addr::new(100, 64, 0, 99)))
        .unwrap();
    let peer_id = "peer-ephemeral-01".to_string();
    {
        let mut mesh = handle.runtime.mesh.write().await;
        mesh.upsert_peer(MeshPeerRecord {
            identity: PublicPeerIdentity {
                node_id: peer_id.clone(),
                pubkey_hex: "00".repeat(32),
                pubkey_fingerprint: "11".repeat(16),
                hostname: "ephemeral-mac".to_string(),
                virtual_ip: IpAddr::V4(Ipv4Addr::new(100, 64, 1, 23)),
                provider: UniversalMeshProvider::FlxNative,
            },
            endpoints: Vec::new(),
            link_truth: MeshLinkTruth::DirectVerified,
            last_rtt_ms: Some(12),
            advertised_subnets: Vec::new(),
        });
    }
    let live = client
        .call("dns.resolve", json!({ "domain": "ephemeral-mac.flx.mesh" }))
        .await;
    assert_eq!(live.code, ResponseCode::Ok);
    assert_eq!(live.facts["resolution"]["ip"], json!("100.64.1.23"));

    // Remove peer from MeshEngine -> next `dns.resolve` MUST prune & return NotFound
    assert!(handle.runtime.mesh.write().await.remove_peer(&peer_id));
    let pruned = client
        .call("dns.resolve", json!({ "domain": "ephemeral-mac.flx.mesh" }))
        .await;
    assert_eq!(pruned.code, ResponseCode::NotFound);

    // Manually registered `manual-nas.flx.mesh` stays intact
    let manual = client
        .call("dns.resolve", json!({ "domain": "manual-nas.flx.mesh" }))
        .await;
    assert_eq!(manual.code, ResponseCode::Ok);
    assert_eq!(manual.facts["resolution"]["ip"], json!("100.64.0.99"));

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
