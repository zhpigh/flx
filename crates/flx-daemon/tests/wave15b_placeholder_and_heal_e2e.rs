//! Wave 15B-Core Zero-Mock Placeholder Demotion & 395-Node `heal.run` Stress Suite:
//! - Verifies `is_info_placeholder_node` across English/Chinese airport announcement banners and
//!   loopback/unspecified/Fake-IP dummy servers.
//! - Verifies `nodes.list` `is_info_node`, `auto:fastest` / `auto:<REGION>` exclusion, and
//!   `nodes.test_latency` skipping/demoting info placeholder nodes.
//! - Verifies 395-node `heal.run` caps default candidates at <= 8 real nodes and returns quickly.

use std::time::{Duration, Instant};

use flx_core::{OutboundNode, OutboundProtocol, is_info_placeholder_node};
use flx_daemon::{DaemonClient, DaemonConfig, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::json;
use tokio::net::TcpListener;

#[tokio::test]
async fn wave15b_placeholder_demotion_latency_skip_and_395_node_heal_fast_budget() {
    for (name, server) in [
        ("Traffic Reset: 29 Days Left", "127.0.0.53"),
        ("Expire Date: 2027/01/13", "198.51.100.1"),
        ("26.59 GB | 200 GB", "198.51.100.2"),
        ("剩余流量：120 GB", "198.51.100.3"),
        ("套餐到期：2027-01-13", "198.51.100.4"),
        ("距离下次重置：12天", "198.51.100.5"),
        ("HK-FakeIP", "198.18.0.10"),
        ("HK-Zero", "0.0.0.0"),
        ("HK-Loopback", "127.0.0.1"),
    ] {
        let node = OutboundNode::new(
            name,
            OutboundProtocol::Shadowsocks,
            server,
            443,
            None,
            Default::default(),
        );
        assert!(
            is_info_placeholder_node(&node),
            "must flag placeholder: {name} @ {server}"
        );
    }
    let real = OutboundNode::new(
        "HK-IEPL-01",
        OutboundProtocol::Shadowsocks,
        "198.51.100.10",
        443,
        None,
        Default::default(),
    );
    assert!(!is_info_placeholder_node(&real));

    // Real loopback listener on port X to prove even a 0ms live loopback placeholder is skipped!
    let trap_listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let trap_port = trap_listener.local_addr().unwrap().port();

    let dir = std::env::temp_dir().join(format!("flx-w15b-heal395-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock_path = dir.join("flx.sock");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock_path.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock_path, handle.token.clone(), Some("en".to_string()));

    let mut yaml = String::from("proxies:\n");
    yaml.push_str(&format!(
        "  - {{ name: \"Traffic Reset: 29 Days Left\", type: ss, server: 127.0.0.53, port: 8388, cipher: aes-256-gcm, password: pw }}\n\
         \x20 - {{ name: \"Expire Date: 2027/01/13\", type: ss, server: 127.0.0.1, port: {trap_port}, cipher: aes-256-gcm, password: pw }}\n\
         \x20 - {{ name: \"26.59 GB | 200 GB\", type: ss, server: 198.18.0.5, port: 8388, cipher: aes-256-gcm, password: pw }}\n\
         \x20 - {{ name: \"剩余流量：98 GB\", type: ss, server: 0.0.0.0, port: 8388, cipher: aes-256-gcm, password: pw }}\n\
         \x20 - {{ name: \"官网：example.com\", type: ss, server: 198.51.100.9, port: 8388, cipher: aes-256-gcm, password: pw }}\n"
    ));
    for i in 0..390u16 {
        let (o1, o2, o3) = if i < 200 {
            (198, 51, 100)
        } else {
            (203, 0, 113)
        };
        let o4 = ((i % 200) + 20) as u8;
        let region = if i % 2 == 0 { "HK" } else { "US" };
        yaml.push_str(&format!(
            "  - {{ name: \"{region}-Node-{i:03}\", type: ss, server: {o1}.{o2}.{o3}.{o4}, port: 443, cipher: aes-256-gcm, password: pw }}\n"
        ));
    }
    let imp = client
        .call(
            "nodes.import",
            json!({ "payload": yaml, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(imp.code, ResponseCode::Ok);
    assert_eq!(imp.facts["imported"], json!(395));

    // 1. nodes.list exposes is_info_node=true for all 5 placeholders and false for real nodes/direct
    let list = client.call("nodes.list", json!({})).await;
    let nodes = list.facts["nodes"].as_array().unwrap();
    let info_count = nodes
        .iter()
        .filter(|n| n["is_info_node"] == json!(true))
        .count();
    assert_eq!(info_count, 5);
    assert_eq!(
        nodes.iter().find(|n| n["name"] == "direct").unwrap()["is_info_node"],
        json!(false)
    );
    assert_eq!(
        nodes.iter().find(|n| n["name"] == "HK-Node-000").unwrap()["is_info_node"],
        json!(false)
    );

    // 2. auto:fastest & rules.list exclude all 5 placeholder nodes
    let rules = client.call("rules.list", json!({})).await;
    let fastest = rules.facts["region_groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["target"] == "auto:fastest")
        .unwrap();
    assert_eq!(fastest["node_count"], json!(390));
    assert_ne!(
        fastest["fastest_node"],
        json!("Traffic Reset: 29 Days Left")
    );
    assert_ne!(fastest["fastest_node"], json!("Expire Date: 2027/01/13"));

    // 3. nodes.test_latency targeting the live 0ms loopback banner NEVER recommends it
    let lat = client
        .call(
            "nodes.test_latency",
            json!({ "names": ["Expire Date: 2027/01/13", "direct"], "timeout_ms": 300 }),
        )
        .await;
    assert_eq!(lat.code, ResponseCode::Ok);
    assert!(lat.facts["recommended_outbound"].is_null());

    // 4. 395-node heal.run caps candidates <= 8 real nodes (+1 direct) and returns quickly!
    let started = Instant::now();
    let heal = client
        .call(
            "heal.run",
            json!({ "target": "198.51.100.250:443", "timeout_ms": 120, "actor_kind": "human" }),
        )
        .await;
    let elapsed = started.elapsed();
    assert_eq!(heal.code, ResponseCode::Ok, "{heal:?}");
    let attempts = heal.facts["report"]["attempts"].as_array().unwrap();
    assert!(
        attempts.len() <= 9,
        "heal.run must cap default candidates at <= 8 profile nodes (+1 direct), got {}",
        attempts.len()
    );
    assert!(
        elapsed < Duration::from_secs(4),
        "395-node heal.run must return quickly, took {elapsed:?}"
    );
    for a in attempts {
        let name = a["candidate"].as_str().unwrap_or("");
        assert!(!name.contains("Traffic Reset") && !name.contains("Expire Date"));
    }

    drop(trap_listener);
    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
