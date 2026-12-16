//! Wave 26–28 security audit negative regression suite (`flx-core`):
//! - P1-1: Intermediate & leaf symlink rejection in `resolve_confined_provider_path`
//! - P1-2: Indirect `dialer-proxy` cycles via `proxy-groups`, mutual group cycles,
//!   duplicate-name shadowing, quoted name trimming, and inline YAML recursion depth DoS

use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use flx_core::config::clash::parse_clash_yaml_report;
use flx_core::config::clash_providers::{
    ensure_confined_provider_parent_dirs, resolve_confined_provider_path,
};

#[test]
fn p1_2_dialer_proxy_indirect_group_cycle_and_group_loop_rejected() {
    // 1. Indirect cycle: NodeA -(dialer-proxy)-> G1 -(member)-> NodeA
    let indirect_cycle = r#"
proxies:
  - name: "NodeA"
    type: vless
    server: 198.51.100.1
    port: 443
    uuid: 11111111-1111-1111-1111-111111111111
    dialer-proxy: "G1"
proxy-groups:
  - name: "G1"
    type: select
    proxies: [NodeA]
"#;
    assert!(
        parse_clash_yaml_report(indirect_cycle).is_err(),
        "indirect NodeA -> G1 -> NodeA cycle MUST be rejected"
    );

    // 2. Mutual proxy-groups cycle: G1 -> G2 -> G1
    let group_cycle = r#"
proxies:
  - name: "NodeB"
    type: trojan
    server: 198.51.100.2
    port: 443
    password: secret
proxy-groups:
  - name: "G1"
    type: select
    proxies: [G2, NodeB]
  - name: "G2"
    type: fallback
    proxies: [G1]
"#;
    assert!(
        parse_clash_yaml_report(group_cycle).is_err(),
        "mutual proxy-groups cycle G1 -> G2 -> G1 MUST be rejected"
    );

    // 3. Duplicate proxy name shadowing an earlier cycle MUST be rejected
    let dup_shadow = r#"
proxies:
  - name: "Shadow"
    type: trojan
    server: 198.51.100.2
    port: 443
    password: s1
    dialer-proxy: "Shadow"
  - name: "Shadow"
    type: trojan
    server: 198.51.100.3
    port: 443
    password: s2
"#;
    assert!(
        parse_clash_yaml_report(dup_shadow).is_err(),
        "duplicate proxy name shadowing cycle MUST be rejected"
    );

    // 4. Quoted whitespace-padded proxy name matching dialer-proxy MUST be trimmed & caught
    let padded_self_loop = r#"
proxies:
  - name: " PaddedA "
    type: trojan
    server: 198.51.100.4
    port: 443
    password: s1
    dialer-proxy: "PaddedA"
"#;
    assert!(
        parse_clash_yaml_report(padded_self_loop).is_err(),
        "quoted whitespace-padded self-loop MUST be rejected"
    );
}

#[test]
fn p1_2_inline_yaml_deep_recursion_dos_rejected_without_stack_overflow() {
    let depth = 4_000;
    let mut payload = String::from("proxies:\n  - ");
    for _ in 0..depth {
        payload.push_str("{a:");
    }
    payload.push('1');
    for _ in 0..depth {
        payload.push('}');
    }
    payload.push('\n');

    let err = parse_clash_yaml_report(&payload).unwrap_err();
    assert!(
        err.to_string().contains("nesting depth"),
        "expected nesting depth ParseError, got: {err}"
    );
}

#[cfg(unix)]
#[test]
fn p1_1_confined_provider_path_rejects_intermediate_and_leaf_symlinks() {
    use std::os::unix::fs::symlink;

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let root = std::env::temp_dir().join(format!("flx-p11-core-{}-{nanos}", std::process::id()));
    let outside = std::env::temp_dir().join(format!("flx-p11-out-{}-{nanos}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&outside);
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&outside).unwrap();

    symlink(&outside, root.join("escape_dir")).unwrap();
    assert!(resolve_confined_provider_path(&root, "escape_dir/rules.yaml").is_err());
    assert!(ensure_confined_provider_parent_dirs(&root, "escape_dir/nested/rules.yaml").is_err());

    let safe_dir = root.join("safe");
    fs::create_dir_all(&safe_dir).unwrap();
    let target_outside = outside.join("target.yaml");
    fs::write(&target_outside, "ok").unwrap();
    symlink(&target_outside, safe_dir.join("leaf.yaml")).unwrap();
    assert!(resolve_confined_provider_path(&root, "safe/leaf.yaml").is_err());

    let ok_path = ensure_confined_provider_parent_dirs(&root, "good/sub/rules.yaml").unwrap();
    assert!(ok_path.starts_with(&root));

    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&outside);
}
