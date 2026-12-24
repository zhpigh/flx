//! Wave 88A zero-mock E2E:
//! 1. Single-master-switch `utun` full-traffic transparent takeover anti-loop guard (TCP/UDP/QUIC/UDS
//!    exempting local outbound proxy, UDS `flx.sock`, loopback, RFC1918/ULA LAN, link-local,
//!    CGNAT/Mesh, upstream proxy node IPs, and DoH/DoT resolver IPs), `< 300ms` sleep-wake &
//!    Wi-Fi↔5G self-heal, and atomic exit/crash rollback (zero host `networksetup` mutation).
//! 2. 4 independent sibling clients (`ori`, `mgo`, `sen`, `jvs`) concurrently sharing one `0600`
//!    `flx.sock` across all 4 L1 pipes (`stream.*`, `tunnel.*`, `transfer.*`, `sync.*`) +
//!    `l1.observability` + live wake/Wi-Fi↔5G self-heal (`< 300ms`, 0 dropped control frames).

#[path = "support/wave82a_four_pipes.rs"]
mod support;
#[path = "support/wave88a_clients_stream.rs"]
mod w88_stream;
#[path = "support/wave88a_utun_checks.rs"]
mod w88_utun;
#[path = "support/wave88a_clients_xfer_sync.rs"]
mod w88_xfer_sync;

use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use std::time::Instant;

use flx_capture::InMemorySysProxyDriver;
use flx_core::{OutboundNode, OutboundProtocol, UTUN_SELFHEAL_SLA_MS};
use flx_daemon::DaemonClient;
use flx_daemon::link_core::{
    LinkCoreClient, StreamRecvParams, StreamStatusParams, l1_observability, stream_recv,
    stream_status,
};
use flx_i18n::ResponseCode;
use flx_mesh::UdpProbeResponder;
use serde_json::json;
use support::{
    add_circle_peer, spawn_real_echo_server, spawn_real_http_connect_hop, spawn_real_socks5_hop,
    unique_tmp_dir,
};
use w88_stream::{
    echo_tcp, pre_flx_snapshot, run_mgo_client, run_ori_client, spawn_isolated_daemon_0600,
};
use w88_utun::{assert_full_protocol_anti_loop_matrix, run_virtual_utun_dataplane_and_switch};
use w88_xfer_sync::{run_jvs_sync_client, run_sen_client};

#[tokio::test]
async fn wave88a_utun_single_switch_anti_loop_and_sub300ms_selfheal_rollback_e2e() {
    let dir = unique_tmp_dir("w88a-utun");
    let pre_snap = pre_flx_snapshot();
    let driver = Arc::new(InMemorySysProxyDriver::new(pre_snap.clone()));
    let (h, sock, tok) = spawn_isolated_daemon_0600(&dir, Arc::clone(&driver)).await;
    let client = DaemonClient::new(&sock, tok, Some("en".into()));
    let mixed_addr = h.mixed_listen_addr.unwrap();

    let proxy_ip = Ipv4Addr::new(198, 51, 100, 88);
    let node = OutboundNode::new(
        "jp-utun-exit",
        OutboundProtocol::Socks5,
        proxy_ip.to_string(),
        443,
        None,
        Default::default(),
    );
    h.control_plane
        .upsert_group_nodes_with_context(
            &flx_core::Actor::Human("owner".into()),
            vec![node],
            "seed utun exit",
            &flx_core::PlaneContext::default(),
        )
        .await
        .unwrap();

    let gw_v4 = Some(Ipv4Addr::new(192, 168, 1, 1));
    let lease = h
        .runtime
        .utun
        .activate_single_switch(&h.runtime, Some("en0"), gw_v4, None)
        .await
        .unwrap();
    assert!(lease.active && lease.snapshot_present && lease.egress_iface == "en0");
    assert!(lease.upstream_node_exempt_count >= 1 && lease.doh_dot_exempt_count >= 5);
    assert!(lease.local_proxy_exempt_count >= 1);

    let sp = client
        .call(
            "sysproxy.apply",
            json!({ "enable": true, "actor_kind": "human", "actor_id": "owner" }),
        )
        .await;
    assert_eq!(sp.code, ResponseCode::Ok, "{sp:?}");

    assert_full_protocol_anti_loop_matrix(&h, &sock, mixed_addr);
    let tun_heal = run_virtual_utun_dataplane_and_switch(&h, proxy_ip).await;
    assert!(tun_heal.zero_drop_preserved);
    assert_eq!(
        (
            tun_heal.preserved_tcp_sessions,
            tun_heal.preserved_udp_sessions
        ),
        (1, 1)
    );
    assert!(
        tun_heal
            .route_plan
            .verify_no_loop(&[IpAddr::V4(proxy_ip)])
            .is_ok()
    );
    assert!(
        tun_heal
            .route_plan
            .is_ip_bypassed(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)))
            .is_some()
    );

    let t_heal = Instant::now();
    let rec = client
        .call(
            "network.recover",
            json!({ "reason": "wifi_to_5g", "egress_iface": "pdp_ip0", "actor_kind": "human" }),
        )
        .await;
    let heal_ms = t_heal.elapsed().as_millis() as u64;
    assert_eq!(rec.code, ResponseCode::Ok, "{rec:?}");
    assert!(heal_ms < UTUN_SELFHEAL_SLA_MS, "heal={heal_ms}ms >= 300ms");
    assert_eq!(rec.facts["utun_selfheal"]["within_300ms_sla"], json!(true));
    assert_eq!(
        rec.facts["utun_selfheal"]["anti_loop_verified"],
        json!(true)
    );
    assert_eq!(rec.facts["utun_selfheal"]["egress_iface"], json!("pdp_ip0"));

    // Graceful daemon.stop atomic rollback + simulated SIGKILL crash-leftover recovery.
    let utun_snap = h.runtime.utun.snapshot_path();
    let sys_snap = h.runtime.sysproxy_snapshot_path();
    let saved_utun = fs::read(&utun_snap).unwrap();
    let saved_sys = fs::read(&sys_snap).unwrap();
    let mutated_sys = driver.current_snapshot();

    let stop = client
        .call(
            "daemon.stop",
            json!({ "actor_kind": "human", "actor_id": "owner" }),
        )
        .await;
    assert_eq!(
        (
            stop.code,
            &stop.facts["utun_rolled_back"],
            &stop.facts["sysproxy_restored"]
        ),
        (ResponseCode::Ok, &json!(true), &json!(true))
    );
    h.shutdown().await;
    assert!(!utun_snap.exists() && !sys_snap.exists());
    assert_eq!(driver.current_snapshot(), pre_snap);

    driver.simulate_external_tamper(mutated_sys);
    flx_core::config::persistence::write_atomic_file_no_backup(&utun_snap, &saved_utun).unwrap();
    flx_core::config::persistence::write_atomic_file_no_backup(&sys_snap, &saved_sys).unwrap();
    let (h2, sock2, tok2) = spawn_isolated_daemon_0600(&dir, Arc::clone(&driver)).await;
    let c2 = DaemonClient::new(&sock2, tok2, Some("en".into()));
    assert!(!utun_snap.exists() && !sys_snap.exists());
    assert_eq!(driver.current_snapshot(), pre_snap);
    assert!(h2.runtime.utun.snapshot().startup_recovered);
    assert!(h2.runtime.sysproxy_startup_recovered());
    let audit = c2.call("audit.list", json!({})).await;
    let stages: Vec<&str> = audit.facts["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["stage"].as_str())
        .collect();
    assert!(stages.contains(&"utun_crash_recovered"));
    assert!(stages.contains(&"sysproxy_crash_recovered"));

    eprintln!(
        "[wave88a-A1] utun anti-loop TCP/UDP/QUIC/UDS=PASS | wifi->5g selfheal={heal_ms}ms (<300ms) | preserved_tcp={} preserved_udp={} | stop+crash rollback=0-residual",
        tun_heal.preserved_tcp_sessions, tun_heal.preserved_udp_sessions
    );
    h2.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave88a_five_app_four_client_l1_concurrent_interop_and_wake_selfheal_e2e() {
    let dir = unique_tmp_dir("w88a-5app");
    let driver = Arc::new(InMemorySysProxyDriver::new(pre_flx_snapshot()));
    let (h, sock, tok) = spawn_isolated_daemon_0600(&dir, Arc::clone(&driver)).await;

    assert!(!h.runtime.allow_loopback_sub_fetch());
    assert!(!h.runtime.tunnels.allow_loopback());
    assert!(!h.runtime.tunnels.allow_loopback_hops());
    assert!(!h.runtime.stream_pipe.allow_loopback_probe());
    let _ = h.runtime.with_loopback_sub_fetch_allowed();
    h.runtime.tunnels.set_allow_loopback_for_test(true);
    h.runtime.tunnels.set_allow_loopback_hops_for_test(true);
    h.runtime
        .stream_pipe
        .set_allow_loopback_probe_for_test(true);

    let init = h
        .runtime
        .utun
        .activate_single_switch(
            &h.runtime,
            Some("en0"),
            Some(Ipv4Addr::new(192, 168, 1, 1)),
            None,
        )
        .await
        .unwrap();
    assert!(init.active);

    for (circle, peer, dev) in [
        ("circle-alpha", "peer-a1", "alpha-mac"),
        ("circle-alpha", "peer-a2", "alpha-ios"),
        ("circle-beta", "peer-b1", "beta-mac"),
    ] {
        add_circle_peer(&h, circle, peer, dev).await;
    }

    let udp_responder = UdpProbeResponder::start_loopback().await.unwrap();
    let (echo_addr, _, echo_task) = spawn_real_echo_server().await;
    let socks_hop = spawn_real_socks5_hop(IpAddr::V4(Ipv4Addr::LOCALHOST)).await;
    let http_hop = spawn_real_http_connect_hop(IpAddr::V6(Ipv6Addr::LOCALHOST)).await;
    let dest_dir = dir.join("sen-xfer-dest");
    fs::create_dir_all(&dest_dir).unwrap();

    // 4 independent sibling UDS clients sharing one 0600 flx.sock simultaneously.
    let ori_link = LinkCoreClient::new(&sock, tok.clone(), Some("en".into()));
    let mgo_link = LinkCoreClient::new(&sock, tok.clone(), Some("en".into()));
    let sen_link = LinkCoreClient::new(&sock, tok.clone(), Some("en".into()));
    let jvs_link = LinkCoreClient::new(&sock, tok, Some("en".into()));

    let wall_t0 = Instant::now();
    let (
        (ori_sid, ori_rtt_ms, ori_ctrl_cnt),
        (mgo_sid, ssh_addr, rdp_addr, fec_ok, fec_total, mgo_p99_ms),
        (sen_db_addr, sen_reused, sen_chunks),
        jvs_sync_msgs,
    ) = tokio::join!(
        run_ori_client(ori_link.clone()),
        run_mgo_client(mgo_link.clone(), echo_addr, udp_responder.listen_addr),
        run_sen_client(
            &h,
            sen_link.clone(),
            echo_addr,
            &socks_hop,
            &http_hop,
            &dest_dir
        ),
        run_jvs_sync_client(&h, &jvs_link),
    );
    let interop_ms = wall_t0.elapsed().as_millis() as u64;

    let obs_pre = l1_observability(&jvs_link).await;
    assert_eq!(obs_pre.code, ResponseCode::Ok, "{obs_pre:?}");
    assert_eq!(obs_pre.facts["tunnels"]["active_count"], json!(3));
    assert_eq!(obs_pre.facts["pipes"]["stream_active"], json!(2));
    assert_eq!(obs_pre.facts["utun"]["active"], json!(true));
    assert_eq!(obs_pre.facts["utun"]["egress_iface"], json!("en0"));
    assert!(
        !serde_json::to_string(&obs_pre)
            .unwrap()
            .contains("jvs-e2ee-alpha-secret")
    );

    // jvs triggers wake + Wi-Fi->5G self-heal with close_stale_conns=false (0-drop L1 pipes).
    let t_wake = Instant::now();
    let wake = jvs_link
        .call(
            "network.roam",
            json!({ "reason": "wake", "close_stale_conns": false }),
        )
        .await;
    let wake_ms = t_wake.elapsed().as_millis() as u64;
    assert_eq!(
        (wake.code, &wake.facts["debounced"]),
        (ResponseCode::Ok, &json!(false))
    );
    assert!(wake_ms < UTUN_SELFHEAL_SLA_MS, "wake={wake_ms}ms >= 300ms");

    let t_sw = Instant::now();
    let sw = jvs_link
        .call(
            "network.roam",
            json!({ "reason": "interface_change", "egress_iface": "pdp_ip0", "close_stale_conns": false }),
        )
        .await;
    let switch_ms = t_sw.elapsed().as_millis() as u64;
    assert_eq!(
        (sw.code, &sw.facts["debounced"]),
        (ResponseCode::Ok, &json!(false))
    );
    assert!(
        switch_ms < UTUN_SELFHEAL_SLA_MS,
        "switch={switch_ms}ms >= 300ms"
    );
    assert!(
        sw.facts["utun_lease_generation"].as_u64().unwrap()
            > wake.facts["utun_lease_generation"].as_u64().unwrap()
    );

    // Verify 0 dropped control frames across ori (Interactive) & mgo (signaling) after self-heal.
    let ori_after = stream_recv(
        &ori_link,
        &StreamRecvParams {
            stream_id: ori_sid.clone(),
            lane: Some("Interactive".into()),
            limit: Some(16),
        },
    )
    .await;
    assert_eq!(
        (ori_after.code, &ori_after.facts["count"]),
        (ResponseCode::Ok, &json!(ori_ctrl_cnt))
    );
    let ori_st = stream_status(
        &ori_link,
        &StreamStatusParams {
            stream_id: Some(ori_sid),
            ..Default::default()
        },
    )
    .await;
    assert!(ori_st.facts["roam_epoch"].as_u64().unwrap() >= 2);
    assert_eq!(ori_st.facts["dropped_expired"], json!(0));

    let mgo_after = stream_recv(
        &mgo_link,
        &StreamRecvParams {
            stream_id: mgo_sid.clone(),
            lane: Some("signaling".into()),
            limit: Some(16),
        },
    )
    .await;
    assert_eq!(
        (mgo_after.code, &mgo_after.facts["count"]),
        (ResponseCode::Ok, &json!(3))
    );
    let mgo_st = stream_status(
        &mgo_link,
        &StreamStatusParams {
            stream_id: Some(mgo_sid),
            ..Default::default()
        },
    )
    .await;
    assert!(mgo_st.facts["roam_epoch"].as_u64().unwrap() >= 2);
    assert_eq!(mgo_st.facts["dropped_expired"], json!(0));

    // Live tunnels survive wake + Wi-Fi->5G switch without drop.
    echo_tcp(&ssh_addr, b"mgo-ssh-post-wake-ok").await;
    echo_tcp(&rdp_addr, b"mgo-rdp-post-wake-ok").await;
    echo_tcp(&sen_db_addr, b"sen-pg-multihop-post-wake-ok").await;

    let obs_post = l1_observability(&jvs_link).await;
    assert_eq!(obs_post.facts["utun"]["egress_iface"], json!("pdp_ip0"));
    assert!(obs_post.facts["utun"]["total_heals"].as_u64().unwrap() >= 2);
    assert!(obs_post.facts["utun"]["lease_generation"].as_u64().unwrap() >= 3);

    let stop = jvs_link
        .call(
            "daemon.stop",
            json!({ "actor_kind": "human", "actor_id": "owner" }),
        )
        .await;
    assert_eq!(
        (stop.code, &stop.facts["utun_rolled_back"]),
        (ResponseCode::Ok, &json!(true))
    );
    h.shutdown().await;
    assert!(!dir.join("utun-lease-snapshot.json").exists());

    eprintln!(
        "[wave88a-A2] 4-client L1 interop PASS in {interop_ms}ms | ori_rtt={ori_rtt_ms}ms ctrl_drop=0 | \
         mgo FEC={fec_ok}/{fec_total}(100%) UDP_p99={mgo_p99_ms}ms ssh+rdp=live | \
         sen db_multihop_reused={sen_reused} xfer={sen_chunks}chunks(100% SHA-256) | \
         jvs sync={jvs_sync_msgs}(0-leak) wake={wake_ms}ms wifi->5g={switch_ms}ms (<300ms)"
    );
    socks_hop.task.abort();
    http_hop.task.abort();
    echo_task.abort();
    let _ = fs::remove_dir_all(&dir);
}
