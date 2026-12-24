//! Wave 65 zero-mock E2E tests for `sovereign.stream.v1` 4-lane low-latency real-time stream pipe:
//! - 4-lane strict-priority + SWRR/WFQ anti-starvation scheduling
//! - Real async timer frame expiration (`dropped_expired`) and `network.roam` expiry purge
//! - Drop-oldest bounded ring (`MAX_FRAMES_PER_LANE = 128`) on `realtime_av`/`spatial_sensor` vs
//!   explicit `CONFLICT` backpressure on `signaling`/`control_tunnel`
//! - `expires_at_ms` & frame deadline clamping + idempotent close
//! - Full security negative controls & revocation cascade (`support/wave65_stream_sec.rs`)

#[path = "support/wave65_stream.rs"]
mod support;
#[path = "support/wave65_stream_sec.rs"]
mod support_sec;

use std::fs;
use std::time::Duration;

use flx_daemon::link_core::{
    NetworkRoamParams, StreamOpenParams, StreamRecvParams, StreamSendParams, StreamStatusParams,
    network_roam, stream_close, stream_open, stream_recv, stream_send, stream_status,
};
use flx_daemon::{
    MAX_FRAME_MAX_AGE_MS, MAX_FRAMES_PER_LANE, MAX_STREAM_TTL_SECS, encode_standard_base64,
};
use flx_i18n::ResponseCode;
use serde_json::json;
use support::{add_peer, now_ms, spawn_daemon};

#[tokio::test]
async fn wave65_four_lane_priority_wfq_anti_starvation_and_expiry_e2e() {
    let (h, _client, link, dir) = spawn_daemon("wfq-exp").await;
    add_peer(&h, "personal", "peer-sen-1", "Vision").await;
    let local_peer = h.runtime.mesh.read().await.identity().node_id().to_string();

    let open = stream_open(
        &link,
        &StreamOpenParams {
            peer_id: "peer-sen-1".into(),
            stream_id: Some("strm-wfq-1".into()),
            owner_app: Some("sen".into()),
            ttl_secs: Some(600),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(open.code, ResponseCode::Ok, "{open:?}");
    assert_eq!(open.facts["state"], json!("open"));
    assert_eq!(open.facts["local_peer_id"], json!(local_peer));
    assert_ne!(open.facts["local_peer_id"], json!("local"));

    // 1. Enqueue realtime_av FIRST, then signaling -> signaling MUST dequeue before realtime_av.
    let av_b64 = encode_standard_base64(b"av-frame-0");
    let sig_b64 = encode_standard_base64(b"sig-frame-0");
    let ctrl_b64 = encode_standard_base64(b"ctrl-frame-0");
    let sp_b64 = encode_standard_base64(b"spatial-frame-0");

    for (lane, seq, b64) in [
        ("realtime_av", 1u64, av_b64.as_str()),
        ("spatial_sensor", 2, sp_b64.as_str()),
        ("control_tunnel", 3, ctrl_b64.as_str()),
        ("signaling", 4, sig_b64.as_str()),
    ] {
        let r = stream_send(
            &link,
            &StreamSendParams {
                stream_id: "strm-wfq-1".into(),
                lane: lane.into(),
                seq,
                payload_b64: b64.into(),
                max_age_ms: Some(10_000),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(r.code, ResponseCode::Ok, "lane={lane} {r:?}");
        assert_eq!(r.facts["sender_peer_id"], json!(local_peer));
        assert_eq!(r.facts["circle_mac"].as_str().unwrap().len(), 64);
    }

    let page = stream_recv(
        &link,
        &StreamRecvParams {
            stream_id: "strm-wfq-1".into(),
            limit: Some(16),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(page.code, ResponseCode::Ok, "{page:?}");
    let lanes: Vec<&str> = page.facts["frames"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["lane"].as_str().unwrap())
        .collect();
    assert_eq!(
        lanes,
        vec![
            "signaling",
            "control_tunnel",
            "realtime_av",
            "spatial_sensor"
        ]
    );
    assert_eq!(page.facts["has_more"], json!(false));

    // 2. Anti-starvation WFQ: flood 10 signaling frames alongside 3 realtime_av frames.
    for seq in 10..20u64 {
        let r = stream_send(
            &link,
            &StreamSendParams {
                stream_id: "strm-wfq-1".into(),
                lane: "signaling".into(),
                seq,
                payload_b64: sig_b64.clone(),
                max_age_ms: Some(10_000),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(r.code, ResponseCode::Ok);
    }
    for seq in 20..23u64 {
        let r = stream_send(
            &link,
            &StreamSendParams {
                stream_id: "strm-wfq-1".into(),
                lane: "realtime_av".into(),
                seq,
                payload_b64: av_b64.clone(),
                max_age_ms: Some(10_000),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(r.code, ResponseCode::Ok);
    }
    let burst = stream_recv(
        &link,
        &StreamRecvParams {
            stream_id: "strm-wfq-1".into(),
            limit: Some(10),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(burst.code, ResponseCode::Ok);
    let b_lanes: Vec<&str> = burst.facts["frames"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["lane"].as_str().unwrap())
        .collect();
    assert_eq!(b_lanes[0], "signaling");
    assert!(
        b_lanes.contains(&"realtime_av"),
        "realtime_av must receive anti-starvation WFQ slots: {b_lanes:?}"
    );
    assert!(burst.facts["anti_starvation_grants"].as_u64().unwrap() >= 1);
    assert_eq!(burst.facts["has_more"], json!(true));

    // Drain remainder via single-lane filter.
    for lane in ["signaling", "realtime_av"] {
        let r = stream_recv(
            &link,
            &StreamRecvParams {
                stream_id: "strm-wfq-1".into(),
                lane: Some(lane.into()),
                limit: Some(16),
            },
        )
        .await;
        assert_eq!(r.code, ResponseCode::Ok);
    }

    // 3. Real async timer expiry -> dropped_expired increments and frame is not delivered.
    let short_res = stream_send(
        &link,
        &StreamSendParams {
            stream_id: "strm-wfq-1".into(),
            lane: "spatial_sensor".into(),
            seq: 99,
            payload_b64: sp_b64,
            max_age_ms: Some(25),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(short_res.code, ResponseCode::Ok);
    tokio::time::sleep(Duration::from_millis(55)).await;

    let after_exp = stream_recv(
        &link,
        &StreamRecvParams {
            stream_id: "strm-wfq-1".into(),
            limit: Some(16),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(after_exp.code, ResponseCode::Ok);
    assert_eq!(after_exp.facts["count"], json!(0));
    assert_eq!(after_exp.facts["dropped_expired"], json!(1));

    // 4. Lightweight network.roam hook purges expired frames and records roam_epoch.
    let _ = stream_send(
        &link,
        &StreamSendParams {
            stream_id: "strm-wfq-1".into(),
            lane: "realtime_av".into(),
            seq: 100,
            payload_b64: av_b64,
            max_age_ms: Some(20),
            ..Default::default()
        },
    )
    .await;
    tokio::time::sleep(Duration::from_millis(45)).await;
    let roam = network_roam(
        &link,
        &NetworkRoamParams {
            reason: Some("manual".into()),
            circle_id: Some("personal".into()),
            close_stale_conns: Some(false),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(roam.code, ResponseCode::Ok, "{roam:?}");
    let st = stream_status(
        &link,
        &StreamStatusParams {
            stream_id: Some("strm-wfq-1".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(st.code, ResponseCode::Ok);
    assert_eq!(st.facts["roam_epoch"], roam.facts["roam_epoch"]);
    assert_eq!(st.facts["dropped_expired"], json!(2));

    h.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave65_overflow_drop_oldest_vs_signaling_backpressure_and_clamping_e2e() {
    let (h, _client, link, dir) = spawn_daemon("ovf-clamp").await;
    add_peer(&h, "personal", "peer-av", "Mac").await;

    let before = now_ms();
    let open = stream_open(
        &link,
        &StreamOpenParams {
            peer_id: "peer-av".into(),
            stream_id: Some("strm-ovf-1".into()),
            expires_at_ms: Some(u64::MAX / 2),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(open.code, ResponseCode::Ok, "{open:?}");
    let clamped_stream_exp = open.facts["expires_at_ms"].as_u64().unwrap();
    assert!(clamped_stream_exp <= before + MAX_STREAM_TTL_SECS * 1000 + 5_000);

    let b64 = encode_standard_base64(b"frame-bytes");
    let before_f = now_ms();
    let f0 = stream_send(
        &link,
        &StreamSendParams {
            stream_id: "strm-ovf-1".into(),
            lane: "realtime_av".into(),
            seq: 0,
            payload_b64: b64.clone(),
            expires_at_ms: Some(u64::MAX / 2),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(f0.code, ResponseCode::Ok);
    assert!(f0.facts["expires_at_ms"].as_u64().unwrap() <= before_f + MAX_FRAME_MAX_AGE_MS + 5_000);

    for seq in 1..=(MAX_FRAMES_PER_LANE as u64 + 4) {
        let r = stream_send(
            &link,
            &StreamSendParams {
                stream_id: "strm-ovf-1".into(),
                lane: "realtime_av".into(),
                seq,
                payload_b64: b64.clone(),
                max_age_ms: Some(30_000),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(r.code, ResponseCode::Ok);
    }
    let st = stream_status(
        &link,
        &StreamStatusParams {
            stream_id: Some("strm-ovf-1".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        st.facts["lane_depths"]["realtime_av"],
        json!(MAX_FRAMES_PER_LANE)
    );
    assert_eq!(st.facts["dropped_overflow"], json!(5));
    assert_eq!(st.facts["dropped_stale"], json!(5));

    let first_av = stream_recv(
        &link,
        &StreamRecvParams {
            stream_id: "strm-ovf-1".into(),
            lane: Some("realtime_av".into()),
            limit: Some(1),
        },
    )
    .await;
    assert_eq!(first_av.facts["frames"][0]["seq"], json!(5));

    for seq in 0..(MAX_FRAMES_PER_LANE as u64) {
        let r = stream_send(
            &link,
            &StreamSendParams {
                stream_id: "strm-ovf-1".into(),
                lane: "signaling".into(),
                seq,
                payload_b64: b64.clone(),
                max_age_ms: Some(30_000),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(r.code, ResponseCode::Ok);
    }
    let bp = stream_send(
        &link,
        &StreamSendParams {
            stream_id: "strm-ovf-1".into(),
            lane: "signaling".into(),
            seq: 999,
            payload_b64: b64,
            max_age_ms: Some(30_000),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(bp.code, ResponseCode::Conflict, "{bp:?}");

    let cl1 = stream_close(&link, "strm-ovf-1", Some("done")).await;
    assert_eq!(cl1.code, ResponseCode::Ok);
    assert_eq!(cl1.facts["already_closed"], json!(false));
    assert_eq!(
        cl1.facts["cleared_frames"],
        json!(MAX_FRAMES_PER_LANE + (MAX_FRAMES_PER_LANE - 1))
    );
    let cl2 = stream_close(&link, "strm-ovf-1", Some("done")).await;
    assert_eq!(cl2.code, ResponseCode::Ok);
    assert_eq!(cl2.facts["already_closed"], json!(true));
    assert_eq!(cl2.facts["cleared_frames"], json!(0));

    h.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave65_security_mac_spoof_cross_circle_revoke_and_redaction_e2e() {
    support_sec::run_security_and_revocation_suite().await;
}
