//! Wave 63 zero-mock E2E security negative assertions for `wave63_transfer_pipe_e2e`.

use std::fs;

use flx_core::Actor;
use flx_daemon::link_core::{
    TransferAcceptParams, TransferListParams, TransferOfferParams, transfer_accept,
    transfer_cancel, transfer_chunk, transfer_list, transfer_offer, transfer_status,
};
use flx_daemon::{MAX_TRANSFER_TTL_SECS, OfferMacFields, encode_standard_base64, sha256_hex};
use flx_i18n::ResponseCode;
use serde_json::json;

use crate::support::{has_part_files, make_chunk_params, now_ms, sign_offer_hex, spawn_daemon};

pub async fn run_security_negatives_e2e() {
    let (h, client, link, dir) = spawn_daemon("sec-neg").await;
    let human = Actor::Human("owner".into());
    let local_peer = h.runtime.mesh.read().await.identity().node_id().to_string();
    {
        let mut c = h.runtime.wave31.circles.write().await;
        c.create_circle("work", "Work", &human).unwrap();
        c.add_peer("personal", "peer-good", "mac", &human).unwrap();
        c.add_peer("personal", "peer-revoke", "iphone", &human)
            .unwrap();
        c.add_peer("work", "peer-work-only", "work-pc", &human)
            .unwrap();
    }

    let dest_dir = dir.join("dest");
    fs::create_dir_all(&dest_dir).unwrap();
    let sample = vec![0x42u8; 128];
    let sample_sha = sha256_hex(&sample);

    // 1. Path traversal / bad basenames rejected fail-closed.
    for bad_name in [
        "../evil",
        "/etc/passwd",
        "sub/file.bin",
        "sub\\file.bin",
        "..",
        ".",
        "",
        "CON.txt",
        "foo:bar",
        "bad\0name",
        ".flx-part.spoof",
    ] {
        let r = transfer_offer(
            &link,
            &TransferOfferParams {
                peer_id: "peer-good".into(),
                file_name: Some(bad_name.into()),
                total_bytes: Some(128),
                chunk_size: Some(64),
                file_sha256: Some(sample_sha.clone()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(r.code, ResponseCode::InvalidArgument, "name={bad_name:?}");
    }

    // 2. Symlink source_path rejected fail-closed.
    #[cfg(unix)]
    {
        let real_src = dir.join("real.bin");
        fs::write(&real_src, &sample).unwrap();
        let sym_src = dir.join("sym.bin");
        std::os::unix::fs::symlink(&real_src, &sym_src).unwrap();
        let r_sym_src = transfer_offer(
            &link,
            &TransferOfferParams {
                peer_id: "peer-good".into(),
                source_path: Some(sym_src.to_str().unwrap().into()),
                chunk_size: Some(64),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(r_sym_src.code, ResponseCode::InvalidArgument);
    }

    // 3. Cross-circle peer rejected (`peer-work-only` in `personal`).
    let cross = transfer_offer(
        &link,
        &TransferOfferParams {
            circle_id: Some("personal".into()),
            peer_id: "peer-work-only".into(),
            file_name: Some("x.bin".into()),
            total_bytes: Some(128),
            chunk_size: Some(64),
            file_sha256: Some(sample_sha.clone()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(cross.code, ResponseCode::Unauthorized);

    // 4. Unknown fields & untrusted_external rejected fail-closed.
    assert_eq!(
        client
            .call(
                "transfer.offer",
                json!({
                    "peer_id": "peer-good",
                    "file_name": "ok.bin",
                    "total_bytes": 128,
                    "file_sha256": sample_sha,
                    "bogus": 1
                })
            )
            .await
            .code,
        ResponseCode::InvalidArgument
    );
    assert_eq!(
        client
            .call(
                "transfer.list",
                json!({ "trust": "untrusted_external", "actor_kind": "ai", "actor_id": "ext" })
            )
            .await
            .code,
        ResponseCode::Unauthorized
    );

    // 5. Out-of-bounds `expires_at_ms = u64::MAX` clamped to `now_ms + MAX_TRANSFER_TTL_SECS*1000`.
    let before = now_ms();
    let offer_mac_max = sign_offer_hex(
        &h,
        &OfferMacFields {
            circle_id: "personal",
            transfer_id: "tr-clamp-test-1",
            sender_peer_id: &local_peer,
            peer_id: "peer-good",
            file_name: "clamped.bin",
            file_sha256: &sample_sha,
            total_bytes: 128,
            chunk_size: 64,
            total_chunks: 2,
            expires_at_ms: u64::MAX,
        },
    )
    .await;
    let clamped = transfer_offer(
        &link,
        &TransferOfferParams {
            transfer_id: Some("tr-clamp-test-1".into()),
            peer_id: "peer-good".into(),
            file_name: Some("clamped.bin".into()),
            total_bytes: Some(128),
            chunk_size: Some(64),
            file_sha256: Some(sample_sha.clone()),
            expires_at_ms: Some(u64::MAX),
            circle_mac: Some(offer_mac_max),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(clamped.code, ResponseCode::Ok, "{clamped:?}");
    let after = now_ms();
    let stored_exp = clamped.facts["expires_at_ms"].as_u64().unwrap();
    assert!(stored_exp >= before.saturating_add(MAX_TRANSFER_TTL_SECS * 1000));
    assert!(stored_exp <= after.saturating_add(MAX_TRANSFER_TTL_SECS * 1000));

    // Symlink dest_dir rejected on accept.
    #[cfg(unix)]
    {
        let sym_dir = dir.join("sym-dest");
        std::os::unix::fs::symlink(&dest_dir, &sym_dir).unwrap();
        let bad_acc = transfer_accept(
            &link,
            &TransferAcceptParams {
                transfer_id: "tr-clamp-test-1".into(),
                dest_dir: sym_dir.to_str().unwrap().into(),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(bad_acc.code, ResponseCode::InvalidArgument);
    }

    assert_eq!(
        transfer_accept(
            &link,
            &TransferAcceptParams {
                transfer_id: "tr-clamp-test-1".into(),
                dest_dir: dest_dir.to_str().unwrap().into(),
                ..Default::default()
            },
        )
        .await
        .code,
        ResponseCode::Ok
    );

    // 6. Missing/forged circle_mac, tampered chunk data & offset rejected.
    let c0_b64 = encode_standard_base64(&sample[0..64]);
    let c0_sha = sha256_hex(&sample[0..64]);
    assert_eq!(
        client
            .call(
                "transfer.chunk",
                json!({
                    "transfer_id": "tr-clamp-test-1",
                    "chunk_index": 0,
                    "offset": 0,
                    "data_b64": c0_b64,
                    "chunk_sha256": c0_sha
                })
            )
            .await
            .code,
        ResponseCode::Unauthorized
    );
    let mut bad_mac = make_chunk_params(
        &h,
        ("personal", "tr-clamp-test-1", &local_peer),
        0,
        0,
        &sample[0..64],
        stored_exp,
    )
    .await;
    bad_mac.circle_mac = "5a".repeat(32);
    assert_eq!(
        transfer_chunk(&link, &bad_mac).await.code,
        ResponseCode::Unauthorized
    );

    let bad_off = make_chunk_params(
        &h,
        ("personal", "tr-clamp-test-1", &local_peer),
        0,
        64,
        &sample[0..64],
        stored_exp,
    )
    .await;
    assert_eq!(
        transfer_chunk(&link, &bad_off).await.code,
        ResponseCode::InvalidArgument
    );

    let mut bad_data = make_chunk_params(
        &h,
        ("personal", "tr-clamp-test-1", &local_peer),
        0,
        0,
        &sample[0..64],
        stored_exp,
    )
    .await;
    let mut altered = sample[0..64].to_vec();
    altered[0] ^= 0xff;
    bad_data.data_b64 = encode_standard_base64(&altered);
    assert_eq!(
        transfer_chunk(&link, &bad_data).await.code,
        ResponseCode::InvalidArgument
    );

    // 7. Idempotent cancel removes `.flx-part.*`.
    let can1 = transfer_cancel(&link, "tr-clamp-test-1", Some("abort")).await;
    assert_eq!(can1.code, ResponseCode::Ok);
    assert_eq!(can1.facts["already_terminal"], json!(false));
    assert_eq!(can1.facts["part_removed"], json!(true));
    assert!(!has_part_files(&dest_dir));
    let can2 = transfer_cancel(&link, "tr-clamp-test-1", None).await;
    assert_eq!(can2.code, ResponseCode::Ok);
    assert_eq!(can2.facts["already_terminal"], json!(true));

    // 8. Whole-file SHA-256 mismatch fails finalization and cleans up `.flx-part.*`.
    let bad_sum = transfer_offer(
        &link,
        &TransferOfferParams {
            transfer_id: Some("tr-bad-whole-sha".into()),
            peer_id: "peer-good".into(),
            file_name: Some("corrupt.bin".into()),
            total_bytes: Some(64),
            chunk_size: Some(64),
            file_sha256: Some("0".repeat(64)),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(bad_sum.code, ResponseCode::Ok);
    let b_exp = bad_sum.facts["expires_at_ms"].as_u64().unwrap();
    assert_eq!(
        transfer_accept(
            &link,
            &TransferAcceptParams {
                transfer_id: "tr-bad-whole-sha".into(),
                dest_dir: dest_dir.to_str().unwrap().into(),
                ..Default::default()
            }
        )
        .await
        .code,
        ResponseCode::Ok
    );
    let cp = make_chunk_params(
        &h,
        ("personal", "tr-bad-whole-sha", &local_peer),
        0,
        0,
        &sample[0..64],
        b_exp,
    )
    .await;
    assert_eq!(
        transfer_chunk(&link, &cp).await.code,
        ResponseCode::Conflict
    );
    assert!(!dest_dir.join("corrupt.bin").exists());
    assert!(!has_part_files(&dest_dir));
    assert_eq!(
        transfer_status(&link, Some("tr-bad-whole-sha")).await.facts["state"],
        json!("failed")
    );

    // 9. `revoke_peer` cancels active transfer, cleans `.flx-part.*`, and blocks further offers.
    let rev_off = transfer_offer(
        &link,
        &TransferOfferParams {
            transfer_id: Some("tr-revoke-live".into()),
            peer_id: "peer-revoke".into(),
            file_name: Some("rev.bin".into()),
            total_bytes: Some(128),
            chunk_size: Some(64),
            file_sha256: Some(sample_sha),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(rev_off.code, ResponseCode::Ok);
    assert_eq!(
        transfer_accept(
            &link,
            &TransferAcceptParams {
                transfer_id: "tr-revoke-live".into(),
                dest_dir: dest_dir.to_str().unwrap().into(),
                ..Default::default()
            }
        )
        .await
        .code,
        ResponseCode::Ok
    );
    assert!(has_part_files(&dest_dir));
    assert_eq!(h.runtime.transfer_pipe.revoke_peer("peer-revoke").await, 1);
    assert!(!has_part_files(&dest_dir));
    assert_eq!(
        transfer_status(&link, Some("tr-revoke-live")).await.facts["state"],
        json!("canceled")
    );
    let blocked = transfer_offer(
        &link,
        &TransferOfferParams {
            peer_id: "peer-revoke".into(),
            file_name: Some("rev2.bin".into()),
            total_bytes: Some(64),
            chunk_size: Some(64),
            file_sha256: Some(c0_sha),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(blocked.code, ResponseCode::Unauthorized);

    // 10. Bounded `transfer.list` with `.take(limit + 1)` (`has_more: true`).
    let page = transfer_list(
        &link,
        &TransferListParams {
            state: Some("all".into()),
            circle_id: Some("personal".into()),
            limit: Some(2),
        },
    )
    .await;
    assert_eq!(page.code, ResponseCode::Ok, "{page:?}");
    assert_eq!(page.facts["count"], json!(2));
    assert_eq!(page.facts["has_more"], json!(true));

    h.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
