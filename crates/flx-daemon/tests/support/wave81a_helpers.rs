//! Zero-mock helpers for Wave 81A daemon E2E tests.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::{Actor, OutagePolicy, OutboundGroupSpec, OutboundGroupStrategy};
use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use flx_i18n::ResponseCode;
use flx_mesh::{PERSONAL_CIRCLE_ID, VpnSharePolicy};
use serde_json::json;

pub fn tmp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = PathBuf::from(format!(
        "/tmp/flx-w81a-{tag}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub async fn spawn_daemon(tag: &str) -> (PathBuf, DaemonHandle, DaemonClient) {
    let dir = tmp_dir(tag);
    let sock = dir.join("flx.sock");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: dir.join("flx.token"),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock, handle.token.clone(), Some("en".to_string()));
    (dir, handle, client)
}

pub async fn seed_circles_and_exits(handle: &DaemonHandle, client: &DaemonClient) {
    let owner = Actor::Human("owner".to_string());
    {
        let mut groups = handle.runtime.wave31.groups.write().await;
        groups
            .upsert_group(OutboundGroupSpec {
                group_id: "ai-line".into(),
                name: "AI Line".into(),
                enabled: true,
                node_ids: vec!["direct".into()],
                strategy: OutboundGroupStrategy::Fastest,
                outage_policy: OutagePolicy::StrictHold,
                bindings: Vec::new(),
            })
            .unwrap();
    }
    {
        let mut circles = handle.runtime.wave31.circles.write().await;
        circles
            .create_circle("work", "Work Circle", &owner)
            .unwrap();
        let pol = VpnSharePolicy::ExitOnly {
            target_group_id: "ai-line".into(),
        };
        circles
            .set_vpn_share_policy(PERSONAL_CIRCLE_ID, pol.clone(), &owner)
            .unwrap();
        circles.set_vpn_share_policy("work", pol, &owner).unwrap();
        for (cid, pid, name) in [
            (PERSONAL_CIRCLE_ID, "peer-mac", "mac-primary"),
            (PERSONAL_CIRCLE_ID, "peer-phone", "phone"),
            ("work", "work-laptop", "work-laptop"),
        ] {
            circles.add_peer(cid, pid, name, &owner).unwrap();
        }
    }
    assert_eq!(
        client
            .call(
                "circle.exit_failover",
                json!({
                    "action": "register",
                    "circle_id": "personal",
                    "peer_id": "peer-mac",
                    "priority": 1,
                    "actor_kind": "human"
                })
            )
            .await
            .code,
        ResponseCode::Ok
    );
    assert_eq!(
        client
            .call(
                "circle.exit_failover",
                json!({
                    "action": "resolve",
                    "circle_id": "personal",
                    "requester_peer_id": "peer-phone"
                })
            )
            .await
            .code,
        ResponseCode::Ok
    );
}

pub async fn import_single_node(client: &DaemonClient, name: &str, ip: &str, sni: &str) {
    let yaml = format!(
        "proxies:\n  - {{ name: \"{name}\", type: anytls, server: {ip}, port: 443, password: \"p1\", sni: {sni} }}\n"
    );
    assert_eq!(
        client
            .call(
                "nodes.import",
                json!({ "payload": yaml, "actor_kind": "human" })
            )
            .await
            .code,
        ResponseCode::Ok
    );
}
