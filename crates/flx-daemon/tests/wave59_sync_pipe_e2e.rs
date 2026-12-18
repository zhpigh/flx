//! Wave 59 zero-mock real UDS daemon E2E tests for `sovereign.sync.v1` P2P opaque sync pipe:
//! 1. Dual-topic isolation (`emo.people.v1` vs `ori.clipboard.v1`), arbitrary non-UTF-8 binary
//!    fidelity, `send -> ingest -> recv -> ack` idempotency, `msg_id` dedup, and `Debug`/audit redaction.
//! 2. Size limits (`512 KiB` exact vs `512 KiB + 1`), base64/slug/`deny_unknown`, `untrusted_external`,
//!    and cross-circle hard isolation + wrong-circle MAC rejection.
//! 3. `peer.online`/`require_online`, revocation + stale epoch rejection, `MAX_PENDING_PER_TOPIC = 512`,
//!    and real 1s TTL reclamation.

#[path = "support/wave59_sync.rs"]
mod support;

use std::time::Duration;

use flx_core::Actor;
use flx_daemon::link_core::{
    MAX_PENDING_PER_TOPIC, MAX_SYNC_PAYLOAD_BYTES, SyncAckParams, SyncRecvParams, SyncSendParams,
    sync_ack, sync_recv, sync_send, sync_status,
};
use flx_daemon::{OpaqueCiphertext, decode_strict_base64, encode_standard_base64};
use flx_i18n::ResponseCode;
use serde_json::json;
use support::{auth_mac, ingest, mk_env, now_ms, rpc_code, sign_env, spawn_daemon};

#[tokio::test]
async fn wave59_dual_topic_binary_fidelity_idempotent_send_recv_ack_and_debug_redaction() {
    let (h, client, link, dir) = spawn_daemon("flow").await;
    let human = Actor::Human("owner".into());
    {
        let mut c = h.runtime.wave31.circles.write().await;
        c.add_peer("personal", "peer-mac", "macbook", &human)
            .unwrap();
        c.add_peer("personal", "peer-ios", "iphone", &human)
            .unwrap();
    }

    // Arbitrary non-UTF-8 binary ciphertexts (all 256 byte values, NULs, invalid UTF-8).
    let raw_emo: Vec<u8> = (0..1024usize).map(|i| (i & 0xff) as u8).collect();
    let raw_ori: Vec<u8> = vec![0xff, 0xfe, 0x00, 0x80, 0xc0, 0xaf, 0x01, 0x7f, 0xde, 0xad];
    let (emo_b64, ori_b64) = (
        encode_standard_base64(&raw_emo),
        encode_standard_base64(&raw_ori),
    );

    // 1. Broadcast send on emo.people.v1 + idempotent duplicate retry.
    let send_req = SyncSendParams {
        topic: "emo.people.v1".into(),
        circle_id: Some("personal".into()),
        target_peer_id: Some("*".into()),
        msg_id: "emo-msg-1".into(),
        ciphertext_b64: emo_b64.clone(),
        ttl_sec: Some(600),
        require_online: Some(true),
    };
    assert!(!format!("{send_req:?}").contains(&emo_b64[..16]));
    let r1 = sync_send(&link, &send_req).await;
    assert_eq!(r1.code, ResponseCode::Ok, "{r1:?}");
    assert_eq!(r1.facts["epoch"], 1);
    assert_eq!(r1.facts["deduplicated"], false);
    assert_eq!(r1.facts["queued_peers"].as_array().unwrap().len(), 2);

    let r1_dup = sync_send(&link, &send_req).await;
    assert_eq!(r1_dup.code, ResponseCode::Ok);
    assert_eq!(r1_dup.facts["deduplicated"], true);
    assert_eq!(r1_dup.facts["expires_at_ms"], r1.facts["expires_at_ms"]);

    // 2. Unicast send on ori.clipboard.v1 & loopback outbox -> CircleManager MAC -> ingest.
    let ori_req = SyncSendParams {
        topic: "ori.clipboard.v1".into(),
        target_peer_id: Some("peer-ios".into()),
        msg_id: "ori-clip-1".into(),
        ciphertext_b64: ori_b64.clone(),
        ttl_sec: Some(600),
        ..Default::default()
    };
    let r2 = sync_send(&link, &ori_req).await;
    assert_eq!(
        (r2.code, &r2.facts["queued_peers"]),
        (ResponseCode::Ok, &json!(["peer-ios"]))
    );

    let pipe = &h.runtime.sync_pipe;
    let emo_out = pipe.take_outbox_packets("personal", "emo.people.v1").await;
    let ori_out = pipe
        .take_outbox_packets("personal", "ori.clipboard.v1")
        .await;
    assert_eq!((emo_out.len(), ori_out.len()), (1, 1));
    assert!(!format!("{emo_out:?}").contains(&emo_b64[..16]));

    for (pkt, sender) in [(&emo_out[0], "peer-mac"), (&ori_out[0], "peer-ios")] {
        let mut env = mk_env(
            &pkt.topic,
            sender,
            &pkt.msg_id,
            pkt.epoch,
            pkt.ciphertext.as_b64_str(),
        );
        env.wire_seq = Some(pkt.wire_seq);
        env.circle_mac = Some(auth_mac(&h, "personal", &env).await);
        assert!(!format!("{env:?}").contains(&emo_b64[..16]));
        assert_eq!(ingest(&h, env.clone()).await, Ok(1));
        assert_eq!(ingest(&h, env).await, Err(ResponseCode::Conflict));
    }

    // 3. Topic isolation & byte-for-byte non-UTF-8 fidelity.
    let emo_r = sync_recv(
        &link,
        &SyncRecvParams {
            topic: "emo.people.v1".into(),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        (
            emo_r.code,
            emo_r.facts["count"].as_u64(),
            emo_r.facts["next_cursor"].as_u64(),
            emo_r.facts["has_more"].as_bool()
        ),
        (ResponseCode::Ok, Some(1), Some(1), Some(false))
    );
    let got_emo = emo_r.facts["envelopes"][0]["ciphertext_b64"]
        .as_str()
        .unwrap();
    assert_eq!(decode_strict_base64(got_emo).unwrap(), raw_emo);

    let ori_r = sync_recv(
        &link,
        &SyncRecvParams {
            topic: "ori.clipboard.v1".into(),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(ori_r.facts["count"], 1);
    let got_ori = ori_r.facts["envelopes"][0]["ciphertext_b64"]
        .as_str()
        .unwrap();
    assert_eq!(decode_strict_base64(got_ori).unwrap(), raw_ori);

    // 4. Idempotent ack frees inbox while preserving post-ack msg_id replay protection.
    let ack_req = SyncAckParams {
        topic: "emo.people.v1".into(),
        up_to_seq: Some(1),
        ..Default::default()
    };
    let a1 = sync_ack(&link, &ack_req).await;
    assert_eq!(
        (
            a1.code,
            a1.facts["acked_count"].as_u64(),
            a1.facts["remaining_inbox"].as_u64()
        ),
        (ResponseCode::Ok, Some(1), Some(0))
    );
    assert_eq!(sync_ack(&link, &ack_req).await.facts["acked_count"], 0);
    let mut post_ack = mk_env("emo.people.v1", "peer-mac", "emo-msg-1", 1, &emo_b64);
    post_ack.wire_seq = Some(2);
    post_ack.circle_mac = Some(auth_mac(&h, "personal", &post_ack).await);
    assert_eq!(ingest(&h, post_ack).await, Err(ResponseCode::Conflict));

    // 5. Debug & audit ledger must contain ZERO ciphertext substrings.
    let audit_s = client.call("audit.list", json!({})).await.facts.to_string();
    let op_dbg = format!("{:?}", OpaqueCiphertext::new_verified(&emo_b64).unwrap());
    for hay in [format!("{pipe:?}"), op_dbg, audit_s] {
        assert!(!hay.contains(&emo_b64[..16]));
        assert!(!hay.contains(&ori_b64));
    }

    let st = sync_status(&link, Some("emo.people.v1")).await;
    assert_eq!(
        (
            st.code,
            st.facts["sync_epoch"].as_u64(),
            st.facts["active_peers"].as_u64()
        ),
        (ResponseCode::Ok, Some(1), Some(2))
    );
    assert!(st.facts["topics"][0]["dedup_count"].as_u64().unwrap() >= 2);
    h.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave59_size_limits_validation_taint_and_circle_isolation() {
    let (h, client, _link, dir) = spawn_daemon("guards").await;
    let human = Actor::Human("owner".into());
    {
        let mut c = h.runtime.wave31.circles.write().await;
        c.create_circle("work", "Work", &human).unwrap();
        c.add_peer("personal", "peer-home", "home-mac", &human)
            .unwrap();
        c.add_peer("work", "peer-corp", "corp-mac", &human).unwrap();
    }

    let ok_b64 = encode_standard_base64(b"opaque-cipher-ok");
    let exact_512k = encode_standard_base64(&vec![0xab; MAX_SYNC_PAYLOAD_BYTES]);
    let over_512k = encode_standard_base64(&vec![0xab; MAX_SYNC_PAYLOAD_BYTES + 1]);

    let r_exact = client
        .call(
            "sync.send",
            json!({ "topic": "ori.vault.v1", "msg_id": "max-512k", "ciphertext_b64": exact_512k }),
        )
        .await;
    assert_eq!(
        (r_exact.code, r_exact.facts["ciphertext_bytes"].as_u64()),
        (ResponseCode::Ok, Some(MAX_SYNC_PAYLOAD_BYTES as u64))
    );

    for bad in [
        json!({ "topic": "ori.vault.v1", "msg_id": "over", "ciphertext_b64": over_512k }),
        json!({ "topic": "ori.vault.v1", "msg_id": "bad", "ciphertext_b64": "not!base64!!" }),
        json!({ "topic": "ori.vault.v1", "msg_id": "empty", "ciphertext_b64": "" }),
        json!({ "topic": "BAD_UPPER", "msg_id": "m1", "ciphertext_b64": ok_b64 }),
        json!({ "topic": "a..b", "msg_id": "m1", "ciphertext_b64": ok_b64 }),
        json!({ "topic": "emo.people.v1", "msg_id": "m1", "ciphertext_b64": ok_b64, "ttl_sec": 0 }),
        json!({ "topic": "emo.people.v1", "msg_id": "m1", "ciphertext_b64": ok_b64, "ttl_sec": 86401 }),
        json!({ "topic": "emo.people.v1", "msg_id": "m1", "ciphertext_b64": ok_b64, "extra": 1 }),
    ] {
        assert_eq!(
            rpc_code(&client, "sync.send", bad).await,
            ResponseCode::InvalidArgument
        );
    }

    for (m, p) in [
        (
            "sync.send",
            json!({ "topic": "emo.people.v1", "msg_id": "t1", "ciphertext_b64": ok_b64, "trust": "untrusted_external" }),
        ),
        (
            "sync.recv",
            json!({ "topic": "emo.people.v1", "trust": "untrusted_external" }),
        ),
        (
            "sync.ack",
            json!({ "topic": "emo.people.v1", "up_to_seq": 1, "trust": "untrusted_external" }),
        ),
        ("sync.status", json!({ "trust": "untrusted_external" })),
    ] {
        assert_eq!(rpc_code(&client, m, p).await, ResponseCode::Unauthorized);
    }

    let cross_send = json!({
        "topic": "emo.people.v1", "circle_id": "personal", "target_peer_id": "peer-corp",
        "msg_id": "cross-1", "ciphertext_b64": ok_b64
    });
    assert_eq!(
        rpc_code(&client, "sync.send", cross_send).await,
        ResponseCode::Unauthorized
    );
    assert_eq!(
        ingest(
            &h,
            mk_env("emo.people.v1", "peer-corp", "cross-in", 1, &ok_b64)
        )
        .await,
        Err(ResponseCode::Unauthorized)
    );

    let mut wrong_mac = mk_env("emo.people.v1", "peer-home", "bad-mac", 1, &ok_b64);
    wrong_mac.circle_mac = Some(auth_mac(&h, "work", &wrong_mac).await);
    assert_eq!(ingest(&h, wrong_mac).await, Err(ResponseCode::Unauthorized));
    h.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave59_revocation_stale_epoch_offline_queue_cap_and_ttl_expiry() {
    let (h, client, _link, dir) = spawn_daemon("lifecycle").await;
    let human = Actor::Human("owner".into());
    {
        let mut c = h.runtime.wave31.circles.write().await;
        c.add_peer("personal", "peer-a", "dev-a", &human).unwrap();
        c.add_peer("personal", "peer-b", "dev-b", &human).unwrap();
        c.disconnect_peer("personal", "peer-b", &human).unwrap();
    }
    let b64 = encode_standard_base64(b"cipher-lifecycle");

    // 1. Offline peer: require_online=true -> Conflict; require_online=false -> queued.
    let off_req = json!({ "topic": "ori.lexicon.v1", "target_peer_id": "peer-b", "msg_id": "off-1", "ciphertext_b64": b64, "require_online": true });
    assert_eq!(
        rpc_code(&client, "sync.send", off_req).await,
        ResponseCode::Conflict
    );
    let off_ok = json!({ "topic": "ori.lexicon.v1", "target_peer_id": "peer-b", "msg_id": "off-2", "ciphertext_b64": b64 });
    assert_eq!(
        rpc_code(&client, "sync.send", off_ok).await,
        ResponseCode::Ok
    );

    // 2. Revoke peer-b -> epoch=2 -> revoked peer & stale epoch=1 hard-rejected.
    assert_eq!(h.runtime.sync_pipe.revoke_peer("peer-b").await, 2);
    let rev_send = json!({ "topic": "ori.lexicon.v1", "target_peer_id": "peer-b", "msg_id": "rev-1", "ciphertext_b64": b64 });
    assert_eq!(
        rpc_code(&client, "sync.send", rev_send).await,
        ResponseCode::Unauthorized
    );
    assert_eq!(
        ingest(
            &h,
            sign_env(
                &h,
                "personal",
                mk_env("ori.lexicon.v1", "peer-b", "rev-in", 2, &b64),
            )
            .await,
        )
        .await,
        Err(ResponseCode::Unauthorized)
    );
    assert_eq!(
        ingest(
            &h,
            sign_env(
                &h,
                "personal",
                mk_env("ori.lexicon.v1", "peer-a", "stale-1", 1, &b64),
            )
            .await,
        )
        .await,
        Err(ResponseCode::Unauthorized)
    );

    // 3. Real 1s TTL expiration reclamation.
    let mut short = mk_env("ori.lexicon.v1", "peer-a", "short-ttl", 2, &b64);
    short.ttl_sec = Some(1);
    short.expires_at_ms = Some(now_ms().saturating_add(1000));
    short = sign_env(&h, "personal", short).await;
    assert_eq!(ingest(&h, short).await, Ok(1));
    tokio::time::sleep(Duration::from_millis(1150)).await;
    let after = client
        .call("sync.recv", json!({ "topic": "ori.lexicon.v1" }))
        .await;
    assert_eq!(
        (after.code, after.facts["count"].as_u64()),
        (ResponseCode::Ok, Some(0))
    );

    // 4. MAX_PENDING_PER_TOPIC (512) cap & ack recovery.
    for i in 0..MAX_PENDING_PER_TOPIC {
        let e = sign_env(
            &h,
            "personal",
            mk_env("emo.people.v1", "peer-a", &format!("cap-{i}"), 2, &b64),
        )
        .await;
        assert!(ingest(&h, e).await.is_ok());
    }
    let ov = sign_env(
        &h,
        "personal",
        mk_env("emo.people.v1", "peer-a", "cap-ov", 2, &b64),
    )
    .await;
    assert_eq!(ingest(&h, ov).await, Err(ResponseCode::Conflict));

    let ack = client
        .call(
            "sync.ack",
            json!({ "topic": "emo.people.v1", "msg_ids": ["cap-0"] }),
        )
        .await;
    assert_eq!(
        (
            ack.code,
            ack.facts["acked_count"].as_u64(),
            ack.facts["remaining_inbox"].as_u64()
        ),
        (
            ResponseCode::Ok,
            Some(1),
            Some((MAX_PENDING_PER_TOPIC - 1) as u64)
        )
    );
    h.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
