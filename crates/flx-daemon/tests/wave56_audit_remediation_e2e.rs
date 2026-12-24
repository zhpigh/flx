//! Wave 56 zero-mock audit remediation E2E tests covering P1-1, P1-2, P1-3, and P2-4:
//! - P1-1: `config.confirm` strictly rejects AI/system actors from disarming the 15s Dead-Man's Switch.
//! - P1-2: `tunnel.*` rejects non-canonical IPv4 literals (decimal/hex/short/octal), `.local`,
//!   and unmatched `.flx` across both `direct` and non-direct (`outbound:*`) routes.
//! - P1-3: `tunnel.*` `via_circle` enforces `peer.online` at open & dial time and hard-isolates
//!   cross-circle `*.flx` FQDNs.
//! - P2-4: `config.set --ttl-sec` spawns a live daemon reaper that reverts expired overrides
//!   without restarting the daemon.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use flx_core::{Actor, OutboundNode, OutboundProtocol};
use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;

fn unique_tmp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "flx-w56-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn spawn_isolated_daemon(tag: &str) -> (DaemonHandle, DaemonClient, PathBuf) {
    let dir = unique_tmp_dir(tag);
    let sov_root = dir.join("sovereign");
    let sock = dir.join("flx.sock");
    let tok_file = dir.join("flx.token");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok_file.clone(),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(15),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    handle
        .runtime
        .iceberg
        .configure_sovereign_root(sov_root)
        .expect("configure isolated sovereign root");
    let token = std::fs::read_to_string(&tok_file)
        .unwrap()
        .trim()
        .to_string();
    let client = DaemonClient::new(&sock, token, Some("en".into()));
    (handle, client, dir)
}

async fn issue_human_token(client: &DaemonClient, key: &str, value: Value, risk: &str) -> String {
    let prev = client
        .call("config.preview", json!({ "key": key, "value": value }))
        .await;
    assert_eq!(prev.code, ResponseCode::Ok, "{prev:?}");
    let ops_hash = prev.facts["preview"]["ops_hash"].as_str().unwrap();
    let tok_env = client
        .call(
            "config.issue_token",
            json!({
                "ops_hash": ops_hash,
                "risk": risk,
                "actor_kind": "human",
                "actor_id": "owner"
            }),
        )
        .await;
    assert_eq!(tok_env.code, ResponseCode::Ok, "{tok_env:?}");
    tok_env.facts["confirm_token"]["token"]
        .as_str()
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn wave56_p1_1_config_confirm_rejects_ai_and_p2_4_live_ttl_reaper() {
    let (handle, client, dir) = spawn_isolated_daemon("cfg").await;
    handle.runtime.iceberg.set_deadman_override_ms(600);

    // Trigger R2 Dead-Man's Switch on routing.exit_outbound as human.
    let tok = issue_human_token(&client, "exit_outbound", json!("tokyo-edge"), "R2").await;
    let res = client
        .call(
            "config.set",
            json!({
                "key": "exit_outbound",
                "value": "tokyo-edge",
                "confirm_token": tok,
                "actor_kind": "human",
                "actor_id": "owner"
            }),
        )
        .await;
    assert_eq!(res.code, ResponseCode::Ok, "{res:?}");
    let tx_id = res.facts["receipt"]["tx_id"].as_str().unwrap().to_string();

    // P1-1: AI actor MUST be hard-rejected from confirming/disarming Dead-Man's Switch.
    let ai_confirm = client
        .call(
            "config.confirm",
            json!({
                "tx_id": tx_id,
                "actor_kind": "ai",
                "actor_id": "mcp-agent"
            }),
        )
        .await;
    assert_eq!(
        ai_confirm.code,
        ResponseCode::Unauthorized,
        "{ai_confirm:?}"
    );

    let sys_confirm = client
        .call(
            "config.confirm",
            json!({
                "tx_id": tx_id,
                "actor_kind": "system",
                "actor_id": "spoof"
            }),
        )
        .await;
    assert_eq!(
        sys_confirm.code,
        ResponseCode::InvalidArgument,
        "{sys_confirm:?}"
    );

    // Dead-Man's Switch must still be pending until a trusted human confirms.
    let pending_get = client.call("config.get", json!({})).await;
    assert_eq!(
        pending_get.facts["pending_deadman"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // Trusted human confirmation succeeds and persists past watchdog timeout.
    let human_confirm = client
        .call(
            "config.confirm",
            json!({
                "tx_id": tx_id,
                "actor_kind": "human",
                "actor_id": "owner"
            }),
        )
        .await;
    assert_eq!(human_confirm.code, ResponseCode::Ok, "{human_confirm:?}");
    tokio::time::sleep(Duration::from_millis(750)).await;
    let persisted = client
        .call("config.get", json!({ "key": "exit_outbound" }))
        .await;
    assert_eq!(persisted.facts["value"], "tokyo-edge");

    // P2-4: config.set --ttl-sec=1 automatically reverts on the live daemon without restart.
    let ttl_set = client
        .call(
            "config.set",
            json!({
                "key": "mode",
                "value": "global",
                "ttl_sec": 1,
                "reason": "temporary ttl override",
                "actor_kind": "human",
                "actor_id": "owner"
            }),
        )
        .await;
    assert_eq!(ttl_set.code, ResponseCode::Ok, "{ttl_set:?}");
    assert!(ttl_set.facts["receipt"]["ttl_expires_at_ms"].is_u64());
    assert_eq!(handle.control_plane.status().await.mode.as_str(), "global");

    tokio::time::sleep(Duration::from_millis(1350)).await;
    let after_ttl = client.call("config.get", json!({ "key": "mode" })).await;
    assert_eq!(after_ttl.facts["value"], "rule");
    assert_eq!(handle.control_plane.status().await.mode.as_str(), "rule");

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave56_p1_2_non_canonical_ipv4_local_and_p1_3_circle_online_isolation() {
    let (handle, client, dir) = spawn_isolated_daemon("tunnel").await;
    let human = Actor::Human("owner".into());

    // Seed an outbound node so we also test non-direct (`outbound:edge-1`) route validation.
    let node = OutboundNode::new(
        "edge-1",
        OutboundProtocol::HttpConnect,
        "1.1.1.1",
        443,
        None,
        BTreeMap::new(),
    );
    let _ = handle
        .control_plane
        .import_nodes(&human, vec![node], "seed edge node")
        .await;

    // P1-2: Non-canonical IPv4 literals, `.local`, and unmatched `.flx` MUST fail closed on both direct & proxy.
    let forbidden_hosts = [
        "2130706433",
        "0x7f000001",
        "0X7f000001",
        "127.1",
        "0177.0.0.1",
        "169.254.43518",
        "0xa9fea9fe",
        "0",
        "127.0.0.0x1",
        "printer.local",
        "local",
        "nas.personal.flx",
        "flx",
    ];
    for via in ["direct", "outbound:edge-1"] {
        for host in forbidden_hosts {
            let env = client
                .call(
                    "tunnel.open",
                    json!({ "target_host": host, "target_port": 80, "via": via }),
                )
                .await;
            assert_eq!(
                env.code,
                ResponseCode::InvalidArgument,
                "expected InvalidArgument for host={host} via={via}, got {env:?}"
            );
        }
    }

    // P1-3: Create second circle `work` and add peers in both `personal` and `work`.
    {
        let mut circles = handle.runtime.wave31.circles.write().await;
        circles
            .create_circle("work", "Work Circle", &human)
            .unwrap();
    }
    let personal_peer = handle
        .runtime
        .wave31
        .circles
        .write()
        .await
        .add_peer("personal", "peer-home-1", "lab-box", &human)
        .unwrap();
    let work_peer = handle
        .runtime
        .wave31
        .circles
        .write()
        .await
        .add_peer("work", "peer-work-1", "nas-work", &human)
        .unwrap();

    // Cross-circle FQDN (`nas-work.work.flx` via `personal`) MUST be hard-isolated (never fall through).
    let cross_circle = client
        .call(
            "tunnel.open",
            json!({
                "target_host": work_peer.fqdn,
                "target_port": 9000,
                "via_circle": "personal"
            }),
        )
        .await;
    assert_eq!(
        cross_circle.code,
        ResponseCode::InvalidArgument,
        "{cross_circle:?}"
    );

    // Online peer FQDN in `personal` opens cleanly.
    let online_open = client
        .call(
            "tunnel.open",
            json!({
                "target_host": personal_peer.fqdn,
                "target_port": 9000,
                "via_circle": "personal"
            }),
        )
        .await;
    assert_eq!(online_open.code, ResponseCode::Ok, "{online_open:?}");
    let open_id = online_open.facts["tunnel_id"].as_str().unwrap().to_string();
    let open_listen = online_open.facts["listen_addr"]
        .as_str()
        .unwrap()
        .to_string();

    // Disconnect peer (`peer.online = false`):
    handle
        .runtime
        .wave31
        .circles
        .write()
        .await
        .disconnect_peer("personal", "peer-home-1", &human)
        .unwrap();

    // Dialing through already-opened tunnel MUST fail immediately because peer is now offline.
    let mut s = TcpStream::connect(&open_listen).await.unwrap();
    let mut buf = [0u8; 16];
    let dial_res = tokio::time::timeout(Duration::from_secs(1), s.read(&mut buf)).await;
    assert!(matches!(dial_res, Ok(Ok(0)) | Ok(Err(_))));
    drop(s);
    let _ = client
        .call("tunnel.close", json!({ "tunnel_id": open_id }))
        .await;

    // Opening new tunnels to disconnected peer by CGNAT IP OR FQDN MUST be rejected!
    for target in [personal_peer.virtual_ip.to_string(), personal_peer.fqdn] {
        let offline_open = client
            .call(
                "tunnel.open",
                json!({
                    "target_host": target,
                    "target_port": 9000,
                    "via_circle": "personal"
                }),
            )
            .await;
        assert_eq!(
            offline_open.code,
            ResponseCode::InvalidArgument,
            "offline peer must be rejected: {offline_open:?}"
        );
    }

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
