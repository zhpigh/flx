//! Wave 75 zero-mock audit remediation regression tests:
//! 1. [P1] `health.evaluate_failover`: AI 2PC `PendingConfirm` returns `ApprovalRequired` +
//!    `pending_tx` without falsely reporting `switched: true` or mutating `rt.failover`, and
//!    `config_override` never pollutes global persistent `guard.config`.
//! 2. [P2] `stream.fec_recover`: composite `(sender_peer_id, block_id)` keying isolates same
//!    `block_id = 1` across outbound/inbound senders while preserving `MAX_FEC_BLOCKS = 16` cap.

#[allow(dead_code)]
#[path = "support/wave73_helpers.rs"]
mod w73_support;
#[allow(dead_code)]
#[path = "support/wave74_helpers.rs"]
mod w74_support;

use std::fs;
use std::time::Instant;

use flx_core::{DEFAULT_FAILOVER_COOLDOWN_MS, DEFAULT_FAILOVER_FAILURE_THRESHOLD};
use flx_daemon::link_core::{
    LinkCoreClient, StreamFecEncodeParams, StreamFecRecoverParams, StreamFecRecoverShard,
    StreamOpenParams, StreamStatusParams, health_failover_status, stream_fec_encode,
    stream_fec_recover, stream_open, stream_status,
};
use flx_daemon::{MAX_FEC_BLOCKS, decode_strict_base64, encode_standard_base64};
use flx_i18n::{ResponseCode, ResponseEnvelope};
use serde_json::json;
use w73_support::{add_circle_peer, pack_fec_shards_2_1, sign_fec_shard_2_1, spawn_daemon};
use w74_support::{seed_failover_pool, spawn_w74_daemon};

async fn recover_one(
    link: &LinkCoreClient,
    block_id: u64,
    sender: &str,
    dir: &str,
    exp: u64,
    shard: StreamFecRecoverShard,
) -> ResponseEnvelope {
    stream_fec_recover(
        link,
        &StreamFecRecoverParams {
            stream_id: "strm-w75-fec".into(),
            block_id,
            data_shards: 2,
            parity_shards: 1,
            shards: vec![shard],
            sender_peer_id: Some(sender.into()),
            direction: Some(dir.into()),
            expires_at_ms: Some(exp),
            max_age_ms: None,
        },
    )
    .await
}

fn decode_frames(env: &ResponseEnvelope) -> Vec<Vec<u8>> {
    env.facts["frames_b64"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| decode_strict_base64(v.as_str().unwrap()).unwrap())
        .collect()
}

fn assert_default_failover_cfg(st: &ResponseEnvelope) {
    assert_eq!(
        st.facts["config"]["failure_threshold"],
        json!(DEFAULT_FAILOVER_FAILURE_THRESHOLD)
    );
    assert_eq!(
        st.facts["config"]["cooldown_ms"],
        json!(DEFAULT_FAILOVER_COOLDOWN_MS)
    );
}

#[tokio::test]
async fn wave75_p1_ai_evaluate_failover_pending_confirm_and_non_persistent_config_override() {
    let (dir, handle, client, link) = spawn_w74_daemon("w75-p1").await;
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

    // 1. AI non-switching evaluation with config_override MUST NOT pollute global config or state.
    let ai_hold = client
        .call(
            "health.evaluate_failover",
            json!({
                "group": "pool-hk", "consecutive_failures": 1, "failure_threshold": 2,
                "cooldown_ms": 1_000, "now_ms": 1_000_000,
                "actor_kind": "ai", "actor_id": "agent-w75"
            }),
        )
        .await;
    assert_eq!(ai_hold.code, ResponseCode::Ok, "{ai_hold:?}");
    assert_eq!(ai_hold.facts["switched"], json!(false));
    assert_eq!(ai_hold.facts["failure_threshold"], json!(2));
    assert_eq!(ai_hold.facts["cooldown_ms"], json!(1_000));

    let st0 = health_failover_status(&link, Some("pool-hk")).await;
    assert_default_failover_cfg(&st0);
    assert_eq!(st0.facts["total_switches"], json!(0));
    assert!(
        handle
            .runtime
            .failover
            .group_active_outbound("pool-hk")
            .is_none()
    );

    // 2. AI switching evaluation MUST enter 2PC ApprovalRequired with pending_tx, report
    //    switched=false / committed=false, and leave rt.failover & guard.config untouched.
    let ai_prop = client
        .call(
            "health.evaluate_failover",
            json!({
                "group": "pool-hk", "consecutive_failures": 1, "failure_threshold": 1,
                "cooldown_ms": 1_000, "now_ms": 1_000_000,
                "actor_kind": "ai", "actor_id": "agent-w75"
            }),
        )
        .await;
    assert_eq!(ai_prop.code, ResponseCode::ApprovalRequired, "{ai_prop:?}");
    assert_eq!(ai_prop.facts["committed"], json!(false));
    assert_eq!(ai_prop.facts["switched"], json!(false));
    assert_eq!(ai_prop.facts["previous_outbound"], json!("hk-dead"));
    assert_eq!(ai_prop.facts["selected_outbound"], json!("hk-dead"));
    assert_eq!(ai_prop.facts["proposed_outbound"], json!("hk-fast"));
    assert_eq!(ai_prop.facts["total_switches"], json!(0));
    let tx_id = ai_prop.facts["pending_tx"]["tx_id"].as_str().unwrap();
    assert!(!tx_id.is_empty());
    assert_eq!(
        ai_prop.facts["pending_tx"]["proposed_outbound"],
        json!("hk-fast")
    );

    let st1 = health_failover_status(&link, Some("pool-hk")).await;
    assert_default_failover_cfg(&st1);
    assert_eq!(st1.facts["total_switches"], json!(0));
    assert!(
        handle
            .runtime
            .failover
            .group_active_outbound("pool-hk")
            .is_none()
    );

    let rb = client
        .call(
            "rollback",
            json!({ "reason": "human_reject", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(rb.code, ResponseCode::RollbackTriggered, "{rb:?}");
    assert_eq!(
        handle.control_plane.status().await.selected_outbound,
        "hk-dead"
    );

    // 3. Human evaluation with temporary override commits switch while preserving global config.
    let human_sw = client
        .call(
            "health.evaluate_failover",
            json!({
                "group": "pool-hk", "consecutive_failures": 1, "failure_threshold": 1,
                "cooldown_ms": 2_000, "now_ms": 1_000_000, "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(human_sw.code, ResponseCode::Ok, "{human_sw:?}");
    assert_eq!(human_sw.facts["committed"], json!(true));
    assert_eq!(human_sw.facts["switched"], json!(true));
    assert_eq!(human_sw.facts["selected_outbound"], json!("hk-fast"));
    assert_eq!(human_sw.facts["total_switches"], json!(1));
    assert_eq!(
        handle.control_plane.status().await.selected_outbound,
        "hk-fast"
    );

    let st2 = health_failover_status(&link, Some("pool-hk")).await;
    assert_default_failover_cfg(&st2);
    assert_eq!(st2.facts["total_switches"], json!(1));
    assert_eq!(
        st2.facts["group_status"]["active_outbound"],
        json!("hk-fast")
    );

    // 4. AI non-global group switch is rejected fail-closed without mutating rt.failover.
    let sel_us = client
        .call(
            "node.select",
            json!({ "outbound": "us-outside", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(sel_us.code, ResponseCode::Ok);
    let ai_nonglobal = client
        .call(
            "health.evaluate_failover",
            json!({
                "group": "pool-hk", "consecutive_failures": 5, "now_ms": 1_100_000,
                "actor_kind": "ai", "actor_id": "agent-w75"
            }),
        )
        .await;
    assert_eq!(ai_nonglobal.code, ResponseCode::Unauthorized);
    assert_eq!(
        handle
            .runtime
            .failover
            .status_snapshot(Some("pool-hk"))
            .total_switches,
        1
    );

    handle.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave75_p2_stream_fec_recover_isolates_same_block_id_across_senders_and_caps_inflight() {
    let (h, _client, link, dir) = spawn_daemon("w75-fec").await;
    let _ = add_circle_peer(&h, "personal", "peer-av-2", "studio", true).await;

    let open = stream_open(
        &link,
        &StreamOpenParams {
            peer_id: "peer-av-2".into(),
            stream_id: Some("strm-w75-fec".into()),
            transport_mode: Some("datagram_hybrid".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(open.code, ResponseCode::Ok, "{open:?}");

    let out_frames: [&[u8]; 2] = [b"OUT-FRAME-0000", b"OUT-FRAME-1111"];
    let enc = stream_fec_encode(
        &link,
        &StreamFecEncodeParams {
            stream_id: "strm-w75-fec".into(),
            frames_b64: out_frames
                .iter()
                .map(|f| encode_standard_base64(f))
                .collect(),
            block_id: Some(1),
            parity_shards: Some(1),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(enc.code, ResponseCode::Ok, "{enc:?}");
    let out_sender = enc.facts["sender_peer_id"].as_str().unwrap().to_string();
    let out_exp = enc.facts["expires_at_ms"].as_u64().unwrap();
    let out_shards: Vec<StreamFecRecoverShard> = enc.facts["shards"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| StreamFecRecoverShard {
            shard_index: s["shard_index"].as_u64().unwrap() as usize,
            payload_b64: s["payload_b64"].as_str().unwrap().to_string(),
            circle_mac: s["circle_mac"].as_str().unwrap().to_string(),
        })
        .collect();

    // Build real authenticated inbound shards with IDENTICAL block_id=1 & identical geometry.
    let in_frames: [&[u8]; 2] = [b"INB-FRAME-AAAA", b"INB-FRAME-BBBB"];
    let in_raw = pack_fec_shards_2_1(&in_frames);
    let in_shards: Vec<StreamFecRecoverShard> = {
        let c = h.runtime.wave31.circles.read().await;
        in_raw
            .iter()
            .enumerate()
            .map(|(i, raw)| sign_fec_shard_2_1(&c, "strm-w75-fec", "peer-av-2", 1, i, out_exp, raw))
            .collect()
    };

    // Interleave outbound shard #0 & inbound shard #1 on block_id=1 -> strictly isolated.
    let r_out_0 = recover_one(
        &link,
        1,
        &out_sender,
        "outbound",
        out_exp,
        out_shards[0].clone(),
    )
    .await;
    assert_eq!(r_out_0.code, ResponseCode::Ok, "{r_out_0:?}");
    assert_eq!(r_out_0.facts["recovered"], json!(false));
    assert_eq!(r_out_0.facts["inflight_blocks"], json!(1));

    let r_in_1 = recover_one(
        &link,
        1,
        "peer-av-2",
        "inbound",
        out_exp,
        in_shards[1].clone(),
    )
    .await;
    assert_eq!(r_in_1.code, ResponseCode::Ok, "{r_in_1:?}");
    assert_eq!(r_in_1.facts["recovered"], json!(false));
    assert_eq!(r_in_1.facts["received_shards"], json!(1));
    assert_eq!(r_in_1.facts["inflight_blocks"], json!(2));

    let r_out_done = recover_one(
        &link,
        1,
        &out_sender,
        "outbound",
        out_exp,
        out_shards[2].clone(),
    )
    .await;
    assert_eq!(r_out_done.code, ResponseCode::Ok, "{r_out_done:?}");
    assert_eq!(r_out_done.facts["recovered"], json!(true));
    assert_eq!(r_out_done.facts["inflight_blocks"], json!(1));
    assert_eq!(
        decode_frames(&r_out_done),
        vec![out_frames[0].to_vec(), out_frames[1].to_vec()]
    );

    let r_in_done = recover_one(
        &link,
        1,
        "peer-av-2",
        "inbound",
        out_exp,
        in_shards[2].clone(),
    )
    .await;
    assert_eq!(r_in_done.code, ResponseCode::Ok, "{r_in_done:?}");
    assert_eq!(r_in_done.facts["recovered"], json!(true));
    assert_eq!(r_in_done.facts["inflight_blocks"], json!(0));
    assert_eq!(
        decode_frames(&r_in_done),
        vec![in_frames[0].to_vec(), in_frames[1].to_vec()]
    );

    // Verify MAX_FEC_BLOCKS = 16 cap across both senders combined (10 out + 10 in = 20 -> 16).
    for bid in 10..20u64 {
        let (out_sh, in_sh) = {
            let c = h.runtime.wave31.circles.read().await;
            (
                sign_fec_shard_2_1(&c, "strm-w75-fec", &out_sender, bid, 0, out_exp, &in_raw[0]),
                sign_fec_shard_2_1(&c, "strm-w75-fec", "peer-av-2", bid, 0, out_exp, &in_raw[0]),
            )
        };
        for (sender, dir_s, sh) in [
            (out_sender.as_str(), "outbound", out_sh),
            ("peer-av-2", "inbound", in_sh),
        ] {
            let p = recover_one(&link, bid, sender, dir_s, out_exp, sh).await;
            assert_eq!(p.code, ResponseCode::Ok, "{p:?}");
            assert!(p.facts["inflight_blocks"].as_u64().unwrap() as usize <= MAX_FEC_BLOCKS);
        }
    }
    let st = stream_status(
        &link,
        &StreamStatusParams {
            stream_id: Some("strm-w75-fec".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(st.facts["fec_inflight_blocks"], json!(MAX_FEC_BLOCKS));

    h.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
