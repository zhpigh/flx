//! Wave 60 zero-mock E2E tests for live connection & rule-hit diagnostics (`conn.*`)
//! and multi-circle/proxy seamless roaming recovery (`network.roam` / `network.roam_status`).

#[path = "support/wave60_conn.rs"]
mod support;

use std::time::{Duration, Instant};

use flx_core::{LadderFailureSignal, LadderSelectionOutcome, OutagePolicy, ProtocolTier};
use flx_daemon::link_core::{
    ConnCloseAllParams, ConnListParams, NetworkRoamParams, conn_close, conn_close_all, conn_list,
    conn_stats, network_roam, network_roam_status, open_tunnel,
};
use flx_daemon::{ConnTracker, MAX_CONN_HOST_LEN};
use flx_i18n::ResponseCode;
use serde_json::json;
use support::{
    make_spec, seed_roam_circles_and_strict_group, spawn_daemon, spawn_real_echo_server,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[tokio::test]
async fn wave60_live_conn_lifecycle_filter_real_cancel_and_stats() {
    let (echo_addr, echo_task) = spawn_real_echo_server().await;
    let (handle, client, link, dir) = spawn_daemon("conn-life").await;
    handle.runtime.tunnels.set_allow_loopback_for_test(true);
    support::assert_isolated_proxy_conn_tracked_and_cancelled(&client, &link, echo_addr).await;

    // 1. Real TCP tunnel -> live tracking -> real stream cancellation via conn.close.
    let opened = open_tunnel(
        &link,
        "127.0.0.1",
        echo_addr.port(),
        Some("direct"),
        Some(60),
        Some("mgo"),
    )
    .await;
    assert_eq!(opened.code, ResponseCode::Ok, "{opened:?}");
    let listen = opened.facts["listen_addr"].as_str().unwrap().to_string();

    let mut stream = TcpStream::connect(&listen).await.unwrap();
    let payload = b"wave60-live-tcp-bytes";
    stream.write_all(payload).await.unwrap();
    let mut echoed = vec![0u8; payload.len()];
    stream.read_exact(&mut echoed).await.unwrap();
    assert_eq!(&echoed, payload);

    let active = conn_list(&link, &ConnListParams::default()).await;
    assert_eq!(active.code, ResponseCode::Ok);
    assert_eq!(active.facts["count"], 1);
    let rec = &active.facts["connections"][0];
    let live_id = rec["id"].as_str().unwrap().to_string();
    assert_eq!(rec["state"], "active");
    assert_eq!(rec["network"], "tcp");
    assert_eq!(rec["outbound"], "direct");
    assert_eq!(rec["rule_type"], "DIRECT");
    assert!(rec["upload_bytes"].as_u64().unwrap() >= payload.len() as u64);
    assert!(rec["download_bytes"].as_u64().unwrap() >= payload.len() as u64);

    let closed = conn_close(&link, &live_id).await;
    assert_eq!(closed.code, ResponseCode::Ok);
    assert_eq!(closed.facts["closed"], true);
    assert_eq!(closed.facts["cancelled"], true);

    let mut eof_buf = [0u8; 8];
    let read_res = tokio::time::timeout(Duration::from_secs(2), stream.read(&mut eof_buf))
        .await
        .expect("cancelled stream must close promptly");
    assert!(matches!(read_res, Ok(0) | Err(_)), "{read_res:?}");

    let closed_list = conn_list(
        &link,
        &ConnListParams {
            state: Some("closed".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(closed_list.code, ResponseCode::Ok);
    assert_eq!(closed_list.facts["count"], 2);
    assert_eq!(closed_list.facts["connections"][0]["id"], live_id);
    assert_eq!(closed_list.facts["connections"][0]["state"], "closed");
    assert!(closed_list.facts["connections"][0]["closed_at_ms"].is_u64());

    // 2. Multi-circle & multi-outbound filtering + isolated conn.close_all + accurate conn.stats.
    let g_work = handle
        .runtime
        .conn_tracker
        .try_register(make_spec(
            "api.work.internal",
            "node-jp",
            "DOMAIN-SUFFIX",
            Some("work"),
        ))
        .unwrap();
    g_work.add_bytes(120, 340);
    let g_fam = handle
        .runtime
        .conn_tracker
        .try_register(make_spec(
            "photos.family.local",
            "node-sg",
            "GEOIP",
            Some("family"),
        ))
        .unwrap();
    g_fam.add_bytes(50, 90);
    let g_web = handle
        .runtime
        .conn_tracker
        .try_register(make_spec(
            "docs.example.org",
            "node-jp",
            "DOMAIN-SUFFIX",
            None,
        ))
        .unwrap();
    g_web.add_bytes(10, 20);

    let filtered = conn_list(
        &link,
        &ConnListParams {
            outbound: Some("node-jp".into()),
            rule_type: Some("domain-suffix".into()),
            query: Some("work".into()),
            limit: Some(10),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(filtered.code, ResponseCode::Ok);
    assert_eq!(filtered.facts["count"], 1);
    assert_eq!(filtered.facts["connections"][0]["id"], g_work.id());

    let bulk = conn_close_all(
        &link,
        &ConnCloseAllParams {
            circle_id: Some("work".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(bulk.code, ResponseCode::Ok);
    assert_eq!(bulk.facts["closed_count"], 1);
    assert_eq!(bulk.facts["remaining_active"], 2);
    assert!(g_work.is_cancelled());
    assert!(!g_fam.is_cancelled());
    assert!(!g_web.is_cancelled());

    let stats = conn_stats(&link).await;
    assert_eq!(stats.code, ResponseCode::Ok);
    assert_eq!(stats.facts["active_count"], 2);
    assert_eq!(stats.facts["closed_history_count"], 3);
    assert_eq!(stats.facts["total_opened"], 5);
    assert_eq!(stats.facts["total_closed"], 3);
    assert!(stats.facts["total_upload_bytes"].as_u64().unwrap() >= 180 + payload.len() as u64);
    assert!(stats.facts["total_download_bytes"].as_u64().unwrap() >= 450 + payload.len() as u64);
    assert_eq!(stats.facts["by_outbound"]["node-jp"]["active_count"], 1);
    assert_eq!(stats.facts["by_outbound"]["node-jp"]["closed_count"], 1);
    assert_eq!(stats.facts["by_outbound"]["node-sg"]["active_count"], 1);

    drop((g_work, g_fam, g_web));
    handle.shutdown().await;
    echo_task.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave60_conn_bounds_host_sanitization_and_security_guards() {
    // 1. Bounded active cap + bounded closed history FIFO ring anti-OOM.
    let tracker = ConnTracker::with_limits(3, 2);
    let g1 = tracker
        .try_register(make_spec("one.test", "direct", "DIRECT", None))
        .unwrap();
    let g2 = tracker
        .try_register(make_spec("two.test", "direct", "DIRECT", None))
        .unwrap();
    let g3 = tracker
        .try_register(make_spec("three.test", "direct", "DIRECT", None))
        .unwrap();
    assert_eq!(
        tracker
            .try_register(make_spec("four.test", "direct", "DIRECT", None))
            .unwrap_err()
            .code,
        ResponseCode::Conflict
    );

    drop((g1, g2, g3));
    let st = tracker.stats();
    assert_eq!(st.active_count, 0);
    assert_eq!(st.closed_history_count, 2);
    assert_eq!(st.total_opened, 3);
    assert_eq!(st.total_closed, 3);

    // 2. Reject CRLF / NUL control chars; truncate oversized host safely.
    for bad in ["evil.com\r\nX-Injected: 1", "evil\0.com"] {
        assert_eq!(
            tracker
                .try_register(make_spec(bad, "direct", "DIRECT", None))
                .unwrap_err()
                .code,
            ResponseCode::InvalidArgument
        );
    }
    let long_host = "a".repeat(MAX_CONN_HOST_LEN + 120);
    let g_long = tracker
        .try_register(make_spec(&long_host, "direct", "DIRECT", None))
        .unwrap();
    assert_eq!(
        tracker.list(&Default::default()).connections[0].host.len(),
        MAX_CONN_HOST_LEN
    );
    drop(g_long);

    // 3. RPC deny_unknown & untrusted_external fail-closed guards.
    let (handle, client, _link, dir) = spawn_daemon("conn-sec").await;
    for (method, bad_params) in [
        ("conn.list", json!({ "unknown_key": 1 })),
        ("conn.close", json!({ "id": "conn-1", "extra": true })),
        ("conn.close_all", json!({ "bogus": "x" })),
        ("conn.stats", json!({ "unexpected": 1 })),
        ("network.roam", json!({ "reason": "manual", "evil": 1 })),
        ("network.roam_status", json!({ "extra": 1 })),
    ] {
        let env = client.call(method, bad_params).await;
        assert_eq!(env.code, ResponseCode::InvalidArgument, "{method}: {env:?}");
    }
    assert_eq!(
        client
            .call("conn.list", json!({ "trust": "untrusted_external" }))
            .await
            .code,
        ResponseCode::Unauthorized
    );
    assert_eq!(
        client
            .call(
                "network.roam",
                json!({ "reason": "manual", "trust": "untrusted_external" }),
            )
            .await
            .code,
        ResponseCode::Unauthorized
    );

    handle.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave60_roam_circle_isolation_strict_hold_revoked_peer_and_status() {
    let (echo_addr, echo_task) = spawn_real_echo_server().await;
    let (handle, client, link, dir) = spawn_daemon("roam").await;
    handle.runtime.tunnels.set_allow_loopback_for_test(true);

    let us_quic = seed_roam_circles_and_strict_group(&handle).await;
    for circle in ["circle:work", "circle:family"] {
        let opened = open_tunnel(
            &link,
            "127.0.0.1",
            echo_addr.port(),
            Some(circle),
            Some(60),
            Some("mgo"),
        )
        .await;
        assert_eq!(opened.code, ResponseCode::Ok, "{opened:?}");
    }
    let g_work = handle
        .runtime
        .conn_tracker
        .try_register(make_spec(
            "work.internal",
            "circle:work",
            "TUNNEL",
            Some("work"),
        ))
        .unwrap();
    let g_fam = handle
        .runtime
        .conn_tracker
        .try_register(make_spec(
            "fam.internal",
            "circle:family",
            "TUNNEL",
            Some("family"),
        ))
        .unwrap();
    let _ = handle.runtime.protocol_ladder.record_signal(
        "global",
        ProtocolTier::QuicHighThroughput,
        LadderFailureSignal::QuicBlocked,
    );

    // Negative validation: non-whitelisted reason, unknown circle, out-of-range timeout.
    assert_eq!(
        client
            .call("network.roam", json!({ "reason": "bad_reason" }))
            .await
            .code,
        ResponseCode::InvalidArgument
    );
    assert_eq!(
        client
            .call(
                "network.roam",
                json!({ "reason": "manual", "circle_id": "nonexistent" }),
            )
            .await
            .code,
        ResponseCode::NotFound
    );
    assert_eq!(
        client
            .call(
                "network.roam",
                json!({ "reason": "manual", "probe_timeout_ms": 99_999 }),
            )
            .await
            .code,
        ResponseCode::InvalidArgument
    );

    // Circle-scoped roam on "work": isolates close/refresh to "work" and skips revoked peer.
    let work_req = NetworkRoamParams {
        reason: Some("interface_change".into()),
        circle_id: Some("work".into()),
        close_stale_conns: Some(true),
        probe_timeout_ms: Some(1000),
    };
    let roam_work = network_roam(&link, &work_req).await;
    assert_eq!(roam_work.code, ResponseCode::Ok, "{roam_work:?}");
    assert_eq!(roam_work.facts["debounced"], false);
    assert_eq!(roam_work.facts["closed_conns"], 1);
    assert_eq!(roam_work.facts["closed_tunnels"], 1);
    assert_eq!(roam_work.facts["refreshed_circles"], json!(["work"]));
    assert_eq!(roam_work.facts["refreshed_peers"], 1);
    assert_eq!(roam_work.facts["skipped_revoked_peers"], 1);
    assert!(g_work.is_cancelled());
    assert!(!g_fam.is_cancelled());
    assert_eq!(handle.runtime.tunnels.list().await.len(), 1);

    // Immediate duplicate automatic roam is cleanly debounced.
    let debounced = network_roam(&link, &work_req).await;
    assert_eq!(debounced.code, ResponseCode::Ok);
    assert_eq!(debounced.facts["debounced"], true);
    assert_eq!(debounced.facts["roam_count"], 1);

    // Global wake roam: resets ladder cooldowns while StrictHold never escapes its pool.
    let roam_wake = network_roam(
        &link,
        &NetworkRoamParams {
            reason: Some("wake".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(roam_wake.code, ResponseCode::Ok, "{roam_wake:?}");
    assert_eq!(roam_wake.facts["debounced"], false);
    assert_eq!(roam_wake.facts["roam_count"], 2);
    assert_eq!(roam_wake.facts["ladder_reset"], true);
    assert!(g_fam.is_cancelled());

    let strict_sel = handle.runtime.protocol_ladder.select_outbound_at(
        "sg-strict",
        Some(&["sg-missing".to_string()]),
        OutagePolicy::StrictHold,
        &[us_quic],
        &handle.runtime.adaptive_scorer,
        Some("us-quic"),
        Instant::now(),
    );
    assert!(matches!(
        strict_sel,
        LadderSelectionOutcome::StrictHoldPoolExhausted {
            strict_hold: true,
            escaped_pool: false,
            ..
        }
    ));

    let st = network_roam_status(&link).await;
    assert_eq!(st.code, ResponseCode::Ok);
    assert_eq!(st.facts["roam_epoch"], 2);
    assert_eq!(st.facts["roam_count"], 2);
    assert_eq!(st.facts["suppressed_debounces"], 1);
    assert_eq!(st.facts["last_reason"], "wake");
    assert_eq!(st.facts["ladder_reset"], true);
    assert!(st.facts["circle_probe_timestamps_ms"]["work"].is_u64());
    assert!(st.facts["circle_probe_timestamps_ms"]["family"].is_u64());

    drop((g_work, g_fam));
    handle.shutdown().await;
    echo_task.abort();
    let _ = std::fs::remove_dir_all(&dir);
}
