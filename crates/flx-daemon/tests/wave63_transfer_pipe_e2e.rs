//! Wave 63 zero-mock E2E tests for `sovereign.transfer.v1` chunked transfer pipe:
//! 1. Multi-chunk out-of-order delivery -> whole-file SHA-256 verification -> atomic publish
//!    and `.flx-part.*` cleanup, plus real `local_peer_id` signing & source_path offers.
//! 2. Resumable transfer: partial chunks -> accurate `missing_ranges` -> `accept` resume -> finish.
//! 3. Security negatives: missing/forged `circle_mac`, tampered chunk/offset, `expires_at_ms` clamp,
//!    path traversal & symlink `dest_dir`/`source_path`, cross-circle & revoked peer blocking,
//!    `overwrite: false` no-clobber, `deny_unknown`, `untrusted_external`, whole-file SHA-256 mismatch,
//!    idempotent `cancel` cleanup, and bounded `transfer.list` pagination.

#[path = "support/wave63_transfer_neg.rs"]
mod neg;
#[path = "support/wave63_transfer.rs"]
mod support;

use std::fs;

use flx_daemon::link_core::{
    TransferAcceptParams, TransferOfferParams, transfer_accept, transfer_chunk, transfer_offer,
    transfer_status,
};
use flx_daemon::sha256_hex;
use flx_i18n::ResponseCode;
use serde_json::json;
use support::{add_peer, has_part_files, make_chunk_params, spawn_daemon};

#[tokio::test]
async fn wave63_multichunk_out_of_order_resume_and_source_path_e2e() {
    let (h, _client, link, dir) = spawn_daemon("ooo-resume").await;
    let local_peer = h.runtime.mesh.read().await.identity().node_id().to_string();
    assert_ne!(local_peer, "local");
    add_peer(&h, "personal", "peer-recv", "macbook").await;

    let src_dir = dir.join("src");
    let dest_dir = dir.join("dest");
    fs::create_dir_all(&src_dir).unwrap();
    fs::create_dir_all(&dest_dir).unwrap();

    // 1. Real source_path offer (5 chunks of 100 bytes + tail 37 bytes = 437 bytes -> 5 chunks).
    let payload: Vec<u8> = (0..437usize).map(|i| ((i * 31) ^ (i >> 2)) as u8).collect();
    let src_file = src_dir.join("bundle.bin");
    fs::write(&src_file, &payload).unwrap();
    let file_sha = sha256_hex(&payload);

    let off = transfer_offer(
        &link,
        &TransferOfferParams {
            peer_id: "peer-recv".into(),
            source_path: Some(src_file.to_str().unwrap().into()),
            chunk_size: Some(100),
            ttl_secs: Some(600),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(off.code, ResponseCode::Ok, "{off:?}");
    let tid = off.facts["transfer_id"].as_str().unwrap().to_string();
    let exp = off.facts["expires_at_ms"].as_u64().unwrap();
    assert_eq!(off.facts["sender_peer_id"], json!(local_peer));
    assert_eq!(off.facts["file_name"], json!("bundle.bin"));
    assert_eq!(off.facts["total_bytes"], json!(437));
    assert_eq!(off.facts["total_chunks"], json!(5));
    assert_eq!(off.facts["file_sha256"], json!(file_sha));
    assert_eq!(off.facts["state"], json!("offered"));
    assert_eq!(off.facts["missing_ranges"], json!([{"start": 0, "end": 4}]));

    // 2. Accept transfer -> creates 0600 `.flx-part.<tid>.<pid>`.
    let acc = transfer_accept(
        &link,
        &TransferAcceptParams {
            transfer_id: tid.clone(),
            dest_dir: dest_dir.to_str().unwrap().into(),
            overwrite: Some(false),
            circle_mac: Some(off.facts["circle_mac"].as_str().unwrap().into()),
        },
    )
    .await;
    assert_eq!(acc.code, ResponseCode::Ok, "{acc:?}");
    assert_eq!(acc.facts["state"], json!("active"));
    assert_eq!(acc.facts["resumed"], json!(false));
    assert!(has_part_files(&dest_dir));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let part_path = dest_dir.join(format!(".flx-part.{tid}.{}", std::process::id()));
        let mode = fs::symlink_metadata(&part_path)
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    // 3. Send chunks out of order (chunk 3, then chunk 0), verify resume missing_ranges.
    for idx in [3u32, 0u32] {
        let start = (idx as usize) * 100;
        let end = (start + 100).min(payload.len());
        let p = make_chunk_params(
            &h,
            ("personal", &tid, &local_peer),
            idx,
            start as u64,
            &payload[start..end],
            exp,
        )
        .await;
        let r = transfer_chunk(&link, &p).await;
        assert_eq!(r.code, ResponseCode::Ok, "{r:?}");
        assert_eq!(r.facts["completed"], json!(false));
    }

    let st = transfer_status(&link, Some(&tid)).await;
    assert_eq!(st.code, ResponseCode::Ok, "{st:?}");
    assert_eq!(st.facts["received_chunks"], json!(2));
    assert_eq!(
        st.facts["missing_ranges"],
        json!([{"start": 1, "end": 2}, {"start": 4, "end": 4}])
    );

    // Idempotent resume accept returns existing missing_ranges without wiping progress.
    let resumed = transfer_accept(
        &link,
        &TransferAcceptParams {
            transfer_id: tid.clone(),
            dest_dir: dest_dir.to_str().unwrap().into(),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(resumed.code, ResponseCode::Ok, "{resumed:?}");
    assert_eq!(resumed.facts["resumed"], json!(true));
    assert_eq!(resumed.facts["received_chunks"], json!(2));

    // Duplicate chunk 0 is idempotent.
    let dup0 = make_chunk_params(
        &h,
        ("personal", &tid, &local_peer),
        0,
        0,
        &payload[0..100],
        exp,
    )
    .await;
    let r_dup = transfer_chunk(&link, &dup0).await;
    assert_eq!(r_dup.code, ResponseCode::Ok);
    assert_eq!(r_dup.facts["duplicate"], json!(true));

    // 4. Send remaining chunks out of order (4, 1, 2) -> finalization publishes exact bytes.
    for idx in [4u32, 1u32, 2u32] {
        let start = (idx as usize) * 100;
        let end = (start + 100).min(payload.len());
        let p = make_chunk_params(
            &h,
            ("personal", &tid, &local_peer),
            idx,
            start as u64,
            &payload[start..end],
            exp,
        )
        .await;
        let r = transfer_chunk(&link, &p).await;
        assert_eq!(r.code, ResponseCode::Ok, "{r:?}");
        assert_eq!(r.facts["completed"], json!(idx == 2));
        if idx == 2 {
            assert_eq!(r.facts["state"], json!("completed"));
        }
    }

    assert!(!has_part_files(&dest_dir), ".flx-part.* must be cleaned up");
    assert_eq!(fs::read(dest_dir.join("bundle.bin")).unwrap(), payload);

    // 5. No-clobber default (`overwrite: false`) rejects existing file; `overwrite: true` replaces it.
    let payload2 = vec![0xABu8; 128];
    let sha2 = sha256_hex(&payload2);
    let off2 = transfer_offer(
        &link,
        &TransferOfferParams {
            peer_id: "peer-recv".into(),
            file_name: Some("bundle.bin".into()),
            total_bytes: Some(128),
            chunk_size: Some(64),
            file_sha256: Some(sha2),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(off2.code, ResponseCode::Ok);
    let tid2 = off2.facts["transfer_id"].as_str().unwrap().to_string();
    let exp2 = off2.facts["expires_at_ms"].as_u64().unwrap();

    let deny_ow = transfer_accept(
        &link,
        &TransferAcceptParams {
            transfer_id: tid2.clone(),
            dest_dir: dest_dir.to_str().unwrap().into(),
            overwrite: Some(false),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(deny_ow.code, ResponseCode::Conflict);
    assert_eq!(fs::read(dest_dir.join("bundle.bin")).unwrap(), payload);

    let ok_ow = transfer_accept(
        &link,
        &TransferAcceptParams {
            transfer_id: tid2.clone(),
            dest_dir: dest_dir.to_str().unwrap().into(),
            overwrite: Some(true),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(ok_ow.code, ResponseCode::Ok);
    for idx in [0u32, 1u32] {
        let start = (idx as usize) * 64;
        let p = make_chunk_params(
            &h,
            ("personal", &tid2, &local_peer),
            idx,
            start as u64,
            &payload2[start..start + 64],
            exp2,
        )
        .await;
        assert_eq!(transfer_chunk(&link, &p).await.code, ResponseCode::Ok);
    }
    assert_eq!(fs::read(dest_dir.join("bundle.bin")).unwrap(), payload2);

    h.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave63_security_negatives_mac_paths_clamp_revocation_and_list_e2e() {
    neg::run_security_negatives_e2e().await;
}
