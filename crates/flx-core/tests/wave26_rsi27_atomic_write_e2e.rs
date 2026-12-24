//! Wave 26 negative-control & RSI #27 concurrent atomic write test suite:
//! 1. `dialer-proxy` cycle rejection (self-loop, 2-hop, 3-hop);
//! 2. Malicious `path` traversal rejection + `rule-providers` payload parsing;
//! 3. RSI #27 multi-threaded concurrent atomic writes (`.tmp.<pid>.<atomic_seq>` + symlink guard).

use std::fs;
use std::sync::Arc;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use flx_core::config::clash::parse_clash_yaml_report;
use flx_core::config::clash_providers::{
    RuleProviderBehavior, parse_rule_provider_payload, validate_provider_relative_path,
};
use flx_core::config::persistence::{is_permission_refusal, write_atomic_file_no_backup};
use flx_core::routing::{GeoPackSnapshot, GeoPackSource, save_geo_pack_atomic};
use flx_core::{OutboundNode, OutboundProtocol, Profile};

#[test]
fn dialer_proxy_cycles_and_provider_path_traversal_are_strictly_rejected() {
    let self_loop = r#"
proxies:
  - { name: "A", type: vless, server: 1.1.1.1, port: 443, uuid: u1, dialer-proxy: "A" }
"#;
    assert!(parse_clash_yaml_report(self_loop).is_err());

    let two_cycle = r#"
proxies:
  - { name: "A", type: vless, server: 1.1.1.1, port: 443, uuid: u1, dialer-proxy: "B" }
  - { name: "B", type: trojan, server: 1.1.1.2, port: 443, password: p1, dialer-proxy: "A" }
"#;
    let err = parse_clash_yaml_report(two_cycle).unwrap_err();
    assert!(err.to_string().contains("cycle"));

    let three_cycle = r#"
proxies:
  - { name: "A", type: vless, server: 1.1.1.1, port: 443, uuid: u1, dialer-proxy: "B" }
  - { name: "B", type: trojan, server: 1.1.1.2, port: 443, password: p1, dialer-proxy: "C" }
  - { name: "C", type: ss, server: 1.1.1.3, port: 8388, cipher: aes-128-gcm, password: p2, dialer-proxy: "A" }
"#;
    assert!(parse_clash_yaml_report(three_cycle).is_err());

    for evil in [
        "../../etc/passwd",
        "/etc/shadow",
        "providers/../../../root/.ssh/id_rsa",
        "rules\\..\\evil.yaml",
        "C:\\Windows\\system.ini",
        "~/secret.yaml",
        "rules/bad\0name.yaml",
    ] {
        assert!(
            validate_provider_relative_path(evil).is_err(),
            "malicious provider path must be rejected: {evil}"
        );
    }

    let evil_yaml = r#"
proxies:
  - { name: "ok", type: vless, server: 1.1.1.1, port: 443, uuid: u1 }
rule-providers:
  evil:
    type: file
    behavior: domain
    path: "../../etc/passwd"
"#;
    assert!(parse_clash_yaml_report(evil_yaml).is_err());

    let dom_rules = parse_rule_provider_payload(
        "ads",
        RuleProviderBehavior::Domain,
        "payload:\n  - '+.tracker.test'\n  - 'exact.ads.test'\n",
        "REJECT",
    )
    .unwrap();
    assert_eq!(dom_rules.len(), 2);
    assert_eq!(dom_rules[0].outbound, "reject");

    let cidr_rules = parse_rule_provider_payload(
        "cn",
        RuleProviderBehavior::IpCidr,
        "payload:\n  - '114.114.114.0/24'\n  - '2400:3200::/32'\n",
        "DIRECT",
    )
    .unwrap();
    assert_eq!(cidr_rules.len(), 2);

    let classic_rules = parse_rule_provider_payload(
        "classic",
        RuleProviderBehavior::Classical,
        "payload:\n  - DOMAIN-KEYWORD,anthropic\n  - DST-PORT,443\n",
        "PROXY",
    )
    .unwrap();
    assert_eq!(classic_rules.len(), 2);
}

#[test]
fn rsi27_concurrent_atomic_writes_never_race_or_corrupt_files() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "flx-rsi27-atomic-race-{}-{nanos}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let profile_path = Arc::new(dir.join("profile.json"));
    let geo_path = Arc::new(dir.join("geo-pack.json"));
    let raw_state_path = Arc::new(dir.join("state.json"));

    let mut handles = Vec::new();
    for tid in 0..8u32 {
        let p_path = Arc::clone(&profile_path);
        let g_path = Arc::clone(&geo_path);
        let s_path = Arc::clone(&raw_state_path);
        handles.push(thread::spawn(move || {
            for iter in 0..25u32 {
                let mut prof = Profile::default();
                prof.nodes.push(OutboundNode::new(
                    format!("node-{tid}-{iter}"),
                    OutboundProtocol::Vless,
                    "198.51.100.1",
                    443,
                    None,
                    Default::default(),
                ));
                prof.save_to_file(&p_path)
                    .expect("concurrent profile atomic save must succeed");

                let snap = GeoPackSnapshot::build_verified(
                    &format!("v-{tid}-{iter}"),
                    1_700_000_000 + u64::from(iter),
                    &[("114.114.114.0/24", "CN")],
                    &[("qq.com", "CN")],
                    GeoPackSource::Disk,
                    false,
                )
                .unwrap();
                save_geo_pack_atomic(&g_path, &snap)
                    .expect("concurrent geo pack atomic save must succeed");

                let payload = format!(r#"{{"tid":{tid},"iter":{iter}}}"#);
                write_atomic_file_no_backup(&s_path, payload.as_bytes())
                    .expect("concurrent atomic no-backup write must succeed");
            }
        }));
    }
    for h in handles {
        h.join().expect("worker thread must not panic");
    }

    let loaded_profile = Profile::load_from_file(&profile_path).expect("profile intact");
    assert!(loaded_profile.nodes.len() >= 3);
    let loaded_geo = flx_core::load_geo_pack_with_recovery(&geo_path, None)
        .expect("geo intact")
        .expect("geo exists");
    assert!(loaded_geo.pack_version.starts_with("v-"));
    let state_bytes = fs::read(&*raw_state_path).unwrap();
    let _: serde_json::Value = flx_core::parse_json_utf8(&state_bytes).expect("state JSON intact");

    for entry in fs::read_dir(&dir).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(
            !name.contains(".tmp."),
            "leftover temp file must not remain after atomic rename: {name}"
        );
    }

    #[cfg(unix)]
    {
        let victim = dir.join("victim.txt");
        fs::write(&victim, b"keep-me").unwrap();
        let link = dir.join("symlink-target.json");
        std::os::unix::fs::symlink(&victim, &link).unwrap();
        let err = write_atomic_file_no_backup(&link, b"{}").unwrap_err();
        assert!(is_permission_refusal(&err));
        assert_eq!(fs::read(&victim).unwrap(), b"keep-me");
    }

    let _ = fs::remove_dir_all(&dir);
}
