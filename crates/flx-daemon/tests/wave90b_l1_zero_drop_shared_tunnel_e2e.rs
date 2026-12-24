//! Wave 90B B2 zero-mock real `0600` UDS `flx-daemon` E2E suite:
//! 1. Concurrent `sen` 3-way multiplexed long-lived tunnels (SSH / DB multi-hop SOCKS5+HTTP CONNECT /
//!    OSS HTTP CONNECT, each sharing `reuse_key` + `SO_KEEPALIVE`) + `mgo` real-time stream
//!    (`RealtimeAv` + 10% loss GF(256) FEC + real UDP probe) running simultaneously on one `0600`
//!    `flx.sock`, with live mid-stream Wi-Fi <-> 5G `network.roam` events (`< 300ms`).
//! 2. Verifies: 0 drops & 100% byte-exact integrity across all 6 persistent TCP streams, warm
//!    `reuse_key` tunnel idle-window refresh on roam (zero mis-kill), 0 dropped `mgo` control
//!    frames, and 0 leaked tasks / listeners / active connections after close.
//! 3. Concurrent `reuse_key` deduplication storm at `MAX_TUNNELS` boundary (B1 regression).

#[path = "support/wave82a_four_pipes.rs"]
mod w82;
#[path = "support/wave90b_helpers.rs"]
mod w90;
#[path = "support/wave90b_cap.rs"]
mod w90_cap;

use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use flx_capture::InMemorySysProxyDriver;
use flx_core::UTUN_SELFHEAL_SLA_MS;
use flx_daemon::link_core::{
    LinkCoreClient, TunnelOpenParams, close_tunnel, l1_observability, list_tunnels,
    open_tunnel_with, stream_close,
};
use flx_i18n::ResponseCode;
use flx_mesh::UdpProbeResponder;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{oneshot, watch};
use w82::{
    add_circle_peer, spawn_real_echo_server, spawn_real_http_connect_hop, spawn_real_socks5_hop,
    unique_tmp_dir,
};
use w90::{
    open_shared_reuse_tunnel, pre_flx_snapshot, run_mgo_stream_across_roam,
    spawn_isolated_daemon_0600, stream_persistent_tcp_across_roam,
};

#[tokio::test]
async fn wave90b_sen_three_multiplexed_tunnels_and_mgo_stream_zero_drop_across_wifi_5g_roam() {
    let dir = unique_tmp_dir("w90b-l1");
    let driver = Arc::new(InMemorySysProxyDriver::new(pre_flx_snapshot()));
    let (h, sock, tok) = spawn_isolated_daemon_0600(&dir, Arc::clone(&driver)).await;

    // Production SSRF guards default OFF; enable test-only loopback flags explicitly.
    assert!(!h.runtime.tunnels.allow_loopback());
    assert!(!h.runtime.tunnels.allow_loopback_hops());
    assert!(!h.runtime.stream_pipe.allow_loopback_probe());
    h.runtime.tunnels.set_allow_loopback_for_test(true);
    h.runtime.tunnels.set_allow_loopback_hops_for_test(true);
    h.runtime.tunnels.set_min_max_idle_secs_for_test(1);
    h.runtime
        .stream_pipe
        .set_allow_loopback_probe_for_test(true);

    let utun_init = h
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
    assert!(utun_init.active);

    add_circle_peer(&h, "circle-alpha", "peer-a1", "alpha-mac").await;

    // Real loopback backends (SSH / DB / OSS), real SOCKS5 & HTTP CONNECT jump hops, real UDP probe.
    let (ssh_backend, ssh_hits, ssh_task) = spawn_real_echo_server().await;
    let (db_backend, db_hits, db_task) = spawn_real_echo_server().await;
    let (oss_backend, oss_hits, oss_task) = spawn_real_echo_server().await;
    let socks_hop = spawn_real_socks5_hop(IpAddr::V4(Ipv4Addr::LOCALHOST)).await;
    let http_hop = spawn_real_http_connect_hop(IpAddr::V6(Ipv6Addr::LOCALHOST)).await;
    let udp_responder = UdpProbeResponder::start_loopback().await.unwrap();

    // Independent sibling clients sharing the same 0600 flx.sock.
    let sen_link = LinkCoreClient::new(&sock, tok.clone(), Some("en".into()));
    let mgo_link = LinkCoreClient::new(&sock, tok.clone(), Some("en".into()));
    let ctrl_link = LinkCoreClient::new(&sock, tok, Some("en".into()));

    // 1. Open sen's 3 multiplexed long-lived tunnels concurrently (4-way reuse_key storm each).
    let ssh_req = TunnelOpenParams {
        target_host: "127.0.0.1".into(),
        target_port: ssh_backend.port(),
        via: Some("direct".into()),
        ttl_secs: Some(600),
        owner_app: Some("sen".into()),
        qos_class: Some("database_long_lived".into()),
        keepalive_secs: Some(15),
        max_idle_secs: Some(60),
        reuse_key: Some("sen-ssh-prod".into()),
        via_hops: Vec::new(),
    };
    let db_req = TunnelOpenParams {
        target_host: "127.0.0.1".into(),
        target_port: db_backend.port(),
        via: Some("direct".into()),
        ttl_secs: Some(600),
        owner_app: Some("sen".into()),
        qos_class: Some("database_long_lived".into()),
        keepalive_secs: Some(15),
        max_idle_secs: Some(60),
        reuse_key: Some("sen-db-prod".into()),
        via_hops: vec![
            format!("socks5://localhost:{}", socks_hop.addr.port()),
            format!("http://[::1]:{}", http_hop.addr.port()),
        ],
    };
    let oss_req = TunnelOpenParams {
        target_host: "127.0.0.1".into(),
        target_port: oss_backend.port(),
        via: Some("direct".into()),
        ttl_secs: Some(600),
        owner_app: Some("sen".into()),
        qos_class: Some("database_long_lived".into()),
        keepalive_secs: Some(15),
        max_idle_secs: Some(60),
        reuse_key: Some("sen-oss-prod".into()),
        via_hops: vec![format!("http://[::1]:{}", http_hop.addr.port())],
    };
    let (
        (ssh_tid, ssh_listen, ssh_reused),
        (db_tid, db_listen, db_reused),
        (oss_tid, oss_listen, oss_reused),
    ) = tokio::join!(
        open_shared_reuse_tunnel(&sen_link, &ssh_req, 4),
        open_shared_reuse_tunnel(&sen_link, &db_req, 4),
        open_shared_reuse_tunnel(&sen_link, &oss_req, 4),
    );
    assert_eq!((ssh_reused, db_reused, oss_reused), (3, 3, 3));

    // Also open a warm reuse_key tunnel with max_idle_secs=2 (0 active conns) to verify
    // `on_network_roam` refreshes its idle grace window and never mis-kills warm tunnels.
    let warm_open = open_tunnel_with(
        &sen_link,
        &TunnelOpenParams {
            target_host: "127.0.0.1".into(),
            target_port: ssh_backend.port(),
            via: Some("direct".into()),
            ttl_secs: Some(600),
            owner_app: Some("sen".into()),
            qos_class: Some("database_long_lived".into()),
            keepalive_secs: Some(15),
            max_idle_secs: Some(2),
            reuse_key: Some("sen-warm-roam-guard".into()),
            via_hops: Vec::new(),
        },
    )
    .await;
    assert_eq!(warm_open.code, ResponseCode::Ok, "{warm_open:?}");
    let warm_tid = warm_open.facts["tunnel_id"].as_str().unwrap().to_string();
    let warm_listen = warm_open.facts["listen_addr"].as_str().unwrap().to_string();

    // 2. Launch 6 persistent long-lived TCP sessions (2x SSH, 2x DB multi-hop, 2x OSS) +
    //    mgo live stream concurrently; trigger 2 Wi-Fi <-> 5G roams mid-stream!
    let (roam_done_tx, roam_done_rx) = watch::channel(false);
    let mut ready_rxs = Vec::with_capacity(7);
    let mut stream_handles = Vec::with_capacity(6);
    for (idx, listen) in [
        &ssh_listen,
        &ssh_listen,
        &db_listen,
        &db_listen,
        &oss_listen,
        &oss_listen,
    ]
    .into_iter()
    .enumerate()
    {
        let (rtx, rrx) = oneshot::channel();
        ready_rxs.push(rrx);
        let rx = roam_done_rx.clone();
        let addr = listen.clone();
        stream_handles.push(tokio::spawn(async move {
            stream_persistent_tcp_across_roam(addr, 900 + idx as u64, 8, 8, rtx, rx).await
        }));
    }

    let (mgo_rtx, mgo_rrx) = oneshot::channel();
    ready_rxs.push(mgo_rrx);
    let mgo_task = tokio::spawn(run_mgo_stream_across_roam(
        mgo_link.clone(),
        udp_responder.listen_addr,
        mgo_rtx,
        roam_done_rx.clone(),
    ));

    // Wait until all 6 persistent TCP streams and mgo stream are actively live.
    for rrx in ready_rxs {
        tokio::time::timeout(Duration::from_secs(5), rrx)
            .await
            .expect("worker ready timeout")
            .unwrap();
    }

    // Age the warm tunnel to 1.2s (approaching its 2s max_idle_secs) before triggering Roam #1.
    tokio::time::sleep(Duration::from_millis(1_200)).await;

    // 3a. Mid-stream Wi-Fi -> 5G roam (`en0 -> pdp_ip0`, zero-drop `close_stale_conns=false`).
    let t_r1 = Instant::now();
    let r1 = ctrl_link
        .call(
            "network.roam",
            json!({
                "reason": "interface_change",
                "egress_iface": "pdp_ip0",
                "close_stale_conns": false
            }),
        )
        .await;
    let roam1_ms = t_r1.elapsed().as_millis() as u64;
    let roam1_us = r1.facts["recovery_us"].as_u64().unwrap();
    assert_eq!(
        (
            r1.code,
            &r1.facts["debounced"],
            &r1.facts["closed_tunnels"],
            &r1.facts["closed_conns"]
        ),
        (ResponseCode::Ok, &json!(false), &json!(0), &json!(0))
    );
    assert!(
        roam1_ms < UTUN_SELFHEAL_SLA_MS && roam1_us < 300_000,
        "roam1={roam1_ms}ms"
    );

    // Sleep 1.1s while streams continue pumping (warm tunnel is now 2.3s old > 2.0s max_idle_secs,
    // proving on_network_roam refreshed its idle grace window!).
    tokio::time::sleep(Duration::from_millis(1_100)).await;

    // 3b. Mid-stream 5G -> Wi-Fi roam (`pdp_ip0 -> en0`, `close_stale_conns=false`).
    let t_r2 = Instant::now();
    let r2 = ctrl_link
        .call(
            "network.roam",
            json!({
                "reason": "manual",
                "egress_iface": "en0",
                "close_stale_conns": false
            }),
        )
        .await;
    let roam2_ms = t_r2.elapsed().as_millis() as u64;
    let roam2_us = r2.facts["recovery_us"].as_u64().unwrap();
    assert_eq!(
        (
            r2.code,
            &r2.facts["debounced"],
            &r2.facts["closed_tunnels"],
            &r2.facts["closed_conns"]
        ),
        (ResponseCode::Ok, &json!(false), &json!(0), &json!(0))
    );
    assert!(
        roam2_ms < UTUN_SELFHEAL_SLA_MS && roam2_us < 300_000,
        "roam2={roam2_ms}ms"
    );

    // Verify warm tunnel survived > 2.3s thanks to roam keepalive refresh and still echoes!
    {
        let mut ws = TcpStream::connect(&warm_listen).await.unwrap();
        ws.write_all(b"warm-roam-ok").await.unwrap();
        let mut buf = [0u8; 12];
        ws.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"warm-roam-ok");
    }

    // Signal streams to complete their post-roam chunks and verify 0 drops & 100% exact bytes.
    let _ = roam_done_tx.send(true);
    let mut sen_chunks_total = 0usize;
    let mut sen_bytes_total = 0usize;
    for handle in stream_handles {
        let (chunks, bytes) = handle.await.unwrap();
        assert!(chunks >= 16, "expected pre+mid+post chunks, got {chunks}");
        sen_chunks_total += chunks;
        sen_bytes_total += bytes;
    }
    let (mgo_sid, fec_ok, fec_total, mgo_p99_ms, mgo_roam_epoch) = mgo_task.await.unwrap();
    assert_eq!(fec_ok, fec_total);
    assert!(mgo_p99_ms < 15 && mgo_roam_epoch >= 2);
    assert!(ssh_hits.load(Ordering::Relaxed) >= 3);
    assert!(db_hits.load(Ordering::Relaxed) >= 2);
    assert!(oss_hits.load(Ordering::Relaxed) >= 2);
    assert!(socks_hop.hits.load(Ordering::Relaxed) >= 2);
    assert!(http_hop.hits.load(Ordering::Relaxed) >= 4);

    // 4. Verify live l1.observability reflects all active shared reuse_key tunnels & real traffic.
    let obs = l1_observability(&ctrl_link).await;
    assert_eq!(obs.code, ResponseCode::Ok, "{obs:?}");
    assert_eq!(obs.facts["tunnels"]["active_count"], json!(4));
    for rk in ["sen-ssh-prod", "sen-db-prod", "sen-oss-prod"] {
        assert_eq!(
            obs.facts["tunnels"]["by_reuse_key"][rk]["reused"],
            json!(true)
        );
    }
    assert!(obs.facts["tunnels"]["total_bytes_tx"].as_u64().unwrap() >= sen_bytes_total as u64);
    assert!(obs.facts["tunnels"]["total_bytes_rx"].as_u64().unwrap() >= sen_bytes_total as u64);
    assert_eq!(obs.facts["pipes"]["stream_active"], json!(1));

    // 5. Close all tunnels & stream -> verify 0 leaked tasks, 0 listeners, 0 active conns.
    assert_eq!(
        stream_close(&mgo_link, &mgo_sid, Some("wave90b cleanup"))
            .await
            .code,
        ResponseCode::Ok
    );
    for (tid, listen) in [
        (&ssh_tid, &ssh_listen),
        (&db_tid, &db_listen),
        (&oss_tid, &oss_listen),
        (&warm_tid, &warm_listen),
    ] {
        assert_eq!(close_tunnel(&sen_link, tid).await.code, ResponseCode::Ok);
        assert!(
            TcpStream::connect(listen).await.is_err(),
            "closed tunnel listener must not leak: {listen}"
        );
    }
    assert_eq!(list_tunnels(&sen_link).await.facts["count"], json!(0));
    assert_eq!(h.runtime.conn_tracker.stats().active_count, 0);

    let stop = ctrl_link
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

    socks_hop.task.abort();
    http_hop.task.abort();
    ssh_task.abort();
    db_task.abort();
    oss_task.abort();
    let _ = fs::remove_dir_all(&dir);

    eprintln!(
        "[Wave90B-Daemon-L1] sen 3x-multiplexed(SSH+DB-2hop+OSS) 6-conns={sen_chunks_total}chunks ({sen_bytes_total}B, 0-drop, 100%-exact) \
         reuse_hits=3+3+3 warm_roam_survive=ok | roam_wifi_5g={roam1_ms}ms({roam1_us}us) roam_5g_wifi={roam2_ms}ms({roam2_us}us) (<300ms) | \
         mgo FEC={fec_ok}/{fec_total}(100.0%) UDP_p99={mgo_p99_ms}ms roam_epoch={mgo_roam_epoch} ctrl_drop=0 | leaked_tasks=0"
    );
}

#[tokio::test]
async fn wave90b_concurrent_reuse_key_at_max_tunnels_capacity_zero_spurious_conflict() {
    w90_cap::assert_reuse_key_storm_at_max_tunnels().await;
}
