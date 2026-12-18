//! Wave 80 zero-mock daemon E2E regression tests (P0, P1-1, P1-2, P2-3).

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::{
    Actor, BrainDeviceKind, OutboundGroupSpec, OutboundGroupStrategy, OutboundNode,
    OutboundProtocol, ProbeLatency,
};
use flx_daemon::{
    DaemonClient, DaemonConfig, DaemonHandle, MAX_LATENCY_CONCURRENCY, probe_nodes_latency_core,
    start_daemon,
};
use flx_i18n::ResponseCode;
use flx_mesh::{PERSONAL_CIRCLE_ID, VpnSharePolicy};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

async fn spawn_daemon(tag: &str) -> (PathBuf, DaemonHandle, DaemonClient) {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = PathBuf::from(format!("/tmp/flx-w80-{tag}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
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

async fn spawn_counting_tcp_listener() -> (SocketAddr, Arc<AtomicUsize>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let accepted = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&accepted);
    tokio::spawn(async move {
        while let Ok((_sock, _)) = listener.accept().await {
            counter.fetch_add(1, Ordering::SeqCst);
        }
    });
    (addr, accepted)
}

async fn spawn_http_sub(body: String) -> SocketAddr {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            let b = body.clone();
            tokio::spawn(async move {
                let mut req = [0u8; 2048];
                let _ = s.read(&mut req).await;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    b.len(),
                    b
                );
                let _ = s.write_all(resp.as_bytes()).await;
            });
        }
    });
    addr
}

#[tokio::test]
async fn wave80_p0_production_nodes_test_latency_blocks_loopback_ssrf() {
    let (live_addr, accepted) = spawn_counting_tcp_listener().await;
    let (dir, handle, client) = spawn_daemon("p0-ssrf").await;
    assert!(!handle.runtime.allow_loopback_sub_fetch());

    let p = live_addr.port();
    let payload = format!(
        "vless://550e8400-e29b-41d4-a716-446655440000@127.0.0.1:{p}#Local-V4-Trap\n\
         vless://550e8400-e29b-41d4-a716-446655440000@[::1]:{p}#Local-V6-Trap\n"
    );
    let imp = client
        .call(
            "nodes.import",
            json!({ "payload": payload, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(imp.code, ResponseCode::Ok);

    // Attacker RPC parameters cannot enable loopback probing in production.
    let lat = client
        .call(
            "nodes.test_latency",
            json!({
                "names": ["Local-V4-Trap", "Local-V6-Trap"],
                "timeout_ms": 500,
                "allow_loopback": true,
                "allow_loopback_for_test": true
            }),
        )
        .await;
    assert_eq!(lat.code, ResponseCode::Ok, "lat={lat:?}");
    assert_eq!(lat.facts["tested_count"], json!(2));
    assert_eq!(lat.facts["reachable_count"], json!(0));
    for r in lat.facts["results"].as_array().unwrap() {
        assert_eq!(r["reachable"], json!(false));
        assert!(r["rtt_ms"].is_null());
        assert_eq!(r["latency"]["status"], json!("untested"));
        assert_eq!(r["error"], json!("ssrf_host_rejected"));
    }
    assert_eq!(accepted.load(Ordering::SeqCst), 0);

    // Direct `probe_nodes_latency_core` also strictly blocks loopback.
    let direct_targets = vec![OutboundNode::new(
        "Direct-LB-Trap",
        OutboundProtocol::Vless,
        "127.0.0.1",
        p,
        None,
        BTreeMap::new(),
    )];
    let (res, core_res) = probe_nodes_latency_core(direct_targets, 500).await;
    assert!(!res[0].reachable && res[0].latency == ProbeLatency::Untested);
    assert_eq!(
        core_res[0].skip_reason.as_deref(),
        Some("ssrf_host_rejected")
    );
    assert_eq!(accepted.load(Ordering::SeqCst), 0);

    // Test-only runtime gate allows loopback batch via a single bounded semaphore (<= 16).
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);
    let bulk: String = (0..24)
        .map(|i| {
            format!("vless://550e8400-e29b-41d4-a716-446655440000@127.0.0.1:{p}#Bulk-{i:02}\n")
        })
        .collect();
    assert_eq!(
        client
            .call(
                "nodes.import",
                json!({ "payload": bulk, "actor_kind": "human" })
            )
            .await
            .code,
        ResponseCode::Ok
    );
    let names: Vec<String> = (0..24).map(|i| format!("Bulk-{i:02}")).collect();
    let bulk_lat = client
        .call(
            "nodes.test_latency",
            json!({ "names": names, "timeout_ms": 800 }),
        )
        .await;
    assert_eq!(bulk_lat.code, ResponseCode::Ok);
    assert_eq!(bulk_lat.facts["reachable_count"], json!(24));
    assert_eq!(MAX_LATENCY_CONCURRENCY, 16);

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave80_p1_2_brain_device_revoke_cascades_to_circle_exit_failover() {
    let (dir, handle, client) = spawn_daemon("p1-2-revoke").await;
    let owner = Actor::Human("owner".to_string());

    handle
        .runtime
        .wave31
        .groups
        .write()
        .await
        .upsert_group(OutboundGroupSpec {
            group_id: "ai-line".into(),
            name: "AI Line".into(),
            enabled: true,
            node_ids: vec!["direct".into()],
            strategy: OutboundGroupStrategy::Fastest,
            outage_policy: flx_core::OutagePolicy::StrictHold,
            bindings: Vec::new(),
        })
        .unwrap();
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
            (PERSONAL_CIRCLE_ID, "p-client", "phone"),
            (PERSONAL_CIRCLE_ID, "dev-mac", "mac-primary"),
            (PERSONAL_CIRCLE_ID, "p-standby", "mac-standby"),
            ("work", "w-client", "work-laptop"),
            ("work", "wear-watch", "watch-gateway"),
        ] {
            circles.add_peer(cid, pid, name, &owner).unwrap();
        }
    }
    {
        let mut brain = handle.runtime.brain.inner.write().await;
        brain
            .sync
            .register_device("dev-mac", BrainDeviceKind::Primary, None, &owner)
            .unwrap();
        brain
            .sync
            .register_device(
                "wear-watch",
                BrainDeviceKind::Wearable,
                Some("dev-mac"),
                &owner,
            )
            .unwrap();
    }

    for (cid, pid, prio) in [
        (PERSONAL_CIRCLE_ID, "dev-mac", 1u16),
        (PERSONAL_CIRCLE_ID, "p-standby", 2u16),
        ("work", "wear-watch", 1u16),
    ] {
        let reg = client
            .call(
                "circle.exit_failover",
                json!({
                    "action": "register",
                    "circle_id": cid,
                    "peer_id": pid,
                    "priority": prio,
                    "actor_kind": "human"
                }),
            )
            .await;
        assert_eq!(reg.code, ResponseCode::Ok, "reg={reg:?}");
    }

    let p_init = client
        .call(
            "circle.exit_failover",
            json!({ "circle_id": PERSONAL_CIRCLE_ID, "requester_peer_id": "p-client" }),
        )
        .await;
    assert_eq!(p_init.facts["selected_exit_peer_id"], json!("dev-mac"));
    let w_init = client
        .call(
            "circle.exit_failover",
            json!({ "circle_id": "work", "requester_peer_id": "w-client" }),
        )
        .await;
    assert_eq!(w_init.facts["selected_exit_peer_id"], json!("wear-watch"));

    // Revoke `dev-mac` without `circle_id`: cascades to `CircleExitFailover` for primary + wearable.
    let rev = client
        .call(
            "brain.device.revoke",
            json!({
                "actor_kind": "human",
                "actor_id": "owner",
                "device_id": "dev-mac",
                "reason": "lost_laptop"
            }),
        )
        .await;
    assert_eq!(rev.code, ResponseCode::Ok, "rev={rev:?}");
    assert_eq!(
        rev.facts["receipt"]["cascaded_wearables"],
        json!(["wear-watch"])
    );

    let p_fo = client
        .call(
            "circle.exit_failover",
            json!({ "circle_id": PERSONAL_CIRCLE_ID, "requester_peer_id": "p-client" }),
        )
        .await;
    assert_eq!(p_fo.code, ResponseCode::Ok);
    assert_eq!(p_fo.facts["selected_exit_peer_id"], json!("p-standby"));
    assert_eq!(p_fo.facts["failover_occurred"], json!(true));
    assert_eq!(p_fo.facts["previous_exit_peer_id"], json!("dev-mac"));
    assert_eq!(p_fo.facts["failover_reason"], json!("exit_revoked"));

    let w_fo = client
        .call(
            "circle.exit_failover",
            json!({ "circle_id": "work", "requester_peer_id": "w-client" }),
        )
        .await;
    assert_eq!(w_fo.code, ResponseCode::Ok);
    assert_eq!(w_fo.facts["verdict"], json!("no_available_exit"));
    assert!(w_fo.facts["selected_exit_peer_id"].is_null());

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave80_p2_3_sub_remove_evicts_probe_status_cache_and_sub_fetch_redacts() {
    let (live_addr, _accepted) = spawn_counting_tcp_listener().await;
    let sub_body = format!(
        "vless://550e8400-e29b-41d4-a716-446655440000@127.0.0.1:{}#Edge-Alpha\n\
         vless://w80_sub_user:W80_SUB_SECRET_CRED_999\n\
         vless://550e8400-e29b-41d4-a716-446655440000@169.254.169.254:443\n",
        live_addr.port()
    );
    let sub_addr = spawn_http_sub(sub_body).await;
    let (dir, handle, client) = spawn_daemon("p2-3-cache").await;
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);

    let fetched = client
        .call(
            "sub.fetch",
            json!({
                "url": format!("http://{sub_addr}/feed"),
                "group": "w80-rm",
                "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(fetched.code, ResponseCode::Ok, "fetched={fetched:?}");
    assert_eq!(fetched.facts["imported_count"], json!(1));
    assert_eq!(fetched.facts["skipped_count"], json!(2));
    let fetched_raw = serde_json::to_string(&fetched).unwrap();
    for leak in ["w80_sub_user", "W80_SUB_SECRET_CRED_999", "169.254.169.254"] {
        assert!(!fetched_raw.contains(leak), "sub.fetch leaked `{leak}`");
    }

    let lat = client
        .call(
            "nodes.test_latency",
            json!({ "names": ["Edge-Alpha"], "timeout_ms": 800 }),
        )
        .await;
    assert_eq!(lat.facts["reachable_count"], json!(1));
    let rt = &handle.runtime;
    assert!(
        rt.probe_status_cache
            .read()
            .await
            .contains_key("Edge-Alpha")
    );

    let rm_req = json!({ "group": "w80-rm", "remove_nodes": true, "actor_kind": "human" });
    let rm = client.call("sub.remove", rm_req).await;
    assert_eq!(rm.code, ResponseCode::Ok, "rm={rm:?}");
    assert_eq!(rm.facts["removed_nodes_count"], json!(1));
    assert!(
        !rt.probe_status_cache
            .read()
            .await
            .contains_key("Edge-Alpha")
    );
    assert!(!rt.latency_cache.read().await.contains_key("Edge-Alpha"));

    let reimp_req = json!({
        "payload": "vless://550e8400-e29b-41d4-a716-446655440000@198.51.100.77:443#Edge-Alpha\n",
        "actor_kind": "human"
    });
    assert_eq!(
        client.call("nodes.import", reimp_req).await.code,
        ResponseCode::Ok
    );
    let list = client.call("nodes.list", json!({})).await;
    let nodes = list.facts["nodes"].as_array().unwrap();
    let node = nodes.iter().find(|n| n["name"] == "Edge-Alpha").unwrap();
    assert!(node["last_rtt_ms"].is_null());
    assert_eq!(node["probe_latency"]["status"], json!("untested"));

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
