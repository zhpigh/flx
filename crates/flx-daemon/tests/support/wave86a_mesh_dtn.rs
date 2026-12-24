//! Scenario 5 runner for Wave 86A: Multi-Circle (`circle-a` / `circle-b`) physical isolation,
//! `circle.exit_failover`, `mesh.path_status`, real UDP hole-punching Relay->Direct P2P upgrade
//! (`p99 < 15 ms`), and full-outage DTN zero-loss ordered replay.

use std::fs;
use std::time::Duration;

use flx_core::{Actor, OutboundGroupSpec, OutboundGroupStrategy};
use flx_daemon::mesh_upgrade_session_id;
use flx_i18n::ResponseCode;
use flx_mesh::{
    CandidatePathKind, CandidatePathSpec, CircleRootKey, DtnEnqueueOutcome, DtnPriority,
    DtnQueueConfig, FaultableDirectUdpProxy, FaultableUdpPath, MultipathDtnConfig,
    MultipathDtnPeer, MultipathDtnSession, UdpControlPeer, VpnSharePolicy,
};
use serde_json::json;

use crate::helpers::{ToggleableUdpPath, spawn_isolated_daemon, wait_until};

pub async fn run_multi_circle_p2p_and_dtn() {
    let (dir, handle, client) = spawn_isolated_daemon("mesh-dtn", false).await;
    let owner = Actor::Human("owner".into());
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);

    // 1. Seed two physically isolated circles: `circle-a` and `circle-b`.
    handle
        .runtime
        .wave31
        .groups
        .write()
        .await
        .upsert_group(OutboundGroupSpec {
            group_id: "exit-grp".into(),
            name: "Exit Group".into(),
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
            .create_circle("circle-a", "Circle A", &owner)
            .unwrap();
        circles
            .create_circle("circle-b", "Circle B", &owner)
            .unwrap();
        let pol = VpnSharePolicy::ExitOnly {
            target_group_id: "exit-grp".into(),
        };
        circles
            .set_vpn_share_policy("circle-a", pol.clone(), &owner)
            .unwrap();
        circles
            .set_vpn_share_policy("circle-b", pol, &owner)
            .unwrap();
        for (cid, pid, name) in [
            ("circle-a", "a-client", "a-phone"),
            ("circle-a", "a-exit-1", "a-mac-1"),
            ("circle-a", "a-exit-2", "a-mac-2"),
            ("circle-b", "b-client", "b-phone"),
            ("circle-b", "b-exit-1", "b-mac-1"),
        ] {
            circles.add_peer(cid, pid, name, &owner).unwrap();
        }
    }

    for (cid, pid, prio) in [
        ("circle-a", "a-exit-1", 1u16),
        ("circle-a", "a-exit-2", 2u16),
        ("circle-b", "b-exit-1", 1u16),
    ] {
        assert_eq!(
            client
                .call(
                    "circle.exit_failover",
                    json!({ "action": "register", "circle_id": cid, "peer_id": pid, "priority": prio, "actor_kind": "human" }),
                )
                .await
                .code,
            ResponseCode::Ok
        );
    }

    // Failover within `circle-a`, then revoke standby -> ZERO cross-circle borrow from `circle-b`.
    handle
        .runtime
        .wave31
        .circles
        .write()
        .await
        .disconnect_peer("circle-a", "a-exit-1", &owner)
        .unwrap();
    let fo_a = client
        .call(
            "circle.exit_failover",
            json!({ "circle_id": "circle-a", "requester_peer_id": "a-client" }),
        )
        .await;
    assert_eq!(fo_a.facts["selected_exit_peer_id"], json!("a-exit-2"));
    assert_eq!(fo_a.facts["circle_isolated"], json!(true));

    let rev_a = client
        .call(
            "circle.exit_failover",
            json!({
                "action": "revoke", "circle_id": "circle-a",
                "peer_id": "a-exit-2", "requester_peer_id": "a-client", "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(rev_a.facts["verdict"], json!("no_available_exit"));
    assert!(rev_a.facts["selected_exit_peer_id"].is_null());
    let ok_b = client
        .call(
            "circle.exit_failover",
            json!({ "circle_id": "circle-b", "requester_peer_id": "b-client" }),
        )
        .await;
    assert_eq!(ok_b.facts["selected_exit_peer_id"], json!("b-exit-1"));
    let cross_dns = client
        .call(
            "dns.explain_split",
            json!({ "domain": "b-mac-1.circle-b.flx", "circle_id": "circle-a" }),
        )
        .await;
    assert_eq!(cross_dns.facts["magic_dns_allowed"], json!(false));

    // 2. Real UDP hole-punching Relay -> Direct P2P auto-upgrade (`p99 < 15 ms`) & isolation.
    let sid = mesh_upgrade_session_id("circle-a", "a-client");
    let udp_peer = UdpControlPeer::start_loopback(sid).await.unwrap();
    let relay = FaultableUdpPath::start_loopback(udp_peer.listen_addr)
        .await
        .unwrap();
    let direct = FaultableDirectUdpProxy::start_loopback(udp_peer.listen_addr, false)
        .await
        .unwrap();
    let st0 = client
        .call(
            "mesh.path_status",
            json!({ "peer_id": "a-client", "circle_id": "circle-a" }),
        )
        .await;
    assert_eq!(st0.facts["active_path"], json!("relay"));
    let probed = client
        .call(
            "mesh.path_probe",
            json!({
                "peer_id": "a-client", "circle_id": "circle-a",
                "direct_addr": direct.entry_addr.to_string(),
                "relay_addr": relay.entry_addr.to_string(), "probe_rounds": 4
            }),
        )
        .await;
    assert_eq!(probed.code, ResponseCode::Ok, "{probed:?}");
    assert_eq!(probed.facts["active_path"], json!("direct"));
    assert_eq!(probed.facts["upgraded"], json!(true));
    assert_eq!(probed.facts["zero_control_loss"], json!(true));
    let p99 = probed.facts["p99_rtt_ms"].as_u64().unwrap();
    assert!((1..15).contains(&p99), "expected p99 < 15 ms, got {p99}");
    assert_eq!(
        client
            .call(
                "mesh.path_status",
                json!({ "peer_id": "a-client", "circle_id": "circle-b" }),
            )
            .await
            .code,
        ResponseCode::NotFound
    );

    // 3. Multi-path DTN full-outage buffering & 0-loss recovery + cross-circle crypto isolation.
    let key_a = CircleRootKey::derive(&[0xA1; 32], "circle-a", &[0x5A; 32]);
    let key_b = CircleRootKey::derive(&[0xB2; 32], "circle-b", &[0xA5; 32]);
    let dtn_sid = [0x86u8; 16];
    let peer_a = MultipathDtnPeer::start_loopback("circle-a", key_a.clone(), dtn_sid)
        .await
        .unwrap();
    let peer_b = MultipathDtnPeer::start_loopback("circle-b", key_b, dtn_sid)
        .await
        .unwrap();
    let wifi = ToggleableUdpPath::start_loopback(peer_a.listen_addr, 1).await;
    let cell = ToggleableUdpPath::start_loopback(peer_a.listen_addr, 6).await;
    let rly = ToggleableUdpPath::start_loopback(peer_a.listen_addr, 12).await;

    let session = MultipathDtnSession::start_loopback(
        "circle-a",
        key_a,
        dtn_sid,
        vec![
            CandidatePathSpec {
                id: 1,
                kind: CandidatePathKind::WifiDirect,
                addr: wifi.entry_addr,
            },
            CandidatePathSpec {
                id: 2,
                kind: CandidatePathKind::CellularDirect,
                addr: cell.entry_addr,
            },
            CandidatePathSpec {
                id: 3,
                kind: CandidatePathKind::RelayBackup,
                addr: rly.entry_addr,
            },
        ],
        MultipathDtnConfig {
            probe_interval: Duration::from_millis(15),
            probe_timeout: Duration::from_millis(55),
            retransmit_interval: Duration::from_millis(15),
            outage_timeout_threshold: 2,
            switch_hysteresis_us: 2_000,
            dtn: DtnQueueConfig::default(),
        },
    )
    .await
    .unwrap();

    assert!(
        wait_until(Duration::from_secs(2), || async {
            !session.telemetry().await.unwrap().all_paths_down
        })
        .await
    );
    wifi.set_blackhole(true);
    cell.set_blackhole(true);
    rly.set_blackhole(true);
    assert!(
        wait_until(Duration::from_secs(2), || async {
            session.telemetry().await.unwrap().all_paths_down
        })
        .await
    );
    for seq in 1u64..=12 {
        let out = session
            .enqueue_frame(
                DtnPriority::CriticalControl,
                format!("dtn-{seq}").into_bytes(),
            )
            .await
            .unwrap();
        assert!(matches!(out, DtnEnqueueOutcome::Enqueued { .. }));
    }
    cell.set_blackhole(false);
    session
        .wait_all_acked(Duration::from_secs(3))
        .await
        .unwrap();
    let tel = session.telemetry().await.unwrap();
    assert!(tel.recoveries >= 1 && tel.dtn_buffered_during_outage >= 12);
    let delivered_a = peer_a.delivered_critical_frames().await;
    assert_eq!(delivered_a.len(), 12);
    for (idx, frame) in delivered_a.iter().enumerate() {
        assert_eq!(frame.seq, (idx + 1) as u64);
    }
    assert!(peer_b.delivered_critical_frames().await.is_empty());

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
