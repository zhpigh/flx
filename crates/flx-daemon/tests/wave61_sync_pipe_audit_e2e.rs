//! Wave 61 zero-mock `sync_pipe` audit remediation regression tests:
//! - P1-1: Mandatory `circle_mac`, real `local_peer_id` E2E send->outbox->ingest verification,
//!   `wire_seq`/`expires_at_ms` MAC binding, and inbound `expires_at_ms` clamp.
//! - P2-1: `sync.recv` bounded `.take(limit + 1)` pagination accuracy.
//! - P2-2: `revoke_peer` purges revoked peer inbox envelopes & resets `replay_windows`.

#[path = "support/wave59_sync.rs"]
mod sync_support;

use flx_core::Actor;
use flx_daemon::link_core::{SyncRecvParams, SyncSendParams, sync_recv, sync_send};
use flx_daemon::{MAX_SYNC_TTL_SECS, RemoteSyncEnvelope, encode_standard_base64};
use flx_i18n::ResponseCode;
use serde_json::json;
use sync_support::{auth_mac, ingest, mk_env, now_ms, rpc_code, sign_env, spawn_daemon};

#[tokio::test]
async fn wave61_p1_1_sync_pipe_mandatory_mac_local_peer_e2e_and_expiry_clamp() {
    let (h, _client, link, dir) = spawn_daemon("w61-p1-1").await;
    let human = Actor::Human("owner".into());
    let local_peer_id = h.runtime.mesh.read().await.identity().node_id().to_string();
    assert_ne!(local_peer_id, "local");
    {
        let mut c = h.runtime.wave31.circles.write().await;
        c.add_peer("personal", "peer-remote", "laptop", &human)
            .unwrap();
        c.add_peer("personal", &local_peer_id, "self-node", &human)
            .unwrap();
    }
    let b64 = encode_standard_base64(b"wave61-mac-audit-payload");

    // 1. Missing or forged circle_mac fails closed (Unauthorized).
    assert_eq!(
        ingest(
            &h,
            mk_env("emo.people.v1", "peer-remote", "m-no-mac", 1, &b64),
        )
        .await,
        Err(ResponseCode::Unauthorized)
    );
    let mut forged = mk_env("emo.people.v1", "peer-remote", "m-forged", 1, &b64);
    forged.circle_mac = Some([0x5au8; 32]);
    assert_eq!(ingest(&h, forged).await, Err(ResponseCode::Unauthorized));

    // 2. Tampering wire_seq or expires_at_ms invalidates circle_mac.
    let mut base = mk_env("emo.people.v1", "peer-remote", "m-tamper", 1, &b64);
    base.wire_seq = Some(7);
    base = sign_env(&h, "personal", base).await;

    let mut bad_seq = base.clone();
    bad_seq.wire_seq = Some(8);
    let mut drop_seq = base.clone();
    drop_seq.wire_seq = None;
    let mut bad_exp = base.clone();
    bad_exp.expires_at_ms = bad_exp.expires_at_ms.map(|e| e + 1);
    for tampered in [bad_seq, drop_seq, bad_exp] {
        assert_eq!(ingest(&h, tampered).await, Err(ResponseCode::Unauthorized));
    }
    assert_eq!(ingest(&h, base).await, Ok(1));

    // 3. E2E send -> outbox -> ingest using real local_peer_id & outbox circle_mac verbatim.
    let send_r = sync_send(
        &link,
        &SyncSendParams {
            topic: "ori.clipboard.v1".into(),
            target_peer_id: Some("peer-remote".into()),
            msg_id: "m-local-e2e".into(),
            ciphertext_b64: b64.clone(),
            ttl_sec: Some(600),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(send_r.code, ResponseCode::Ok, "{send_r:?}");

    let pkts = h
        .runtime
        .sync_pipe
        .take_outbox_packets("personal", "ori.clipboard.v1")
        .await;
    assert_eq!(pkts.len(), 1);
    assert_eq!(pkts[0].sender_peer_id, local_peer_id);
    let wire_env = RemoteSyncEnvelope {
        topic: pkts[0].topic.clone(),
        circle_id: pkts[0].circle_id.clone(),
        sender_peer_id: pkts[0].sender_peer_id.clone(),
        msg_id: pkts[0].msg_id.clone(),
        epoch: pkts[0].epoch,
        ciphertext_b64: pkts[0].ciphertext.as_b64_str().to_string(),
        ttl_sec: Some(600),
        received_at_ms: Some(pkts[0].queued_at_ms),
        expires_at_ms: Some(pkts[0].expires_at_ms),
        wire_seq: Some(pkts[0].wire_seq),
        circle_mac: Some(pkts[0].circle_mac),
    };
    assert_eq!(ingest(&h, wire_env).await, Ok(1));

    // 4. Inbound expires_at_ms exceeding MAX_SYNC_TTL_SECS is clamped (anti-pinning).
    let before_ms = now_ms();
    let mut pinned = mk_env("emo.people.v1", "peer-remote", "m-pin-clamp", 1, &b64);
    pinned.expires_at_ms = Some(u64::MAX);
    pinned.circle_mac = Some(auth_mac(&h, "personal", &pinned).await);
    let view = {
        let circles = h.runtime.wave31.circles.read().await;
        h.runtime
            .sync_pipe
            .ingest_remote_envelope(&circles, pinned)
            .await
            .unwrap()
    };
    let after_ms = now_ms();
    let max_allowed = after_ms.saturating_add(MAX_SYNC_TTL_SECS.saturating_mul(1000));
    let min_expected = before_ms.saturating_add(MAX_SYNC_TTL_SECS.saturating_mul(1000));
    assert!(view.expires_at_ms >= min_expected && view.expires_at_ms <= max_allowed);

    h.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave61_p2_1_and_p2_2_recv_pagination_and_revoke_purges_inbox_and_replay_windows() {
    let (h, client, link, dir) = spawn_daemon("w61-p2").await;
    let human = Actor::Human("owner".into());
    {
        let mut c = h.runtime.wave31.circles.write().await;
        c.add_peer("personal", "peer-good", "good-dev", &human)
            .unwrap();
        c.add_peer("personal", "peer-evil", "evil-dev", &human)
            .unwrap();
    }
    let b64 = encode_standard_base64(b"wave61-p2-cipher");
    for (peer, count) in [("peer-good", 7u64), ("peer-evil", 3u64)] {
        for i in 1..=count {
            let mut e = mk_env("emo.people.v1", peer, &format!("{peer}-{i}"), 1, &b64);
            e.wire_seq = Some(i);
            assert!(ingest(&h, sign_env(&h, "personal", e).await).await.is_ok());
        }
    }

    let (mut cursor, mut seen, mut pages) = (0u64, 0usize, 0usize);
    loop {
        let p = sync_recv(
            &link,
            &SyncRecvParams {
                topic: "emo.people.v1".into(),
                cursor: Some(cursor),
                limit: Some(3),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(p.code, ResponseCode::Ok);
        pages += 1;
        seen += p.facts["count"].as_u64().unwrap() as usize;
        cursor = p.facts["next_cursor"].as_u64().unwrap();
        if !p.facts["has_more"].as_bool().unwrap() {
            break;
        }
    }
    assert_eq!((seen, pages), (10, 4));

    assert_eq!(h.runtime.sync_pipe.revoke_peer("peer-evil").await, 2);
    assert_eq!(
        rpc_code(&client, "sync.status", json!({ "topic": "emo.people.v1" })).await,
        ResponseCode::Ok
    );
    let after = sync_recv(
        &link,
        &SyncRecvParams {
            topic: "emo.people.v1".into(),
            limit: Some(32),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(after.facts["count"], 7);
    assert!(
        after.facts["envelopes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["sender_peer_id"] == "peer-good")
    );

    let mut fresh = mk_env("emo.people.v1", "peer-good", "good-ep2-seq1", 2, &b64);
    fresh.wire_seq = Some(1);
    assert!(
        ingest(&h, sign_env(&h, "personal", fresh).await)
            .await
            .is_ok()
    );

    h.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir);
}
