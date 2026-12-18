//! Wave 71 zero-mock real UDS + TCP E2E tests for unified L1 network base (`mgo` + `sen`):
//! 1. `mgo` remote desktop (`sovereign.stream.v1`): `datagram_hybrid`, `<15ms` `lan_direct`,
//!    weak-net AIMD drop + FEC redundancy + seamless path switch with 0 loss on `control_tunnel`,
//!    and smooth ABR recovery.
//! 2. `sen` DB/Redis/SSH/OSS (`tunnel.*` & `transfer.*`): `database_long_lived` keepalive/idle
//!    defaults + `reuse_key` dedup + real TCP echo; valid multi-hop `via_hops` + full SSRF/NAT64/
//!    `.local`/cross-circle/offline/loop/`>4` hop fail-closed matrix; `object_stream`
//!    (`max_inflight_chunks = 16`) vs `bulk` (`8`).
//! 3. Security negative controls (`support/wave71_l1.rs`).

#[path = "support/wave71_l1.rs"]
mod support;

use std::fs;

use flx_core::QosClass;
use flx_daemon::link_core::{
    StreamFeedbackParams, StreamOpenParams, StreamRecvParams, StreamSendParams, StreamStatusParams,
    TransferOfferParams, TunnelOpenParams, close_tunnel, list_tunnels, open_tunnel_with,
    stream_feedback, stream_open, stream_recv, stream_send, stream_status, transfer_offer,
    transfer_status,
};
use flx_daemon::{OBJECT_STREAM_MAX_INFLIGHT_CHUNKS, encode_standard_base64, sha256_hex};
use flx_i18n::ResponseCode;
use serde_json::json;
use support::{
    add_circle_peer, assert_invalid_multihop_matrix, run_negative_security_matrix, spawn_daemon,
    spawn_real_echo_server,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

#[tokio::test]
async fn wave71_mgo_remote_desktop_datagram_abr_and_seamless_path_switch_e2e() {
    let (h, _client, link, dir) = spawn_daemon("mgo-abr").await;
    let _ = add_circle_peer(&h, "personal", "peer-mgo-host", "mgo-host", true).await;

    let open = stream_open(
        &link,
        &StreamOpenParams {
            peer_id: "peer-mgo-host".into(),
            stream_id: Some("strm-mgo-desk-1".into()),
            owner_app: Some("mgo".into()),
            transport_mode: Some("datagram_hybrid".into()),
            ttl_secs: Some(600),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(open.code, ResponseCode::Ok, "{open:?}");
    assert_eq!(open.facts["transport_mode"], json!("datagram_hybrid"));
    assert_eq!(
        open.facts["lane_delivery"]["realtime_av"],
        json!("unreliable_datagram")
    );
    assert_eq!(
        open.facts["lane_delivery"]["spatial_sensor"],
        json!("unreliable_datagram")
    );
    assert_eq!(
        open.facts["lane_delivery"]["control_tunnel"],
        json!("reliable_ordered")
    );
    assert_eq!(open.facts["active_path"], json!("p2p_punch"));

    // 1. Low-latency LAN probe (8ms, 0% loss, 5MB/s -> 40 Mbps): promote to lan_direct.
    let lan_fb = stream_feedback(
        &link,
        &StreamFeedbackParams {
            stream_id: "strm-mgo-desk-1".into(),
            rtt_ms: 8,
            jitter_ms: Some(1),
            loss_rate_bps: 0,
            acked_bytes: Some(5_000_000),
            window_ms: Some(1_000),
            probed_path: Some("lan_direct".into()),
            lan_available: Some(true),
            p2p_available: Some(true),
        },
    )
    .await;
    assert_eq!(lan_fb.code, ResponseCode::Ok, "{lan_fb:?}");
    assert_eq!(lan_fb.facts["active_path"], json!("lan_direct"));
    assert_eq!(lan_fb.facts["path_switches"], json!(1));
    assert_eq!(lan_fb.facts["abr"]["congestion_state"], json!("healthy"));
    let lan_bitrate = lan_fb.facts["abr"]["recommended_bitrate_kbps"]
        .as_u64()
        .unwrap();
    assert!(lan_bitrate >= 20_000, "lan_bitrate={lan_bitrate}");
    assert_eq!(lan_fb.facts["abr"]["fec_redundancy_bps"], json!(0));

    // 2. Queue reliable control frames (mouse/keyboard) before weak-net path switch.
    for seq in 1..=4u64 {
        let send = stream_send(
            &link,
            &StreamSendParams {
                stream_id: "strm-mgo-desk-1".into(),
                lane: "control_tunnel".into(),
                seq,
                payload_b64: encode_standard_base64(format!("ctrl-{seq}").as_bytes()),
                max_age_ms: Some(10_000),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(send.code, ResponseCode::Ok, "{send:?}");
    }

    // 3. Weak network (180ms, 45ms jitter, 8% loss): fast AIMD cut + FEC + seamless switch.
    let weak_fb = stream_feedback(
        &link,
        &StreamFeedbackParams {
            stream_id: "strm-mgo-desk-1".into(),
            rtt_ms: 180,
            jitter_ms: Some(45),
            loss_rate_bps: 800,
            acked_bytes: Some(300_000),
            window_ms: Some(1_000),
            probed_path: None,
            lan_available: Some(false),
            p2p_available: Some(false),
        },
    )
    .await;
    assert_eq!(weak_fb.code, ResponseCode::Ok, "{weak_fb:?}");
    assert_eq!(weak_fb.facts["active_path"], json!("relay_fallback"));
    assert_eq!(weak_fb.facts["path_switches"], json!(2));
    assert_eq!(weak_fb.facts["abr"]["congestion_state"], json!("congested"));
    let weak_bitrate = weak_fb.facts["abr"]["recommended_bitrate_kbps"]
        .as_u64()
        .unwrap();
    assert!(weak_bitrate < lan_bitrate / 2 && weak_bitrate >= 300);
    assert!(weak_fb.facts["abr"]["fec_redundancy_bps"].as_u64().unwrap() >= 1_000);

    // 4. stream.status reflects new path & ABR, and 0 control_tunnel frames were lost.
    let st = stream_status(
        &link,
        &StreamStatusParams {
            stream_id: Some("strm-mgo-desk-1".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(st.code, ResponseCode::Ok);
    assert_eq!(st.facts["active_path"], json!("relay_fallback"));
    assert_eq!(
        st.facts["abr"]["recommended_bitrate_kbps"],
        json!(weak_bitrate)
    );

    let recv = stream_recv(
        &link,
        &StreamRecvParams {
            stream_id: "strm-mgo-desk-1".into(),
            lane: Some("control_tunnel".into()),
            limit: Some(16),
        },
    )
    .await;
    assert_eq!(recv.code, ResponseCode::Ok);
    let seqs: Vec<u64> = recv.facts["frames"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["seq"].as_u64().unwrap())
        .collect();
    assert_eq!(seqs, vec![1, 2, 3, 4]);

    // 5. Network recovery (25ms, 0% loss, 2.5MB/s): smooth bitrate climb + p2p_punch.
    let mut prev_br = weak_bitrate;
    let mut last_path = String::new();
    for _ in 0..3 {
        let rec = stream_feedback(
            &link,
            &StreamFeedbackParams {
                stream_id: "strm-mgo-desk-1".into(),
                rtt_ms: 25,
                jitter_ms: Some(4),
                loss_rate_bps: 0,
                acked_bytes: Some(2_500_000),
                window_ms: Some(1_000),
                probed_path: Some("p2p_punch".into()),
                lan_available: Some(false),
                p2p_available: Some(true),
            },
        )
        .await;
        assert_eq!(rec.code, ResponseCode::Ok);
        let br = rec.facts["abr"]["recommended_bitrate_kbps"]
            .as_u64()
            .unwrap();
        assert!(br > prev_br, "recovery climb expected: {prev_br} -> {br}");
        prev_br = br;
        last_path = rec.facts["active_path"].as_str().unwrap().to_string();
    }
    assert_eq!(last_path, "p2p_punch");

    h.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave71_sen_tunnel_reuse_multihop_and_object_stream_transfer_e2e() {
    assert_eq!(
        QosClass::parse("database_long_lived"),
        Some(QosClass::DatabaseLongLived)
    );
    assert_eq!(
        QosClass::parse("DatabaseLongLived"),
        Some(QosClass::DatabaseLongLived)
    );
    assert_eq!(
        QosClass::parse("object_stream"),
        Some(QosClass::ObjectStream)
    );
    assert_eq!(
        QosClass::parse("ObjectStream"),
        Some(QosClass::ObjectStream)
    );
    assert_eq!(
        QosClass::parse("interactive"),
        Some(QosClass::ControlTunnel)
    );

    let (echo_addr, echo_task) = spawn_real_echo_server().await;
    let (h, _client, link, dir) = spawn_daemon("sen-tunnel").await;
    h.runtime.tunnels.set_allow_loopback_for_test(true);

    let db_req = TunnelOpenParams {
        target_host: "127.0.0.1".into(),
        target_port: echo_addr.port(),
        via: Some("direct".into()),
        ttl_secs: Some(300),
        owner_app: Some("sen".into()),
        qos_class: Some("database_long_lived".into()),
        keepalive_secs: Some(30),
        max_idle_secs: None,
        reuse_key: Some("sen-pg-prod".into()),
        via_hops: Vec::new(),
    };
    let first = open_tunnel_with(&link, &db_req).await;
    assert_eq!(first.code, ResponseCode::Ok, "{first:?}");
    assert_eq!(first.facts["qos_class"], json!("database_long_lived"));
    assert_eq!(first.facts["keepalive_secs"], json!(30));
    assert_eq!(first.facts["max_idle_secs"], json!(3600));
    assert_eq!(first.facts["reused"], json!(false));

    let second = open_tunnel_with(&link, &db_req).await;
    assert_eq!(second.code, ResponseCode::Ok, "{second:?}");
    assert_eq!(second.facts["reused"], json!(true));
    assert_eq!(second.facts["tunnel_id"], first.facts["tunnel_id"]);

    let mut tcp = TcpStream::connect(second.facts["listen_addr"].as_str().unwrap())
        .await
        .unwrap();
    tcp.write_all(b"sen-db-ping").await.unwrap();
    let mut got = [0u8; 11];
    tcp.read_exact(&mut got).await.unwrap();
    assert_eq!(&got, b"sen-db-ping");
    drop(tcp);

    let mut conflict_req = db_req.clone();
    conflict_req.target_port = echo_addr.port().saturating_add(1).max(1);
    assert_eq!(
        open_tunnel_with(&link, &conflict_req).await.code,
        ResponseCode::Conflict
    );

    let b1_fqdn = add_circle_peer(&h, "personal", "peer-b1", "bastion1", true).await;
    let b2_fqdn = add_circle_peer(&h, "personal", "peer-b2", "bastion2", true).await;
    let off_fqdn = add_circle_peer(&h, "personal", "peer-offline", "off", false).await;
    let work_fqdn = add_circle_peer(&h, "work", "peer-work", "jump", true).await;

    let hop1 = format!("{b1_fqdn}:22");
    let hop2 = format!("{b2_fqdn}:22");
    let hop_open = open_tunnel_with(
        &link,
        &TunnelOpenParams {
            target_host: "198.51.100.50".into(),
            target_port: 5432,
            via: Some("circle:personal".into()),
            ttl_secs: Some(300),
            owner_app: Some("sen".into()),
            qos_class: Some("database_long_lived".into()),
            via_hops: vec![hop1.clone(), hop2.clone()],
            ..Default::default()
        },
    )
    .await;
    assert_eq!(hop_open.code, ResponseCode::Ok, "{hop_open:?}");
    assert_eq!(hop_open.facts["via_hops"], json!([hop1, hop2]));
    assert_eq!(list_tunnels(&link).await.facts["count"], json!(2));

    assert_invalid_multihop_matrix(&link, &work_fqdn, &off_fqdn).await;

    let obj_offer = transfer_offer(
        &link,
        &TransferOfferParams {
            peer_id: "peer-b1".into(),
            file_name: Some("snapshot.tar.zst".into()),
            total_bytes: Some(1_048_576),
            file_sha256: Some(sha256_hex(b"snapshot-meta")),
            qos_class: Some("object_stream".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(obj_offer.code, ResponseCode::Ok, "{obj_offer:?}");
    assert_eq!(obj_offer.facts["qos_class"], json!("object_stream"));
    assert_eq!(
        obj_offer.facts["max_inflight_chunks"],
        json!(OBJECT_STREAM_MAX_INFLIGHT_CHUNKS)
    );
    let tid = obj_offer.facts["transfer_id"].as_str().unwrap();
    let st = transfer_status(&link, Some(tid)).await;
    assert_eq!(st.code, ResponseCode::Ok);
    assert_eq!(st.facts["qos_class"], json!("object_stream"));
    assert_eq!(st.facts["max_inflight_chunks"], json!(16));

    let bulk_offer = transfer_offer(
        &link,
        &TransferOfferParams {
            peer_id: "peer-b1".into(),
            file_name: Some("notes.bin".into()),
            total_bytes: Some(4096),
            file_sha256: Some(sha256_hex(b"notes-meta")),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(bulk_offer.code, ResponseCode::Ok, "{bulk_offer:?}");
    assert_eq!(bulk_offer.facts["qos_class"], json!("bulk"));
    assert_eq!(bulk_offer.facts["max_inflight_chunks"], json!(8));

    let _ = close_tunnel(&link, first.facts["tunnel_id"].as_str().unwrap()).await;
    let _ = close_tunnel(&link, hop_open.facts["tunnel_id"].as_str().unwrap()).await;
    echo_task.abort();
    h.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave71_negative_security_controls_rejected_fail_closed() {
    run_negative_security_matrix().await;
}
