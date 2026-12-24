//! Wave 82A concurrent stress runner for the `stream.*` L1 pipe.

use std::net::SocketAddr;

use flx_daemon::link_core::{
    LinkCoreClient, StreamFecEncodeParams, StreamFecRecoverParams, StreamFecRecoverShard,
    StreamFeedbackParams, StreamOpenParams, StreamProbeParams, StreamRecvParams, StreamSendParams,
    stream_close, stream_fec_encode, stream_fec_recover, stream_feedback, stream_open,
    stream_probe, stream_recv, stream_send,
};
use flx_daemon::{decode_strict_base64, encode_standard_base64};
use flx_i18n::ResponseCode;
use serde_json::json;
use tokio::task::JoinSet;

pub async fn stress_stream_pipe(
    link: &LinkCoreClient,
    udp_target: SocketAddr,
) -> (usize, usize, u64) {
    let open = stream_open(
        link,
        &StreamOpenParams {
            peer_id: "peer-a1".into(),
            circle_id: Some("circle-alpha".into()),
            stream_id: Some("strm-w82a-concurrent".into()),
            transport_mode: Some("datagram_hybrid".into()),
            owner_app: Some("mgo".into()),
            ttl_secs: Some(600),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        (open.code, &open.facts["fec_enabled"]),
        (ResponseCode::Ok, &json!(true))
    );

    // 1. 4-lane QoS WFQ: flood lower-priority lanes first, then high-priority lanes.
    let mut sends = JoinSet::new();
    for i in 0..12u64 {
        let (l, b64) = (
            link.clone(),
            encode_standard_base64(format!("av-{i}").as_bytes()),
        );
        let lane = if i % 2 == 0 {
            "realtime_av"
        } else {
            "spatial_sensor"
        };
        sends.spawn(async move {
            stream_send(
                &l,
                &StreamSendParams {
                    stream_id: "strm-w82a-concurrent".into(),
                    lane: lane.into(),
                    seq: 100 + i,
                    payload_b64: b64,
                    max_age_ms: Some(15_000),
                    ..Default::default()
                },
            )
            .await
        });
    }
    while let Some(r) = sends.join_next().await {
        assert_eq!(r.unwrap().code, ResponseCode::Ok);
    }
    for (lane, seq) in [("control_tunnel", 2u64), ("signaling", 1u64)] {
        let r = stream_send(
            link,
            &StreamSendParams {
                stream_id: "strm-w82a-concurrent".into(),
                lane: lane.into(),
                seq,
                payload_b64: encode_standard_base64(format!("hi-{seq}").as_bytes()),
                max_age_ms: Some(15_000),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(r.code, ResponseCode::Ok);
    }
    let page = stream_recv(
        link,
        &StreamRecvParams {
            stream_id: "strm-w82a-concurrent".into(),
            limit: Some(16),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(page.code, ResponseCode::Ok);
    let lanes: Vec<&str> = page.facts["frames"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["lane"].as_str().unwrap())
        .collect();
    assert_eq!(&lanes[..2], &["signaling", "control_tunnel"]);
    assert!(lanes.contains(&"realtime_av") && lanes.contains(&"spatial_sensor"));

    // Anti-starvation WFQ: flood signaling alongside realtime_av -> WFQ grant issued.
    for seq in 200..210u64 {
        assert_eq!(
            stream_send(
                link,
                &StreamSendParams {
                    stream_id: "strm-w82a-concurrent".into(),
                    lane: "signaling".into(),
                    seq,
                    payload_b64: encode_standard_base64(b"sig-burst"),
                    max_age_ms: Some(15_000),
                    ..Default::default()
                },
            )
            .await
            .code,
            ResponseCode::Ok
        );
    }
    assert_eq!(
        stream_send(
            link,
            &StreamSendParams {
                stream_id: "strm-w82a-concurrent".into(),
                lane: "realtime_av".into(),
                seq: 300,
                payload_b64: encode_standard_base64(b"av-no-starve"),
                max_age_ms: Some(15_000),
                ..Default::default()
            },
        )
        .await
        .code,
        ResponseCode::Ok
    );
    let burst = stream_recv(
        link,
        &StreamRecvParams {
            stream_id: "strm-w82a-concurrent".into(),
            limit: Some(10),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(burst.code, ResponseCode::Ok);
    assert!(burst.facts["anti_starvation_grants"].as_u64().unwrap() >= 1);

    // 2. Pure-integer EWMA ABR: 10% loss -> Congested + FEC redundancy >= 2500 bps.
    let fb = stream_feedback(
        link,
        &StreamFeedbackParams {
            stream_id: "strm-w82a-concurrent".into(),
            rtt_ms: 110,
            jitter_ms: Some(28),
            loss_rate_bps: 1_000,
            acked_bytes: Some(300_000),
            window_ms: Some(1_000),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        (fb.code, &fb.facts["abr"]["congestion_state"]),
        (ResponseCode::Ok, &json!("congested"))
    );
    assert!(fb.facts["abr"]["fec_redundancy_bps"].as_u64().unwrap() >= 2_500);

    // 3. FEC encode + deterministic 10% loss (1/10 dropped per block x 10 blocks) -> 100.0% recovery.
    let mut recovered_total = 0usize;
    for blk in 0..10usize {
        let orig: Vec<Vec<u8>> = (0..10usize)
            .map(|f| {
                (0..(96 + f * 17))
                    .map(|j| ((blk * 53 + f * 31 + j * 11) & 0xFF) as u8)
                    .collect()
            })
            .collect();
        let enc = stream_fec_encode(
            link,
            &StreamFecEncodeParams {
                stream_id: "strm-w82a-concurrent".into(),
                frames_b64: orig.iter().map(|v| encode_standard_base64(v)).collect(),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(enc.code, ResponseCode::Ok, "{enc:?}");
        let k = enc.facts["data_shards"].as_u64().unwrap() as usize;
        let m = enc.facts["parity_shards"].as_u64().unwrap() as usize;
        assert!(k == 10 && m >= 2);
        let drop_idx = blk % k;
        let surviving: Vec<StreamFecRecoverShard> = enc.facts["shards"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| s["shard_index"].as_u64().unwrap() as usize != drop_idx)
            .map(|s| StreamFecRecoverShard {
                shard_index: s["shard_index"].as_u64().unwrap() as usize,
                payload_b64: s["payload_b64"].as_str().unwrap().to_string(),
                circle_mac: s["circle_mac"].as_str().unwrap().to_string(),
            })
            .collect();
        let rec = stream_fec_recover(
            link,
            &StreamFecRecoverParams {
                stream_id: "strm-w82a-concurrent".into(),
                block_id: enc.facts["block_id"].as_u64().unwrap(),
                data_shards: k,
                parity_shards: m,
                shards: surviving,
                sender_peer_id: Some(enc.facts["sender_peer_id"].as_str().unwrap().to_string()),
                direction: Some("outbound".into()),
                expires_at_ms: Some(enc.facts["expires_at_ms"].as_u64().unwrap()),
                max_age_ms: None,
            },
        )
        .await;
        assert_eq!(
            (rec.code, &rec.facts["recovered"]),
            (ResponseCode::Ok, &json!(true))
        );
        let got: Vec<Vec<u8>> = rec.facts["frames_b64"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| decode_strict_base64(v.as_str().unwrap()).unwrap())
            .collect();
        assert_eq!(got, orig);
        recovered_total += got.len();
    }

    // 4. Real UDP loopback probe (2 x 16 = 32 probes) -> p99 < 15ms & lan_direct.
    let mut max_p99_ms = 0u64;
    for _ in 0..2 {
        let pr = stream_probe(
            link,
            &StreamProbeParams {
                stream_id: "strm-w82a-concurrent".into(),
                target: udp_target.to_string(),
                count: Some(16),
                timeout_ms: Some(200),
                acked_bytes: Some(6_000_000),
                window_ms: Some(1_000),
                lan_available: Some(true),
                p2p_available: Some(true),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(
            (
                pr.code,
                &pr.facts["probe"]["sent"],
                &pr.facts["probe"]["received"]
            ),
            (ResponseCode::Ok, &json!(16), &json!(16))
        );
        assert_eq!(
            (
                &pr.facts["measured_loss_rate_bps"],
                &pr.facts["active_path"]
            ),
            (&json!(0), &json!("lan_direct")),
            "probe facts={}",
            pr.facts
        );
        let p99 = pr.facts["probe"]["p99_rtt_ms"].as_u64().unwrap();
        max_p99_ms = max_p99_ms.max(p99);
        let p99_cap = if std::env::var_os("CI").is_some() {
            50
        } else {
            15
        };
        assert!(p99 < p99_cap, "UDP loopback p99={p99}ms >= {p99_cap}ms");
    }
    assert_eq!(
        stream_close(link, "strm-w82a-concurrent", Some("done"))
            .await
            .code,
        ResponseCode::Ok
    );
    (recovered_total, 100, max_p99_ms)
}
