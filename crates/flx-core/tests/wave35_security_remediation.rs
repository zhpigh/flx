//! Wave 35 zero-mock security & regression tests for `flx-core`:
//! - P0-2: Unified `is_non_global_ipv6` + Zone-ID / bracketed IPv6 validation + DNS watchdog.
//! - P1-2: `FeedbackSanitizer` generic `<scheme>://`, `=` word boundary, `verify_clean` parity,
//!   and case-insensitive PEM redaction.
//! - P1-3: `JsonObj::opt_array` / `opt_object` strictness + RSI #09 `.bak` recovery for
//!   `profile.json`, `sub-share.json`, and `geo-pack.json`.

use std::collections::BTreeMap;
use std::fs;
use std::net::{IpAddr, Ipv6Addr};
use std::sync::atomic::{AtomicU64, Ordering};

use flx_core::dns::{DnsAnomalyKind, DnsHealthWatchdog};
use flx_core::host::{extract_canonical_host, is_non_global_ipv6};
use flx_core::{
    FeedbackSanitizer, GeoPackSnapshot, GeoPackSource, JsonObj, OutboundNode, OutboundProtocol,
    Profile, SubShareMode, SubShareStore, SubscriptionMeta, load_geo_pack_with_recovery,
    load_profile_with_recovery, load_sub_share_store_with_recovery, save_geo_pack_atomic,
    save_sub_share_store_atomic,
};
use serde_json::{Value, json};

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

fn temp_dir(label: &str) -> std::path::PathBuf {
    let n = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("flx-w35-core-{label}-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn p0_2_non_global_ipv6_and_zone_id_negative_controls() {
    let non_global = [
        "::1",
        "::",
        "ff02::1",
        "fc00::1",
        "fd12:3456:789a::1",
        "fe80::1",
        "fec0::1",
        "64:ff9b::127.0.0.1",
        "64:ff9b:1::10.0.0.1",
        "::127.0.0.1",
        "::ffff:127.0.0.1",
        "::ffff:0:127.0.0.1",
        "::ffff:0:10.0.0.1",
        "2002:7f00:0001::1",
        "2002:a9fe:a9fe::1",
        "2001:0000:4136:e378:8000:63bf:3fff:fdd2",
        "100::1",
        "2001:2::1",
        "2001:db8::1",
        "2001:10::1",
        "2001:20::1",
    ];
    let wd = DnsHealthWatchdog::default();
    for raw in non_global {
        let v6: Ipv6Addr = raw.parse().unwrap();
        assert!(is_non_global_ipv6(v6), "{raw} must be non-global IPv6");
        assert!(
            wd.inspect_answer(IpAddr::V6(v6), true).is_some(),
            "watchdog must flag {raw}"
        );
    }

    for global in ["2606:4700:4700::1111", "2001:4860:4860::8888", "2001:1::1"] {
        let v6: Ipv6Addr = global.parse().unwrap();
        assert!(!is_non_global_ipv6(v6), "{global} must be global IPv6");
        assert_eq!(wd.inspect_answer(IpAddr::V6(v6), true), None);
    }

    assert_eq!(
        wd.inspect_answer(IpAddr::V6("2002:7f00:0001::1".parse().unwrap()), true),
        Some(DnsAnomalyKind::PoisonedAnswer)
    );

    for bad_target in [
        "http://[fe80::1%eth0]/sub",
        "http://[::1%25lo0]/sub",
        "[fe80::1%eth0]:443",
        "[::1%lo0]",
        "http://[not-an-ipv6]/sub",
        "http://[2001:db8::1.]/sub",
    ] {
        assert!(
            extract_canonical_host(bad_target).is_err(),
            "extract_canonical_host must reject {bad_target}"
        );
    }
    assert_eq!(
        extract_canonical_host("https://[2606:4700:4700::1111]:443/sub").unwrap(),
        "2606:4700:4700::1111"
    );
}

#[test]
fn p1_2_feedback_sanitizer_generic_uri_kv_pem_and_verify_clean_parity() {
    let sanitizer = FeedbackSanitizer::default();

    let raw = concat!(
        "flx://pair?relay=relay.private.example:443&t=secret ",
        "anytls://pass@jp.node.example:443 ",
        "socks5h://user:pass@203.0.113.5:1080 ",
        "ssh://root:pw@203.0.113.5:22 ",
        "tls://8.8.8.8:853 ",
        "src=203.0.113.42:54321 ",
        "ip=198.51.100.7 ",
        "dns=1.1.1.1 ",
        "relay=jp01.private.example:443 ",
        "id=550e8400-e29b-41d4-a716-446655440000 ",
        "k=ghp_1234567890abcdef ",
        "wg=YWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWE= ",
        "-----begin private key-----\nMIIEvAIBADANBgkqhkiG9w0BAQEF\n-----end private key-----"
    );
    let (clean, report) = sanitizer.sanitize_text(raw, 1000);
    assert!(report.total_redactions >= 13);
    sanitizer
        .verify_clean(&clean)
        .expect("sanitized output must pass verify_clean");
    for needle in [
        "://",
        "relay.private.example",
        "jp.node.example",
        "203.0.113.5",
        "8.8.8.8",
        "203.0.113.42",
        "198.51.100.7",
        "1.1.1.1",
        "jp01.private.example",
        "550e8400-e29b-41d4-a716-446655440000",
        "ghp_1234567890abcdef",
        "YWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWFhYWE=",
        "begin private key",
    ] {
        assert!(
            !clean.contains(needle),
            "needle '{needle}' leaked in {clean}"
        );
    }
    assert!(clean.contains("wg=[REDACTED_WG_KEY]"));

    // Independent verify_clean negative controls (raw bypass attempts without sanitize_text)
    let raw_bypasses = [
        r#"{"s":"flx://pair?relay=r.example:443&t=sec"}"#,
        r#"{"s":"anytls://pw@jp.node.example:443"}"#,
        r#"{"s":"socks5h://u:p@203.0.113.5:1080"}"#,
        r#"{"s":"ssh://root:pw@203.0.113.5:22"}"#,
        r#"{"s":"tls://8.8.8.8:853"}"#,
        r#"{"s":"src=203.0.113.42:54321"}"#,
        r#"{"s":"ip=198.51.100.7"}"#,
        r#"{"s":"dns=1.1.1.1"}"#,
        r#"{"s":"relay=jp01.private.example:443"}"#,
        r#"{"s":"id=550e8400-e29b-41d4-a716-446655440000"}"#,
        r#"{"s":"k=ghp_1234567890abcdef"}"#,
        r#"{"s":"ghp_1234567890abcdef"}"#,
        r#"{"s":"sk-live9876543210abcdef"}"#,
        r#"{"s":"AKIAIOSFODNN7EXAMPLE"}"#,
        r#"{"s":"xoxb-1234567890-abcdef"}"#,
        r#"{"s":"550e8400-e29b-41d4-a716-446655440000"}"#,
        r#"{"s":"[REDACTED_FAKE]evil.example"}"#,
        r#"{"s":"[REDACTED_IP=203.0.113.5]"}"#,
        r#"{"s":"Bearer [REDACTED_FAKE]raw_leak"}"#,
        r#"{"s":"-----begin private key-----\nabc\n-----end private key-----"}"#,
    ];
    for bypass in raw_bypasses {
        assert!(
            sanitizer.verify_clean(bypass).is_err(),
            "verify_clean must reject raw bypass: {bypass}"
        );
    }
}

#[test]
fn p1_3_json_obj_strict_opt_array_and_opt_object_and_bak_recovery() {
    // 1. Direct JsonObj strictness
    let v = json!({
        "arr": [1, 2],
        "obj": {"a": "b"},
        "null_v": null,
        "bad_arr": {"not": "array"},
        "bad_obj": 123
    });
    let o = JsonObj::from_value(&v, false).unwrap();
    assert_eq!(o.opt_array("arr").unwrap().unwrap().len(), 2);
    assert_eq!(o.opt_object("obj").unwrap().unwrap().len(), 1);
    assert!(o.opt_array("missing").unwrap().is_none());
    assert!(o.opt_array("null_v").unwrap().is_none());
    assert!(o.opt_object("missing").unwrap().is_none());
    assert!(o.opt_object("null_v").unwrap().is_none());
    assert!(o.opt_array("bad_arr").is_err());
    assert!(o.opt_object("bad_obj").is_err());

    let dir = temp_dir("bak-recovery");

    // 2. Profile: corrupt `transport_options: 123` MUST trigger .bak recovery
    let prof_path = dir.join("profile.json");
    let mut healthy_prof = Profile::default();
    let mut opts = BTreeMap::new();
    opts.insert("sni".to_string(), "edge.example".to_string());
    healthy_prof.nodes.push(OutboundNode {
        name: "hk-01".to_string(),
        protocol: OutboundProtocol::Vless,
        server: "198.51.100.10".to_string(),
        port: 443,
        credential_ref: None,
        transport_options: opts,
        group: None,
        last_rtt_ms: None,
    });
    healthy_prof.save_to_file(&prof_path).unwrap();
    healthy_prof.save_to_file(&prof_path).unwrap(); // rotate healthy primary -> .bak
    let mut corrupt_prof: Value = serde_json::from_slice(&fs::read(&prof_path).unwrap()).unwrap();
    corrupt_prof["nodes"][2]["transport_options"] = json!(123);
    fs::write(&prof_path, serde_json::to_vec(&corrupt_prof).unwrap()).unwrap();
    let (rec_prof, prof_meta) = load_profile_with_recovery(&prof_path).unwrap();
    assert!(prof_meta.recovered_from_backup);
    let hk = rec_prof.nodes.iter().find(|n| n.name == "hk-01").unwrap();
    assert_eq!(
        hk.transport_options.get("sni").map(String::as_str),
        Some("edge.example")
    );

    // 3. SubShareStore: corrupt `grants: {}` MUST trigger .bak recovery
    let share_path = dir.join("sub-share.json");
    let mut store = SubShareStore::default();
    let subs = vec![
        SubscriptionMeta::new(
            "work",
            "https://sub.example/api?token=sec",
            1,
            None,
            1_700_000_000,
            3600,
        )
        .unwrap(),
    ];
    let nodes = vec![OutboundNode {
        name: "hk-01".to_string(),
        protocol: OutboundProtocol::Vless,
        server: "198.51.100.10".to_string(),
        port: 443,
        credential_ref: None,
        transport_options: BTreeMap::new(),
        group: Some("work".to_string()),
        last_rtt_ms: None,
    }];
    let req = store
        .create_request("flx://peer/aabb", "work", true, 1_700_000_000)
        .unwrap();
    let seal_key = [0x42u8; 32];
    store
        .respond_request(
            &req.request_id,
            SubShareMode::NodesOnly,
            &subs,
            &nodes,
            &seal_key,
            1_700_000_010,
        )
        .unwrap();
    save_sub_share_store_atomic(&share_path, &store).unwrap();
    save_sub_share_store_atomic(&share_path, &store).unwrap(); // create healthy .bak
    let mut corrupt_share: Value = serde_json::from_slice(&fs::read(&share_path).unwrap()).unwrap();
    corrupt_share["grants"] = json!({});
    fs::write(&share_path, serde_json::to_vec(&corrupt_share).unwrap()).unwrap();
    let (rec_share, share_meta) = load_sub_share_store_with_recovery(&share_path).unwrap();
    assert!(share_meta.recovered_from_backup);
    assert_eq!(rec_share.list_grants().len(), 1);
    assert_eq!(rec_share.list_requests().len(), 1);

    // 4. GeoPackSnapshot: corrupt `geoip_cidrs: "corrupt"` MUST trigger .bak recovery
    let geo_path = dir.join("geo-pack.json");
    let healthy_geo = GeoPackSnapshot::build_verified(
        "2026.12.17-v1",
        1_800_000_000,
        &[("198.51.100.0/24", "US")],
        &[("example.org", "US")],
        GeoPackSource::Disk,
        false,
    )
    .unwrap();
    save_geo_pack_atomic(&geo_path, &healthy_geo).unwrap();
    save_geo_pack_atomic(&geo_path, &healthy_geo).unwrap(); // create healthy .bak
    let mut corrupt_geo: Value = serde_json::from_slice(&fs::read(&geo_path).unwrap()).unwrap();
    corrupt_geo["geoip_cidrs"] = json!("corrupt");
    fs::write(&geo_path, serde_json::to_vec(&corrupt_geo).unwrap()).unwrap();
    let rec_geo = load_geo_pack_with_recovery(&geo_path, None)
        .unwrap()
        .expect("must recover geo pack from .bak");
    assert_eq!(rec_geo.source, GeoPackSource::DiskBakRecovered);
    assert_eq!(
        rec_geo.lookup_ip("198.51.100.42".parse::<IpAddr>().unwrap()),
        Some("US")
    );

    let _ = fs::remove_dir_all(&dir);
}
