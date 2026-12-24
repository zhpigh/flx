//! Wave 73 zero-mock real UDS + real UDP E2E tests:
//! 1. `stream_pipe` + `flx_mesh::fec` block-level loss recovery (8% loss ABR -> auto (k=10, m=2)
//!    -> 20% drop -> 100% byte-exact recovery, bounded `MAX_FEC_BLOCKS = 16`, MAC/revocation/tamper guards).
//! 2. `stream_pipe` + `flx_mesh::path_probe::UdpPathProber` real UDP loopback RTT probe feeding
//!    ABR & path switcher (`<15ms` -> `lan_direct`, high bitrate) + production SSRF/NAT64/`.local`/
//!    non-canonical IPv4/cross-circle `.flx` fail-closed negative matrix.
//! 3. Anti-poisoning split-DNS & MagicDNS control plane (`dns.cache_stats`, `dns.flush_cache`,
//!    `dns.explain_split`): `.flx` circle hard isolation, CN direct vs overseas encrypted DNS,
//!    Bogon/private/loopback/NAT64/Fake-IP poisoning interception, cache stats/flush, unknown-field
//!    and `untrusted_external` fail-closed guards.

#[path = "support/wave73_helpers.rs"]
mod support;

use std::fs;

use flx_daemon::link_core::{
    StreamFecEncodeParams, StreamFecRecoverParams, StreamFecRecoverShard, StreamFeedbackParams,
    StreamOpenParams, StreamProbeParams, StreamStatusParams, stream_fec_encode, stream_fec_recover,
    stream_feedback, stream_open, stream_probe, stream_status,
};
use flx_daemon::{MAX_FEC_BLOCKS, decode_strict_base64, encode_standard_base64};
use flx_i18n::{MessageKey, ResponseCode};
use flx_mesh::UdpProbeResponder;
use serde_json::json;
use support::{
    add_circle_peer, assert_fec_bounded_inflight, run_split_dns_e2e_suite, spawn_daemon,
};

#[tokio::test]
async fn wave73_stream_fec_encode_loss_recovery_and_bounded_buffer_e2e() {
    let (h, client, link, dir) = spawn_daemon("fec").await;
    let _ = add_circle_peer(&h, "personal", "peer-av-1", "studio", true).await;

    // 1. reliable_only defaults fec_enabled=false and refuses FEC operations with CONFLICT.
    let rel = stream_open(
        &link,
        &StreamOpenParams {
            peer_id: "peer-av-1".into(),
            stream_id: Some("strm-w73-rel".into()),
            transport_mode: Some("reliable_only".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(rel.code, ResponseCode::Ok);
    assert_eq!(rel.facts["fec_enabled"], json!(false));
    let rel_fec = stream_fec_encode(
        &link,
        &StreamFecEncodeParams {
            stream_id: "strm-w73-rel".into(),
            frames_b64: vec![encode_standard_base64(b"frame-0")],
            ..Default::default()
        },
    )
    .await;
    assert_eq!(rel_fec.code, ResponseCode::Conflict);

    // 2. datagram_hybrid defaults fec_enabled=true.
    let open = stream_open(
        &link,
        &StreamOpenParams {
            peer_id: "peer-av-1".into(),
            stream_id: Some("strm-w73-fec".into()),
            transport_mode: Some("datagram_hybrid".into()),
            owner_app: Some("mgo".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(open.code, ResponseCode::Ok, "{open:?}");
    assert_eq!(open.facts["fec_enabled"], json!(true));

    // 3. Report 8% loss via stream.feedback -> ABR recommends fec_redundancy_bps >= 2000.
    let fb = stream_feedback(
        &link,
        &StreamFeedbackParams {
            stream_id: "strm-w73-fec".into(),
            rtt_ms: 95,
            jitter_ms: Some(25),
            loss_rate_bps: 800,
            acked_bytes: Some(400_000),
            window_ms: Some(1_000),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(fb.code, ResponseCode::Ok, "{fb:?}");
    let rec_fec_bps = fb.facts["abr"]["fec_redundancy_bps"].as_u64().unwrap();
    assert!(rec_fec_bps >= 2_000, "rec_fec_bps={rec_fec_bps}");

    // 4. Encode 10 variable-length realtime_av frames -> auto-selects k=10, m>=2.
    let orig_frames: Vec<Vec<u8>> = (0..10usize)
        .map(|i| {
            (0..(80 + i * 19))
                .map(|j| ((i * 37 + j * 13 + 7) & 0xff) as u8)
                .collect()
        })
        .collect();
    let orig_b64: Vec<String> = orig_frames
        .iter()
        .map(|f| encode_standard_base64(f))
        .collect();

    let enc = stream_fec_encode(
        &link,
        &StreamFecEncodeParams {
            stream_id: "strm-w73-fec".into(),
            frames_b64: orig_b64,
            ..Default::default()
        },
    )
    .await;
    assert_eq!(enc.code, ResponseCode::Ok, "{enc:?}");
    let k = enc.facts["data_shards"].as_u64().unwrap() as usize;
    let m = enc.facts["parity_shards"].as_u64().unwrap() as usize;
    assert_eq!(k, 10);
    assert!(m >= 2, "expected m>=2 from 8% loss ABR, got m={m}");
    let block_id = enc.facts["block_id"].as_u64().unwrap();
    let expires_at_ms = enc.facts["expires_at_ms"].as_u64().unwrap();
    let sender_peer_id = enc.facts["sender_peer_id"].as_str().unwrap().to_string();
    let shards_json = enc.facts["shards"].as_array().unwrap();
    assert_eq!(shards_json.len(), k + m);

    // 5. Simulate 20% loss by dropping data shards #1 and #6; recover 100% byte-exact frames.
    let surviving: Vec<StreamFecRecoverShard> = shards_json
        .iter()
        .filter(|s| !matches!(s["shard_index"].as_u64().unwrap(), 1 | 6))
        .map(|s| StreamFecRecoverShard {
            shard_index: s["shard_index"].as_u64().unwrap() as usize,
            payload_b64: s["payload_b64"].as_str().unwrap().to_string(),
            circle_mac: s["circle_mac"].as_str().unwrap().to_string(),
        })
        .collect();
    assert_eq!(surviving.len(), k + m - 2);

    let rec = stream_fec_recover(
        &link,
        &StreamFecRecoverParams {
            stream_id: "strm-w73-fec".into(),
            block_id,
            data_shards: k,
            parity_shards: m,
            shards: surviving.clone(),
            sender_peer_id: Some(sender_peer_id.clone()),
            direction: Some("outbound".into()),
            expires_at_ms: Some(expires_at_ms),
            max_age_ms: None,
        },
    )
    .await;
    assert_eq!(rec.code, ResponseCode::Ok, "{rec:?}");
    assert_eq!(rec.facts["recovered"], json!(true));
    assert_eq!(rec.facts["missing_data_shards"], json!(2));
    let recovered_frames: Vec<Vec<u8>> = rec.facts["frames_b64"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| decode_strict_base64(v.as_str().unwrap()).unwrap())
        .collect();
    assert_eq!(recovered_frames, orig_frames);

    // 6. Verify stream.status counters & bounded MAX_FEC_BLOCKS = 16 reassembly cap.
    let st = stream_status(
        &link,
        &StreamStatusParams {
            stream_id: Some("strm-w73-fec".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(st.code, ResponseCode::Ok);
    assert_eq!(st.facts["fec_blocks_encoded"], json!(1));
    assert_eq!(st.facts["fec_blocks_recovered"], json!(1));
    assert_eq!(st.facts["fec_shards_recovered"], json!(2));

    assert_fec_bounded_inflight(&link, "strm-w73-fec", &sender_peer_id).await;
    let st2 = stream_status(
        &link,
        &StreamStatusParams {
            stream_id: Some("strm-w73-fec".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(st2.facts["fec_inflight_blocks"], json!(MAX_FEC_BLOCKS));

    // 7. Negative security: tampered MAC, untrusted_external, unknown fields, and peer revocation.
    let mut bad_shards = surviving;
    bad_shards[0].circle_mac = "0".repeat(64);
    let tampered = stream_fec_recover(
        &link,
        &StreamFecRecoverParams {
            stream_id: "strm-w73-fec".into(),
            block_id,
            data_shards: k,
            parity_shards: m,
            shards: bad_shards,
            sender_peer_id: Some(sender_peer_id),
            direction: Some("outbound".into()),
            expires_at_ms: Some(expires_at_ms),
            max_age_ms: None,
        },
    )
    .await;
    assert_eq!(tampered.code, ResponseCode::Unauthorized);

    assert_eq!(
        client
            .call(
                "stream.fec_encode",
                json!({
                    "stream_id": "strm-w73-fec",
                    "frames_b64": [encode_standard_base64(b"x")],
                    "trust": "untrusted_external"
                }),
            )
            .await
            .code,
        ResponseCode::Unauthorized
    );
    assert_eq!(
        client
            .call(
                "stream.fec_encode",
                json!({
                    "stream_id": "strm-w73-fec",
                    "frames_b64": [encode_standard_base64(b"x")],
                    "extra_bad_key": true
                }),
            )
            .await
            .code,
        ResponseCode::InvalidArgument
    );

    let _ = h.runtime.stream_pipe.revoke_peer("peer-av-1").await;
    let revoked_enc = stream_fec_encode(
        &link,
        &StreamFecEncodeParams {
            stream_id: "strm-w73-fec".into(),
            frames_b64: vec![encode_standard_base64(b"after-revoke")],
            ..Default::default()
        },
    )
    .await;
    assert_eq!(revoked_enc.code, ResponseCode::Unauthorized);

    h.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave73_stream_real_udp_probe_abr_and_ssrf_guard_e2e() {
    let responder = UdpProbeResponder::start_loopback().await.unwrap();
    let (h, client, link, dir) = spawn_daemon("probe").await;
    let _ = add_circle_peer(&h, "personal", "peer-lan-1", "mac-studio", true).await;
    let (work_fqdn, _) = add_circle_peer(&h, "work", "peer-work-1", "work-box", true).await;

    let open = stream_open(
        &link,
        &StreamOpenParams {
            peer_id: "peer-lan-1".into(),
            stream_id: Some("strm-w73-probe".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(open.code, ResponseCode::Ok);
    assert_eq!(open.facts["active_path"], json!("p2p_punch"));

    // 1. Production SSRF matrix (loopback flag OFF): loopback, NAT64, non-canonical IPv4, .local, cross-circle .flx.
    let lb_target = responder.listen_addr.to_string();
    let cross_circle_target = format!("{work_fqdn}:5000");
    for (bad_target, expect_ssrf) in [
        (lb_target.as_str(), true),
        ("[64:ff9b::7f00:1]:443", true),
        ("0x7f000001:443", false),
        ("printer.local:5353", true),
        (cross_circle_target.as_str(), true),
    ] {
        let r = stream_probe(
            &link,
            &StreamProbeParams {
                stream_id: "strm-w73-probe".into(),
                target: bad_target.into(),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(
            r.code,
            ResponseCode::InvalidArgument,
            "target={bad_target} {r:?}"
        );
        if expect_ssrf {
            assert_eq!(
                r.message_key,
                MessageKey::ErrSubSsrfBlocked,
                "target={bad_target}"
            );
        }
    }
    assert_eq!(
        client
            .call(
                "stream.probe",
                json!({ "stream_id": "strm-w73-probe", "target": lb_target, "trust": "untrusted_external" })
            )
            .await
            .code,
        ResponseCode::Unauthorized
    );
    assert_eq!(
        client
            .call(
                "stream.probe",
                json!({ "stream_id": "strm-w73-probe", "target": lb_target, "sneaky": 1 })
            )
            .await
            .code,
        ResponseCode::InvalidArgument
    );

    // 2. Explicit test loopback flag ON -> real UDP echo RTT probe (<15ms, lan_direct, high bitrate).
    h.runtime
        .stream_pipe
        .set_allow_loopback_probe_for_test(true);
    let probed = stream_probe(
        &link,
        &StreamProbeParams {
            stream_id: "strm-w73-probe".into(),
            target: responder.listen_addr.to_string(),
            count: Some(6),
            timeout_ms: Some(200),
            acked_bytes: Some(5_000_000),
            window_ms: Some(1_000),
            lan_available: Some(true),
            p2p_available: Some(true),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(probed.code, ResponseCode::Ok, "{probed:?}");
    assert_eq!(probed.facts["probe"]["sent"], json!(6));
    assert_eq!(probed.facts["probe"]["received"], json!(6));
    assert_eq!(probed.facts["measured_loss_rate_bps"], json!(0));
    assert!(probed.facts["measured_rtt_ms"].as_u64().unwrap() < 15);
    assert_eq!(probed.facts["active_path"], json!("lan_direct"));
    assert_eq!(probed.facts["path_switched"], json!(true));
    assert!(probed.facts["recommended_bitrate_kbps"].as_u64().unwrap() >= 20_000);
    assert!(responder.pongs_sent() >= 6);

    h.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave73_split_dns_anti_poisoning_and_magic_dns_isolation_e2e() {
    run_split_dns_e2e_suite().await;
}
