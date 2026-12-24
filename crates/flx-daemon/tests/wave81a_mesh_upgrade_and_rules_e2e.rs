//! Wave 81A zero-mock live `0600` UDS E2E verification suite:
//! 1. Real UDP loopback `mesh.path_probe` (Relay first-connect -> UDP <15ms -> Direct auto-upgrade
//!    -> `mesh.path_status` + `CircleExitFailover`), circle isolation, revocation, and SSRF guard.
//! 2. `rules.test` full URL host extraction with zero credential/query leakage and Wave 73
//!    `dns_split_route` (`overseas_encrypted_dns` / `cn_direct_dns` / `magic_dns`).
//! 3. Application rule `include_child_processes` + `executable_name` round-trip in `rules.set` /
//!    `rules.list` / `rules.test`, plus `deny_unknown` and `untrusted_external` negative guards.

#[path = "support/wave81a_helpers.rs"]
mod helpers;

use flx_daemon::mesh_upgrade_session_id;
use flx_i18n::ResponseCode;
use flx_mesh::{FaultableDirectUdpProxy, FaultableUdpPath, UdpControlPeer};
use helpers::{import_single_node, seed_circles_and_exits, spawn_daemon};
use serde_json::json;

#[tokio::test]
async fn wave81a_real_udp_path_probe_upgrade_status_isolation_and_ssrf_guard() {
    let (dir, handle, client) = spawn_daemon("mesh-path").await;
    seed_circles_and_exits(&handle, &client).await;

    // 1. Production mode MUST reject loopback, private RFC1918, NAT64, and `.local`.
    assert!(!handle.runtime.allow_loopback_sub_fetch());
    for blocked in [
        "127.0.0.1:51820",
        "10.0.0.1:51820",
        "[64:ff9b::1.2.3.4]:51820",
        "printer.local:5353",
    ] {
        let env = client
            .call(
                "mesh.path_probe",
                json!({ "peer_id": "peer-mac", "circle_id": "personal", "direct_addr": blocked }),
            )
            .await;
        assert!(!env.ok, "production SSRF must block {blocked}: {env:?}");
    }

    // 2. Explicit test loopback mode: Relay first-connect -> real UDP <15ms -> Direct auto-upgrade.
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);
    let sid = mesh_upgrade_session_id("personal", "peer-mac");
    let udp_peer = UdpControlPeer::start_loopback(sid).await.unwrap();
    let relay = FaultableUdpPath::start_loopback(udp_peer.listen_addr)
        .await
        .unwrap();
    let direct = FaultableDirectUdpProxy::start_loopback(udp_peer.listen_addr, false)
        .await
        .unwrap();

    let st_before = client
        .call(
            "mesh.path_status",
            json!({ "peer_id": "peer-mac", "circle_id": "personal" }),
        )
        .await;
    assert_eq!(st_before.code, ResponseCode::Ok);
    assert_eq!(st_before.facts["active_path"], json!("relay"));
    assert_eq!(st_before.facts["upgrade_count"], json!(0));
    assert_eq!(
        st_before.facts["exit_failover"]["selected_exit_peer_id"],
        json!("peer-mac")
    );

    let probed = client
        .call(
            "mesh.path_probe",
            json!({
                "peer_id": "peer-mac",
                "circle_id": "personal",
                "direct_addr": direct.entry_addr.to_string(),
                "relay_addr": relay.entry_addr.to_string(),
                "probe_rounds": 4
            }),
        )
        .await;
    assert_eq!(probed.code, ResponseCode::Ok, "probed={probed:?}");
    assert_eq!(probed.facts["active_path"], json!("direct"));
    assert_eq!(probed.facts["upgraded"], json!(true));
    assert_eq!(probed.facts["zero_control_loss"], json!(true));
    assert!(probed.facts["control_frames_delivered"].as_u64().unwrap() >= 2);
    let p50 = probed.facts["p50_rtt_ms"].as_u64().unwrap();
    let p99 = probed.facts["p99_rtt_ms"].as_u64().unwrap();
    assert!((1..15).contains(&p50) && (1..15).contains(&p99));

    let st_after = client
        .call(
            "mesh.path_status",
            json!({ "peer_id": "peer-mac", "circle_id": "personal" }),
        )
        .await;
    assert_eq!(st_after.code, ResponseCode::Ok);
    assert_eq!(st_after.facts["active_path"], json!("direct"));
    assert!(st_after.facts["upgrade_count"].as_u64().unwrap() >= 1);
    assert!(st_after.facts["control_frames_delivered"].as_u64().unwrap() >= 2);
    assert!(st_after.facts["last_switch_ms"].as_u64().is_some());
    assert_eq!(
        st_after.facts["exit_failover"]["selected_exit_peer_id"],
        json!("peer-mac")
    );

    // 3. Hard circle isolation, deny_unknown, untrusted_external, and peer revocation.
    for (method, req, want) in [
        (
            "mesh.path_status",
            json!({ "peer_id": "peer-mac", "circle_id": "work" }),
            ResponseCode::NotFound,
        ),
        (
            "mesh.path_status",
            json!({ "unknown_extra": true }),
            ResponseCode::InvalidArgument,
        ),
        (
            "mesh.path_probe",
            json!({ "peer_id": "peer-mac", "direct_addr": direct.entry_addr.to_string(), "trust": "untrusted_external" }),
            ResponseCode::Unauthorized,
        ),
    ] {
        assert_eq!(client.call(method, req).await.code, want);
    }
    handle
        .runtime
        .wave31
        .mesh_path
        .write()
        .await
        .revoke_peer("peer-mac");
    assert_eq!(
        client
            .call(
                "mesh.path_probe",
                json!({ "peer_id": "peer-mac", "direct_addr": direct.entry_addr.to_string() }),
            )
            .await
            .code,
        ResponseCode::Unauthorized
    );

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave81a_rules_test_url_extraction_zero_query_leak_and_dns_split_route() {
    let (dir, handle, client) = spawn_daemon("rules-url-dns").await;
    seed_circles_and_exits(&handle, &client).await;
    import_single_node(&client, "US-Edge-01", "198.51.100.10", "us.example").await;
    assert_eq!(
        client
            .call(
                "rules.set",
                json!({
                    "id": "rule-github",
                    "condition": { "type": "domain_suffix", "domain": "github.com" },
                    "outbound": "US-Edge-01",
                    "actor_kind": "human"
                }),
            )
            .await
            .code,
        ResponseCode::Ok
    );

    let (secret_pw, secret_q) = ("W81A_SECRET_PASS_77", "W81A_SECRET_QUERY_88");
    let t_gh = client
        .call(
            "rules.test",
            json!({
                "target": format!("https://alice:{secret_pw}@api.github.com/repos/a/b?k=v&token={secret_q}#frag")
            }),
        )
        .await;
    assert_eq!(t_gh.code, ResponseCode::Ok, "t_gh={t_gh:?}");
    assert_eq!(t_gh.facts["normalized_host"], json!("api.github.com"));
    assert_eq!(t_gh.facts["path"], json!("/repos/a/b"));
    assert_eq!(t_gh.facts["matched_rule"], json!("rule-github"));
    assert_eq!(t_gh.facts["target_outbound"], json!("US-Edge-01"));
    assert_eq!(
        t_gh.facts["dns_split_route"],
        json!("overseas_encrypted_dns")
    );
    let raw_gh = serde_json::to_string(&t_gh).unwrap();
    assert!(!raw_gh.contains(secret_pw) && !raw_gh.contains(secret_q) && !raw_gh.contains("?k=v"));

    let t_cn = client
        .call(
            "rules.test",
            json!({ "target": "http://www.baidu.com:8080/s?wd=PRIVATE_CN_Q81" }),
        )
        .await;
    assert_eq!(t_cn.code, ResponseCode::Ok);
    assert_eq!(t_cn.facts["normalized_host"], json!("www.baidu.com"));
    assert_eq!(t_cn.facts["port"], json!(8080));
    assert_eq!(t_cn.facts["target_outbound"], json!("direct"));
    assert_eq!(t_cn.facts["dns_split_route"], json!("cn_direct_dns"));
    assert!(
        !serde_json::to_string(&t_cn)
            .unwrap()
            .contains("PRIVATE_CN_Q81")
    );

    let t_flx = client
        .call(
            "rules.test",
            json!({ "target": "https://mac-primary.personal.flx/api?tok=NOLEAK_81" }),
        )
        .await;
    assert_eq!(t_flx.code, ResponseCode::Ok);
    assert_eq!(
        t_flx.facts["normalized_host"],
        json!("mac-primary.personal.flx")
    );
    assert_eq!(t_flx.facts["dns_split_route"], json!("magic_dns"));
    assert!(!serde_json::to_string(&t_flx).unwrap().contains("NOLEAK_81"));

    assert_eq!(
        client
            .call(
                "rules.test",
                json!({ "target": "https://api.github.com/\x07bad" })
            )
            .await
            .code,
        ResponseCode::InvalidArgument
    );
    assert_eq!(
        client
            .call(
                "rules.test",
                json!({ "target": "github.com", "trust": "untrusted_external" })
            )
            .await
            .code,
        ResponseCode::Unauthorized
    );

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave81a_app_rule_child_processes_roundtrip_and_negative_guards() {
    let (dir, handle, client) = spawn_daemon("rules-app-tree").await;
    import_single_node(&client, "JP-Edge-01", "198.51.100.20", "jp.example").await;

    let set_cursor = client
        .call(
            "rules.set",
            json!({
                "id": "rule-app-cursor",
                "condition": {
                    "type": "app_process",
                    "name_or_bundle": "com.todesktop.230313mzl4w4u92",
                    "executable_name": "Cursor",
                    "include_child_processes": true
                },
                "outbound": "JP-Edge-01",
                "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(
        set_cursor.code,
        ResponseCode::Ok,
        "set_cursor={set_cursor:?}"
    );
    assert_eq!(set_cursor.facts["rule"]["include_children"], json!(true));
    assert_eq!(
        set_cursor.facts["rule"]["include_child_processes"],
        json!(true)
    );
    assert_eq!(set_cursor.facts["rule"]["executable_name"], json!("Cursor"));

    let set_safari = client
        .call(
            "rules.set",
            json!({
                "id": "rule-app-safari",
                "condition": {
                    "type": "app_process",
                    "name_or_bundle": "Safari",
                    "include_child_processes": false
                },
                "outbound": "direct",
                "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(set_safari.code, ResponseCode::Ok);
    assert_eq!(
        set_safari.facts["rule"]["include_child_processes"],
        json!(false)
    );

    let set_default = client
        .call(
            "rules.set",
            json!({
                "id": "rule-app-default",
                "condition": { "type": "app_process", "name_or_bundle": "Terminal" },
                "outbound": "JP-Edge-01",
                "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(set_default.code, ResponseCode::Ok);
    assert_eq!(
        set_default.facts["rule"]["include_child_processes"],
        json!(true)
    );

    let listed = client.call("rules.list", json!({})).await;
    assert_eq!(listed.code, ResponseCode::Ok);
    let rules = listed.facts["rules"].as_array().unwrap();
    let r_cur = rules.iter().find(|r| r["id"] == "rule-app-cursor").unwrap();
    assert_eq!(r_cur["include_child_processes"], json!(true));
    assert_eq!(r_cur["include_children"], json!(true));
    assert_eq!(r_cur["executable_name"], json!("Cursor"));
    let r_saf = rules.iter().find(|r| r["id"] == "rule-app-safari").unwrap();
    assert_eq!(r_saf["include_child_processes"], json!(false));

    let child_hit = client
        .call(
            "rules.test",
            json!({
                "target": "https://registry.npmjs.org/pkg",
                "app": "node",
                "app_ancestors": ["Cursor"]
            }),
        )
        .await;
    assert_eq!(child_hit.facts["matched_rule"], json!("rule-app-cursor"));
    assert_eq!(child_hit.facts["target_outbound"], json!("JP-Edge-01"));

    let child_miss = client
        .call(
            "rules.test",
            json!({ "target": "https://example.org/", "app": "WebKit", "app_ancestors": ["Safari"] }),
        )
        .await;
    assert_ne!(child_miss.facts["matched_rule"], json!("rule-app-safari"));

    // Negative guards: conflicting aliases, deny_unknown (top + condition), and untrusted_external.
    for bad in [
        json!({
            "condition": { "type": "app_process", "name_or_bundle": "Code", "include_children": true, "include_child_processes": false },
            "outbound": "direct",
            "actor_kind": "human"
        }),
        json!({
            "condition": { "type": "app_process", "name_or_bundle": "Code" },
            "outbound": "direct",
            "actor_kind": "human",
            "unexpected_key": 123
        }),
        json!({
            "condition": { "type": "app_process", "name_or_bundle": "Code", "bogus": true },
            "outbound": "direct",
            "actor_kind": "human"
        }),
    ] {
        assert_eq!(
            client.call("rules.set", bad).await.code,
            ResponseCode::InvalidArgument
        );
    }
    assert_eq!(
        client
            .call(
                "rules.set",
                json!({
                    "condition": { "type": "app_process", "name_or_bundle": "Code" },
                    "outbound": "direct",
                    "actor_kind": "human",
                    "trust": "untrusted_external"
                }),
            )
            .await
            .code,
        ResponseCode::Unauthorized
    );

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
