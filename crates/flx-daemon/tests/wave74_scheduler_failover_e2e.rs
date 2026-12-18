//! Wave 74 zero-mock E2E tests:
//! 1. `sub.schedule_set` / `sub.schedule_status` (0 raw URL/token leakage, bounds & NOT_FOUND).
//! 2. `sub.schedule_tick` atomic zero-loss hot-swap & exponential backoff (capped at 6h) across
//!    empty/HTTP-500/SSRF-redirect responses, then clean recovery on valid v2 response.
//! 3. `health.evaluate_failover` / `health.failover_status`: lowest-EWMA dialable selection
//!    (skipping non-dialable protocols), cooldown flap suppression, and `StrictHold` isolation.
//! 4. Security negative matrix: `deny_unknown`, strict trim, `untrusted_external`, AI guards.

#[path = "support/wave74_helpers.rs"]
mod support;

use std::fs;
use std::time::Instant;

use flx_daemon::link_core::{
    FailoverEvaluateParams, SubScheduleSetParams, SubScheduleTickParams, health_evaluate_failover,
    health_failover_status, sub_schedule_set, sub_schedule_status, sub_schedule_tick,
};
use flx_i18n::ResponseCode;
use serde_json::json;
use support::{
    HttpSubReply, assert_wave74_negative_matrix, seed_failover_pool, spawn_mutable_sub_server,
    spawn_w74_daemon,
};

#[tokio::test]
async fn wave74_sub_scheduler_zero_loss_atomic_refresh_backoff_and_zero_url_leak() {
    let yaml_v1 = "proxies:\n  - name: US-W74-01\n    type: ss\n    server: 198.51.100.10\n    port: 8388\n    cipher: aes-256-gcm\n    password: pw1\n  - name: JP-W74-02\n    type: trojan\n    server: 198.51.100.11\n    port: 443\n    password: pw2\n";
    let yaml_v2 = "proxies:\n  - name: US-W74-01\n    type: ss\n    server: 198.51.100.10\n    port: 8388\n    cipher: aes-256-gcm\n    password: pw1\n  - name: SG-W74-03\n    type: trojan\n    server: 198.51.100.12\n    port: 443\n    password: pw3\n";
    let (addr, sub_reply) = spawn_mutable_sub_server(HttpSubReply::ok_yaml(yaml_v1)).await;
    let (dir, handle, client, link) = spawn_w74_daemon("subsched").await;
    handle.runtime.set_allow_loopback_sub_fetch_for_test(true);

    let secret = "W74_SUPER_SECRET_SUB_TOKEN_987654";
    let raw_url = format!("http://{addr}/api/sub?token={secret}&fmt=clash");
    let fetched = client
        .call(
            "sub.fetch",
            json!({ "url": raw_url, "group": "Airport-W74", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(fetched.code, ResponseCode::Ok, "{fetched:?}");
    assert_eq!(
        client
            .call(
                "node.select",
                json!({ "outbound": "US-W74-01", "actor_kind": "human" }),
            )
            .await
            .code,
        ResponseCode::Ok
    );

    // Validation: NOT_FOUND and out-of-range intervals.
    assert_eq!(
        sub_schedule_set(
            &link,
            &SubScheduleSetParams {
                sub_id: "Missing-Sub".into(),
                enabled: Some(true),
                interval_secs: Some(3_600),
            },
        )
        .await
        .code,
        ResponseCode::NotFound
    );
    for bad_iv in [899u64, 604_801u64] {
        assert_eq!(
            sub_schedule_set(
                &link,
                &SubScheduleSetParams {
                    sub_id: "Airport-W74".into(),
                    enabled: Some(true),
                    interval_secs: Some(bad_iv),
                },
            )
            .await
            .code,
            ResponseCode::InvalidArgument
        );
    }

    // Configure valid schedule; verify zero raw URL/token leakage.
    let set_ok = sub_schedule_set(
        &link,
        &SubScheduleSetParams {
            sub_id: "Airport-W74".into(),
            enabled: Some(true),
            interval_secs: Some(3_600),
        },
    )
    .await;
    assert_eq!(set_ok.code, ResponseCode::Ok, "{set_ok:?}");
    let first_due_ms = set_ok.facts["next_run_at_ms"].as_u64().unwrap();
    assert!(!serde_json::to_string(&set_ok).unwrap().contains(secret));

    let st_one = sub_schedule_status(&link, Some("Airport-W74")).await;
    assert_eq!(st_one.code, ResponseCode::Ok);
    assert_eq!(st_one.facts["interval_secs"], json!(3_600));
    assert!(!serde_json::to_string(&st_one).unwrap().contains(secret));

    // Failure #1: empty response -> preserve nodes, backoff 300s.
    *sub_reply.lock().unwrap() = HttpSubReply::ok_yaml("");
    let t1 = sub_schedule_tick(
        &link,
        &SubScheduleTickParams {
            sub_id: Some("Airport-W74".into()),
            now_ms: Some(first_due_ms),
            force: Some(false),
        },
    )
    .await;
    assert_eq!(t1.code, ResponseCode::Ok, "{t1:?}");
    assert_eq!(t1.facts["preserved_on_error_count"], json!(1));
    assert_eq!(
        t1.facts["results"][0]["outcome"],
        json!("preserved_on_error")
    );
    assert_eq!(
        t1.facts["results"][0]["preserved_existing_nodes"],
        json!(true)
    );
    assert_eq!(t1.facts["results"][0]["consecutive_failures"], json!(1));
    assert_eq!(t1.facts["results"][0]["backoff_secs"], json!(300));
    assert_eq!(
        handle.control_plane.status().await.selected_outbound,
        "US-W74-01"
    );

    // Failure #2: HTTP 500 -> backoff 600s.
    let due2 = t1.facts["results"][0]["next_run_at_ms"].as_u64().unwrap();
    *sub_reply.lock().unwrap() =
        HttpSubReply::status_only("HTTP/1.1 500 Internal Server Error", "err");
    let t2 = sub_schedule_tick(
        &link,
        &SubScheduleTickParams {
            sub_id: Some("Airport-W74".into()),
            now_ms: Some(due2),
            force: Some(false),
        },
    )
    .await;
    assert_eq!(
        t2.facts["results"][0]["error_code"],
        json!("ERR_SUB_HTTP_ERROR")
    );
    assert_eq!(t2.facts["results"][0]["consecutive_failures"], json!(2));
    assert_eq!(t2.facts["results"][0]["backoff_secs"], json!(600));

    // Failure #3: SSRF redirect -> blocked, backoff 1200s.
    let due3 = t2.facts["results"][0]["next_run_at_ms"].as_u64().unwrap();
    *sub_reply.lock().unwrap() = HttpSubReply::redirect("http://169.254.169.254/latest/meta-data");
    let t3 = sub_schedule_tick(
        &link,
        &SubScheduleTickParams {
            sub_id: Some("Airport-W74".into()),
            now_ms: Some(due3),
            force: Some(false),
        },
    )
    .await;
    assert_eq!(
        t3.facts["results"][0]["error_code"],
        json!("ERR_SUB_SSRF_BLOCKED")
    );
    assert_eq!(t3.facts["results"][0]["consecutive_failures"], json!(3));
    assert_eq!(t3.facts["results"][0]["backoff_secs"], json!(1200));

    // Failures #4..=#9 -> verify 6h (21_600s) backoff cap and 100% node preservation.
    let mut cur_due = t3.facts["results"][0]["next_run_at_ms"].as_u64().unwrap();
    for fail_n in 4u32..=9u32 {
        let t = sub_schedule_tick(
            &link,
            &SubScheduleTickParams {
                sub_id: Some("Airport-W74".into()),
                now_ms: Some(cur_due),
                force: Some(false),
            },
        )
        .await;
        assert_eq!(t.facts["results"][0]["consecutive_failures"], json!(fail_n));
        assert_eq!(
            t.facts["results"][0]["backoff_secs"],
            json!((300u64 << (fail_n - 1)).min(21_600))
        );
        cur_due = t.facts["results"][0]["next_run_at_ms"].as_u64().unwrap();
    }
    let kept: Vec<String> = handle
        .control_plane
        .list_nodes()
        .await
        .into_iter()
        .filter(|n| n.group.as_deref() == Some("Airport-W74"))
        .map(|n| n.name)
        .collect();
    assert_eq!(kept, vec!["US-W74-01", "JP-W74-02"]);

    // Valid v2 payload -> atomic hot-swap, reset backoff, advance next_run_at_ms.
    *sub_reply.lock().unwrap() = HttpSubReply::ok_yaml(yaml_v2);
    let ok = sub_schedule_tick(
        &link,
        &SubScheduleTickParams {
            sub_id: Some("Airport-W74".into()),
            now_ms: Some(cur_due),
            force: Some(false),
        },
    )
    .await;
    assert_eq!(ok.facts["refreshed_count"], json!(1));
    assert_eq!(ok.facts["results"][0]["outcome"], json!("refreshed"));
    assert_eq!(ok.facts["results"][0]["consecutive_failures"], json!(0));
    assert_eq!(ok.facts["results"][0]["backoff_secs"], json!(0));
    assert_eq!(
        ok.facts["results"][0]["next_run_at_ms"],
        json!(cur_due + 3_600 * 1_000)
    );
    let swapped: Vec<String> = handle
        .control_plane
        .list_nodes()
        .await
        .into_iter()
        .filter(|n| n.group.as_deref() == Some("Airport-W74"))
        .map(|n| n.name)
        .collect();
    assert_eq!(swapped, vec!["US-W74-01", "SG-W74-03"]);

    // Zero secret leakage in status and audit log.
    let status_all = sub_schedule_status(&link, None).await;
    let audit = client.call("audit.list", json!({})).await;
    assert!(!serde_json::to_string(&status_all).unwrap().contains(secret));
    assert!(!serde_json::to_string(&audit).unwrap().contains(secret));

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave74_ewma_failover_lowest_latency_cooldown_strict_hold_and_negative_matrix() {
    let (dir, handle, client, link) = spawn_w74_daemon("failover").await;
    seed_failover_pool(&handle, &client).await;

    let now = Instant::now();
    handle
        .runtime
        .adaptive_scorer
        .record_success_at("hk-slow", 95, now);
    handle
        .runtime
        .adaptive_scorer
        .record_success_at("hk-fast", 18, now);
    handle
        .runtime
        .adaptive_scorer
        .record_success_at("hk-snell", 2, now);
    handle
        .runtime
        .adaptive_scorer
        .record_success_at("us-outside", 5, now);

    // Below threshold -> stay on hk-dead.
    let below = health_evaluate_failover(
        &link,
        &FailoverEvaluateParams {
            group: Some("pool-hk".into()),
            consecutive_failures: Some(2),
            now_ms: Some(1_000_000),
            strict_hold: Some(true),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(below.code, ResponseCode::Ok);
    assert_eq!(below.facts["switched"], json!(false));
    assert_eq!(below.facts["selected_outbound"], json!("hk-dead"));

    // Threshold reached -> lowest-EWMA dialable hk-fast (skips non-dialable hk-snell & us-outside).
    let sw = health_evaluate_failover(
        &link,
        &FailoverEvaluateParams {
            group: Some("pool-hk".into()),
            consecutive_failures: Some(3),
            now_ms: Some(1_000_000),
            strict_hold: Some(true),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(sw.code, ResponseCode::Ok, "{sw:?}");
    assert_eq!(sw.facts["switched"], json!(true));
    assert_eq!(sw.facts["previous_outbound"], json!("hk-dead"));
    assert_eq!(sw.facts["selected_outbound"], json!("hk-fast"));
    assert_eq!(sw.facts["suppressed_by_cooldown"], json!(false));
    assert_eq!(sw.facts["strict_hold_preserved"], json!(true));
    assert_eq!(
        handle.control_plane.status().await.selected_outbound,
        "hk-fast"
    );

    // Cooldown hysteresis suppresses rapid flap.
    let flap = health_evaluate_failover(
        &link,
        &FailoverEvaluateParams {
            group: Some("pool-hk".into()),
            consecutive_failures: Some(5),
            now_ms: Some(1_010_000),
            strict_hold: Some(true),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(flap.facts["switched"], json!(false));
    assert_eq!(flap.facts["suppressed_by_cooldown"], json!(true));
    assert_eq!(flap.facts["suppressed_flaps"], json!(1));

    // Pool exhausted under StrictHold -> fail safe, never leak to us-outside.
    {
        let mut failed = handle.runtime.failed_nodes.write().await;
        failed.insert("hk-dead".into());
        failed.insert("hk-slow".into());
        failed.insert("hk-fast".into());
    }
    let exhausted = health_evaluate_failover(
        &link,
        &FailoverEvaluateParams {
            group: Some("pool-hk".into()),
            consecutive_failures: Some(4),
            now_ms: Some(1_040_000),
            strict_hold: Some(true),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(exhausted.facts["switched"], json!(false));
    assert_eq!(exhausted.facts["pool_exhausted"], json!(true));
    assert_eq!(exhausted.facts["strict_hold_preserved"], json!(true));
    assert_eq!(exhausted.facts["selected_outbound"], json!("hk-fast"));

    // Failover status telemetry & negative security matrix.
    let st = health_failover_status(&link, Some("pool-hk")).await;
    assert_eq!(st.code, ResponseCode::Ok, "{st:?}");
    assert_eq!(st.facts["total_switches"], json!(1));
    assert_eq!(st.facts["suppressed_flaps"], json!(1));
    assert_eq!(st.facts["pool_exhausted_count"], json!(1));
    assert_eq!(
        st.facts["group_status"]["last_switch"]["to_node"],
        json!("hk-fast")
    );

    assert_wave74_negative_matrix(&client).await;

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
