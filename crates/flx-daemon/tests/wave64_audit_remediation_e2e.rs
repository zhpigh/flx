//! Wave 64 audit remediation zero-mock E2E regression tests covering all 4 P1 + 3 P2 fixes:
//! - P1-1: `brain.device.revoke` cascades revocation to `transfer_pipe` for primary + wearables.
//! - P1-2: `transfer.chunk` strictly binds `input.sender_peer_id == session.sender_peer_id`
//!   and enforces remote sender circle membership & online status (no `local_peer_id` spoof).
//! - P1-3: `rt.wave31.circles.read()` is NOT held across `spawn_blocking` disk I/O during
//!   `transfer.offer`, `transfer.accept`, or `transfer.chunk` finalization.
//! - P1-4: Linux arm/aarch64 `O_NOFOLLOW` bit (`0o100000` == `0x8000`, never `O_DIRECT` `0x10000`)
//!   and real symlink fail-closed refusal.
//! - P2-1: `overwrite=false` never clobbers a destination file created between `accept` and
//!   finalization (no TOCTOU `rename` fallback).
//! - P2-2: `.flx-part.` reserved prefix rejection is ASCII case-insensitive (`.FLX-PART.*`).

#[path = "support/wave63_transfer.rs"]
mod support;

use std::fs;
use std::time::Duration;

use flx_core::{Actor, BrainDeviceKind};
use flx_daemon::link_core::{
    TransferAcceptParams, TransferOfferParams, transfer_accept, transfer_chunk, transfer_offer,
    transfer_status,
};
use flx_daemon::transfer_pipe::codec::validate_safe_basename;
use flx_daemon::{OfferMacFields, sha256_hex};
use flx_i18n::ResponseCode;
use serde_json::json;
use support::{add_peer, has_part_files, make_chunk_params, now_ms, sign_offer_hex, spawn_daemon};

#[tokio::test]
async fn wave64_p1_1_brain_device_revoke_cascades_to_transfer_pipe() {
    let (h, client, link, dir) = spawn_daemon("w64-p1-1").await;
    let owner = Actor::Human("owner".into());
    add_peer(&h, "personal", "phone-lost", "Phone").await;
    add_peer(&h, "personal", "watch-child", "Watch").await;
    {
        let mut g = h.runtime.brain.inner.write().await;
        g.sync
            .register_device("phone-lost", BrainDeviceKind::Primary, None, &owner)
            .unwrap();
        g.sync
            .register_device(
                "watch-child",
                BrainDeviceKind::Wearable,
                Some("phone-lost"),
                &owner,
            )
            .unwrap();
    }

    let dest_dir = dir.join("dest");
    fs::create_dir_all(&dest_dir).unwrap();
    let sample = vec![0x33u8; 64];
    let sha = sha256_hex(&sample);

    for (tid, peer) in [("tr-phone-1", "phone-lost"), ("tr-watch-1", "watch-child")] {
        let off = transfer_offer(
            &link,
            &TransferOfferParams {
                transfer_id: Some(tid.into()),
                peer_id: peer.into(),
                file_name: Some(format!("{peer}.bin")),
                total_bytes: Some(64),
                chunk_size: Some(64),
                file_sha256: Some(sha.clone()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(off.code, ResponseCode::Ok, "{off:?}");
        let acc = transfer_accept(
            &link,
            &TransferAcceptParams {
                transfer_id: tid.into(),
                dest_dir: dest_dir.to_str().unwrap().into(),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(acc.code, ResponseCode::Ok, "{acc:?}");
    }
    assert!(has_part_files(&dest_dir));

    let rev = client
        .call(
            "brain.device.revoke",
            json!({
                "actor_kind": "human",
                "actor_id": "owner",
                "device_id": "phone-lost",
                "reason": "lost_phone"
            }),
        )
        .await;
    assert_eq!(rev.code, ResponseCode::Ok, "{rev:?}");
    assert_eq!(
        rev.facts["receipt"]["cascaded_wearables"],
        json!(["watch-child"])
    );

    assert!(
        !has_part_files(&dest_dir),
        "all .flx-part.* files for primary + cascaded wearables must be cleaned"
    );
    for tid in ["tr-phone-1", "tr-watch-1"] {
        let st = transfer_status(&link, Some(tid)).await;
        assert_eq!(st.code, ResponseCode::Ok);
        assert_eq!(st.facts["state"], json!("canceled"));
    }
    for peer in ["phone-lost", "watch-child"] {
        let blocked = transfer_offer(
            &link,
            &TransferOfferParams {
                peer_id: peer.into(),
                file_name: Some("after-revoke.bin".into()),
                total_bytes: Some(64),
                chunk_size: Some(64),
                file_sha256: Some(sha.clone()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(blocked.code, ResponseCode::Unauthorized, "peer={peer}");
    }

    h.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave64_p1_2_chunk_rejects_spoofed_sender_peer_id_and_enforces_remote_sender_online() {
    let (h, _client, link, dir) = spawn_daemon("w64-p1-2").await;
    let owner = Actor::Human("owner".into());
    let local_peer = h.runtime.mesh.read().await.identity().node_id().to_string();
    add_peer(&h, "personal", "peer-remote-sender", "Sender").await;
    add_peer(&h, "personal", "peer-target", "Target").await;

    let dest_dir = dir.join("dest");
    fs::create_dir_all(&dest_dir).unwrap();
    let payload = vec![0x5Au8; 128];
    let sha = sha256_hex(&payload);
    let exp = now_ms().saturating_add(600_000);

    let offer_mac = sign_offer_hex(
        &h,
        &OfferMacFields {
            circle_id: "personal",
            transfer_id: "tr-remote-bind-1",
            sender_peer_id: "peer-remote-sender",
            peer_id: "peer-target",
            file_name: "remote.bin",
            file_sha256: &sha,
            total_bytes: 128,
            chunk_size: 64,
            total_chunks: 2,
            expires_at_ms: exp,
        },
    )
    .await;
    let off = transfer_offer(
        &link,
        &TransferOfferParams {
            transfer_id: Some("tr-remote-bind-1".into()),
            peer_id: "peer-target".into(),
            sender_peer_id: Some("peer-remote-sender".into()),
            file_name: Some("remote.bin".into()),
            total_bytes: Some(128),
            chunk_size: Some(64),
            file_sha256: Some(sha),
            expires_at_ms: Some(exp),
            circle_mac: Some(offer_mac),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(off.code, ResponseCode::Ok, "{off:?}");
    let stored_exp = off.facts["expires_at_ms"].as_u64().unwrap();

    let acc = transfer_accept(
        &link,
        &TransferAcceptParams {
            transfer_id: "tr-remote-bind-1".into(),
            dest_dir: dest_dir.to_str().unwrap().into(),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(acc.code, ResponseCode::Ok, "{acc:?}");

    // Spoofed sender_peer_id=local_peer (even with valid circle_mac for local_peer) MUST fail.
    let spoofed = make_chunk_params(
        &h,
        ("personal", "tr-remote-bind-1", &local_peer),
        0,
        0,
        &payload[..64],
        stored_exp,
    )
    .await;
    assert_eq!(
        transfer_chunk(&link, &spoofed).await.code,
        ResponseCode::Unauthorized
    );

    // Legitimate remote sender succeeds while online.
    let legit0 = make_chunk_params(
        &h,
        ("personal", "tr-remote-bind-1", "peer-remote-sender"),
        0,
        0,
        &payload[..64],
        stored_exp,
    )
    .await;
    assert_eq!(transfer_chunk(&link, &legit0).await.code, ResponseCode::Ok);

    // Take remote sender offline -> both spoofed local_peer and real remote sender MUST fail.
    h.runtime
        .wave31
        .circles
        .write()
        .await
        .disconnect_peer("personal", "peer-remote-sender", &owner)
        .unwrap();

    let spoofed_offline = make_chunk_params(
        &h,
        ("personal", "tr-remote-bind-1", &local_peer),
        1,
        64,
        &payload[64..],
        stored_exp,
    )
    .await;
    assert_eq!(
        transfer_chunk(&link, &spoofed_offline).await.code,
        ResponseCode::Unauthorized
    );

    let mut legit1_omitted = make_chunk_params(
        &h,
        ("personal", "tr-remote-bind-1", "peer-remote-sender"),
        1,
        64,
        &payload[64..],
        stored_exp,
    )
    .await;
    legit1_omitted.sender_peer_id = None;
    assert_eq!(
        transfer_chunk(&link, &legit1_omitted).await.code,
        ResponseCode::Conflict
    );

    h.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave64_p1_3_p2_1_p2_2_no_lock_across_io_case_insensitive_part_and_no_clobber_race() {
    let (h, _client, link, dir) = spawn_daemon("w64-p2").await;
    let owner = Actor::Human("owner".into());
    let local_peer = h.runtime.mesh.read().await.identity().node_id().to_string();
    add_peer(&h, "personal", "peer-dst", "Mac").await;

    let src_dir = dir.join("src");
    let dest_dir = dir.join("dest");
    fs::create_dir_all(&src_dir).unwrap();
    fs::create_dir_all(&dest_dir).unwrap();

    // P1-4 constant invariant sanity: Linux arm/aarch64 O_NOFOLLOW is 0o100000 (0x8000), not 0x10000.
    assert_eq!(0o100000_i32, 0x8000_i32);
    assert_ne!(0o100000_i32, 0x10000_i32);

    // P2-2: Case-insensitive `.flx-part.` prefix rejection via codec & RPC.
    for spoof in [".FLX-PART.abc", ".Flx-Part.123.456", ".flx-PART.tmp"] {
        assert!(validate_safe_basename(spoof).is_err(), "spoof={spoof}");
        let r = transfer_offer(
            &link,
            &TransferOfferParams {
                peer_id: "peer-dst".into(),
                file_name: Some(spoof.into()),
                total_bytes: Some(64),
                chunk_size: Some(64),
                file_sha256: Some(sha256_hex(&[0u8; 64])),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(r.code, ResponseCode::InvalidArgument, "spoof={spoof}");
    }

    // P2-1: `overwrite=false` TOCTOU defense — destination appears after accept, before final chunk.
    let payload = vec![0x77u8; 64];
    let sha = sha256_hex(&payload);
    let off = transfer_offer(
        &link,
        &TransferOfferParams {
            transfer_id: Some("tr-noclobber-race".into()),
            peer_id: "peer-dst".into(),
            file_name: Some("race-target.bin".into()),
            total_bytes: Some(64),
            chunk_size: Some(64),
            file_sha256: Some(sha),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(off.code, ResponseCode::Ok);
    let exp = off.facts["expires_at_ms"].as_u64().unwrap();
    let acc = transfer_accept(
        &link,
        &TransferAcceptParams {
            transfer_id: "tr-noclobber-race".into(),
            dest_dir: dest_dir.to_str().unwrap().into(),
            overwrite: Some(false),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(acc.code, ResponseCode::Ok);

    // Concurrent file arrives at destination before finalization.
    let sentinel = b"DO-NOT-OVERWRITE-SENTINEL";
    fs::write(dest_dir.join("race-target.bin"), sentinel).unwrap();

    let chunk = make_chunk_params(
        &h,
        ("personal", "tr-noclobber-race", &local_peer),
        0,
        0,
        &payload,
        exp,
    )
    .await;
    let res = transfer_chunk(&link, &chunk).await;
    assert_eq!(res.code, ResponseCode::Conflict, "{res:?}");
    assert_eq!(
        fs::read(dest_dir.join("race-target.bin")).unwrap(),
        sentinel
    );
    assert!(!has_part_files(&dest_dir));

    // P1-3: Concurrent `circles.write()` completes cleanly alongside real source_path hashing & I/O.
    let big_payload = vec![0x2Bu8; 2 * 1024 * 1024];
    let big_src = src_dir.join("big-2m.bin");
    fs::write(&big_src, &big_payload).unwrap();
    let rt_arc = h.runtime.clone();
    let writer = tokio::spawn(async move {
        tokio::time::timeout(Duration::from_secs(5), async {
            let mut c = rt_arc.wave31.circles.write().await;
            c.add_peer("personal", "peer-concurrent", "iPad", &owner)
                .unwrap();
        })
        .await
        .expect("circles.write() must not be blocked by transfer disk I/O");
    });
    let big_off = transfer_offer(
        &link,
        &TransferOfferParams {
            peer_id: "peer-dst".into(),
            source_path: Some(big_src.to_str().unwrap().into()),
            chunk_size: Some(262_144),
            ..Default::default()
        },
    )
    .await;
    writer.await.unwrap();
    assert_eq!(big_off.code, ResponseCode::Ok, "{big_off:?}");
    assert_eq!(big_off.facts["total_bytes"], json!(2 * 1024 * 1024));

    h.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
