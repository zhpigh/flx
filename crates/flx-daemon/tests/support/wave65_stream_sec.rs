//! Security negative-control E2E suite for Wave 65 `sovereign.stream.v1`:
//! missing/forged/tampered `circle_mac`, spoofed `sender_peer_id` (including `local_peer_id`),
//! cross-circle isolation, `untrusted_external` rejection, `deny_unknown`, redacted `Debug` &
//! audit ledger, bounded `stream.status` pagination, `brain.device.revoke` primary+wearable
//! cascade, and `mesh.forget` stream revocation.

use std::fs;

use flx_core::{Actor, BrainDeviceKind};
use flx_daemon::link_core::{
    StreamOpenParams, StreamRecvParams, StreamSendParams, StreamStatusParams, stream_open,
    stream_recv, stream_send, stream_status,
};
use flx_daemon::{OpaqueStreamPayload, StreamFrameMacFields, StreamLane, encode_standard_base64};
use flx_i18n::ResponseCode;
use flx_mesh::PeerIdentity;
use serde_json::json;

use super::support::{add_peer, now_ms, sign_frame_hex, spawn_daemon};

pub async fn run_security_and_revocation_suite() {
    let (h, client, link, dir) = spawn_daemon("sec").await;
    let owner = Actor::Human("owner".into());
    let local_peer = h.runtime.mesh.read().await.identity().node_id().to_string();
    add_peer(&h, "personal", "phone-primary", "Phone").await;
    add_peer(&h, "personal", "watch-wearable", "Watch").await;

    // Pair a real trusted mesh peer via pair.create -> pair.request -> pair.approve
    // to verify `mesh.forget` also closes streams & clears buffers.
    let forget_id = PeerIdentity::from_seed(&[65u8; 32]).unwrap();
    let forget_peer = forget_id.node_id().to_string();
    let pair_info = client.call("pair.create", json!({ "ttl_secs": 300 })).await;
    let short_code = pair_info.facts["short_code"].as_str().unwrap().to_string();
    let pair_req = client
        .call(
            "pair.request",
            json!({
                "code": short_code,
                "peer_pubkey_hex": forget_id.pubkey_hex(),
                "device_name": "Tablet"
            }),
        )
        .await;
    assert_eq!(pair_req.code, ResponseCode::Ok, "{pair_req:?}");
    let req_id = pair_req.facts["request"]["request_id"]
        .as_str()
        .unwrap()
        .to_string();
    let pair_app = client
        .call(
            "pair.approve",
            json!({ "request_id": req_id, "is_own_device": true, "actor_kind": "human" }),
        )
        .await;
    assert_eq!(pair_app.code, ResponseCode::Ok, "{pair_app:?}");
    add_peer(&h, "personal", &forget_peer, "Tablet").await;
    {
        let mut c = h.runtime.wave31.circles.write().await;
        c.create_circle("work", "Work", &owner).unwrap();
        c.add_peer("work", "peer-work-only", "WorkMac", &owner)
            .unwrap();
    }
    {
        let mut g = h.runtime.brain.inner.write().await;
        g.sync
            .register_device("phone-primary", BrainDeviceKind::Primary, None, &owner)
            .unwrap();
        g.sync
            .register_device(
                "watch-wearable",
                BrainDeviceKind::Wearable,
                Some("phone-primary"),
                &owner,
            )
            .unwrap();
    }

    // 1. Cross-circle isolation: work peer cannot open stream in personal circle.
    let xcircle = stream_open(
        &link,
        &StreamOpenParams {
            peer_id: "peer-work-only".into(),
            circle_id: Some("personal".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(xcircle.code, ResponseCode::Unauthorized);

    // 2. untrusted_external rejected across RPCs & deny_unknown rejected.
    let untrusted = client
        .call(
            "stream.open",
            json!({ "peer_id": "phone-primary", "trust": "untrusted_external" }),
        )
        .await;
    assert_eq!(untrusted.code, ResponseCode::Unauthorized);
    let untrusted_st = client
        .call("stream.status", json!({ "trust": "untrusted_external" }))
        .await;
    assert_eq!(untrusted_st.code, ResponseCode::Unauthorized);
    let unknown = client
        .call(
            "stream.open",
            json!({ "peer_id": "phone-primary", "evil_field": 1 }),
        )
        .await;
    assert_eq!(unknown.code, ResponseCode::InvalidArgument);

    // Open streams for primary, cascaded wearable, and mesh.forget peer.
    for (sid, peer) in [
        ("strm-phone-1", "phone-primary"),
        ("strm-watch-1", "watch-wearable"),
        ("strm-forget-1", forget_peer.as_str()),
    ] {
        let o = stream_open(
            &link,
            &StreamOpenParams {
                peer_id: peer.into(),
                stream_id: Some(sid.into()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(o.code, ResponseCode::Ok, "{o:?}");
    }

    let secret_payload = b"SUPER-SECRET-OPAQUE-BYTES-W65";
    let payload_b64 = encode_standard_base64(secret_payload);
    let op = OpaqueStreamPayload::from_raw_bytes(secret_payload).unwrap();
    assert!(!format!("{op:?}").contains(&payload_b64));

    let exp = now_ms() + 30_000;
    // 3. Missing circle_mac on inbound -> UNAUTHORIZED.
    let no_mac = stream_send(
        &link,
        &StreamSendParams {
            stream_id: "strm-phone-1".into(),
            lane: "signaling".into(),
            seq: 1,
            payload_b64: payload_b64.clone(),
            sender_peer_id: Some("phone-primary".into()),
            expires_at_ms: Some(exp),
            direction: Some("inbound".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(no_mac.code, ResponseCode::Unauthorized);

    // 4. Cross-circle MAC rejected.
    let wrong_circle_mac = sign_frame_hex(
        &h,
        &StreamFrameMacFields {
            circle_id: "work",
            stream_id: "strm-phone-1",
            sender_peer_id: "phone-primary",
            lane: StreamLane::Signaling,
            seq: 1,
            expires_at_ms: exp,
            payload_b64: &payload_b64,
        },
    )
    .await;
    let bad_mac = stream_send(
        &link,
        &StreamSendParams {
            stream_id: "strm-phone-1".into(),
            lane: "signaling".into(),
            seq: 1,
            payload_b64: payload_b64.clone(),
            circle_mac: Some(wrong_circle_mac),
            sender_peer_id: Some("phone-primary".into()),
            expires_at_ms: Some(exp),
            direction: Some("inbound".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(bad_mac.code, ResponseCode::Unauthorized);

    // 5. Spoofed sender_peer_id == local_peer on inbound -> UNAUTHORIZED.
    let spoof_mac = sign_frame_hex(
        &h,
        &StreamFrameMacFields {
            circle_id: "personal",
            stream_id: "strm-phone-1",
            sender_peer_id: &local_peer,
            lane: StreamLane::Signaling,
            seq: 1,
            expires_at_ms: exp,
            payload_b64: &payload_b64,
        },
    )
    .await;
    let spoof_in = stream_send(
        &link,
        &StreamSendParams {
            stream_id: "strm-phone-1".into(),
            lane: "signaling".into(),
            seq: 1,
            payload_b64: payload_b64.clone(),
            circle_mac: Some(spoof_mac),
            sender_peer_id: Some(local_peer.clone()),
            expires_at_ms: Some(exp),
            direction: Some("inbound".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(spoof_in.code, ResponseCode::Unauthorized);

    // 6. Tampered lane fails MAC; valid inbound MAC succeeds.
    let valid_mac = sign_frame_hex(
        &h,
        &StreamFrameMacFields {
            circle_id: "personal",
            stream_id: "strm-phone-1",
            sender_peer_id: "phone-primary",
            lane: StreamLane::Signaling,
            seq: 1,
            expires_at_ms: exp,
            payload_b64: &payload_b64,
        },
    )
    .await;
    let tampered_lane = stream_send(
        &link,
        &StreamSendParams {
            stream_id: "strm-phone-1".into(),
            lane: "realtime_av".into(),
            seq: 1,
            payload_b64: payload_b64.clone(),
            circle_mac: Some(valid_mac.clone()),
            sender_peer_id: Some("phone-primary".into()),
            expires_at_ms: Some(exp),
            direction: Some("inbound".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(tampered_lane.code, ResponseCode::Unauthorized);

    let ok_in = stream_send(
        &link,
        &StreamSendParams {
            stream_id: "strm-phone-1".into(),
            lane: "signaling".into(),
            seq: 1,
            payload_b64: payload_b64.clone(),
            circle_mac: Some(valid_mac),
            sender_peer_id: Some("phone-primary".into()),
            expires_at_ms: Some(exp),
            direction: Some("inbound".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(ok_in.code, ResponseCode::Ok, "{ok_in:?}");

    for sid in ["strm-watch-1", "strm-forget-1"] {
        assert_eq!(
            stream_send(
                &link,
                &StreamSendParams {
                    stream_id: sid.into(),
                    lane: "spatial_sensor".into(),
                    seq: 1,
                    payload_b64: payload_b64.clone(),
                    ..Default::default()
                },
            )
            .await
            .code,
            ResponseCode::Ok
        );
    }

    // Audit ledger must NEVER contain payload_b64.
    let audit = client.call("audit.list", json!({})).await;
    assert!(
        !serde_json::to_string(&audit)
            .unwrap()
            .contains(&payload_b64)
    );

    // Bounded stream.status pagination with limit=1 -> has_more=true.
    let gs = stream_status(
        &link,
        &StreamStatusParams {
            limit: Some(1),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(gs.code, ResponseCode::Ok);
    assert_eq!(gs.facts["active_streams"], json!(3));
    assert_eq!(gs.facts["count"], json!(1));
    assert_eq!(gs.facts["has_more"], json!(true));

    // 7. mesh.forget immediately closes strm-forget-1 and clears its buffer.
    let mf = client
        .call(
            "mesh.forget",
            json!({ "actor_kind": "human", "actor_id": "owner", "peer_id": forget_peer }),
        )
        .await;
    assert_eq!(mf.code, ResponseCode::Ok, "{mf:?}");
    let mf_st = stream_status(
        &link,
        &StreamStatusParams {
            stream_id: Some("strm-forget-1".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(mf_st.facts["state"], json!("revoked"));
    assert_eq!(mf_st.facts["lane_depths"]["spatial_sensor"], json!(0));

    // 8. brain.device.revoke cascades to both phone-primary AND watch-wearable streams.
    let rev = client
        .call(
            "brain.device.revoke",
            json!({
                "actor_kind": "human",
                "actor_id": "owner",
                "device_id": "phone-primary",
                "reason": "lost_device"
            }),
        )
        .await;
    assert_eq!(rev.code, ResponseCode::Ok, "{rev:?}");
    for sid in ["strm-phone-1", "strm-watch-1"] {
        let st = stream_status(
            &link,
            &StreamStatusParams {
                stream_id: Some(sid.into()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(st.facts["state"], json!("revoked"));
        assert_eq!(st.facts["lane_depths"]["signaling"], json!(0));
        assert_eq!(st.facts["lane_depths"]["spatial_sensor"], json!(0));
        let blocked_recv = stream_recv(
            &link,
            &StreamRecvParams {
                stream_id: sid.into(),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(blocked_recv.code, ResponseCode::Unauthorized);
    }
    for peer in ["phone-primary", "watch-wearable"] {
        let blocked_open = stream_open(
            &link,
            &StreamOpenParams {
                peer_id: peer.into(),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(blocked_open.code, ResponseCode::Unauthorized);
    }

    h.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
