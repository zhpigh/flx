//! Wave 88A helpers for `sen` (`tunnel.*` + 16-way `transfer.*`) and `jvs` (dual-circle `sync.*`).

use std::collections::BTreeSet;
use std::fs;
use std::net::SocketAddr;
use std::path::Path;

use flx_daemon::link_core::{
    LinkCoreClient, SyncAckParams, SyncRecvParams, SyncSendParams, TransferAcceptParams,
    TransferOfferParams, TunnelOpenParams, open_tunnel_with, sync_ack, sync_recv, sync_send,
    transfer_accept, transfer_chunk, transfer_offer, transfer_status,
};
use flx_daemon::{DaemonHandle, encode_standard_base64, sha256_hex};
use flx_i18n::ResponseCode;
use serde_json::json;
use tokio::task::JoinSet;

use crate::support::{
    HopTelemetry, auth_sync_mac, has_part_files, ingest_sync, make_signed_chunk_params, mk_sync_env,
};
use crate::w88_stream::echo_tcp;

/// Client 3 (`sen`): `DatabaseLongLived` multi-hop reused `tunnel.*` + 16-way resumable `transfer.*`.
pub async fn run_sen_client(
    h: &DaemonHandle,
    link: LinkCoreClient,
    echo_addr: SocketAddr,
    socks_hop: &HopTelemetry,
    http_hop: &HopTelemetry,
    dest_dir: &Path,
) -> (String, usize, usize) {
    let spec = TunnelOpenParams {
        target_host: "127.0.0.1".into(),
        target_port: echo_addr.port(),
        via: Some("direct".into()),
        ttl_secs: Some(300),
        owner_app: Some("sen".into()),
        qos_class: Some("database_long_lived".into()),
        keepalive_secs: Some(15),
        max_idle_secs: Some(120),
        reuse_key: Some("sen-db-multihop-w88a".into()),
        via_hops: vec![
            format!("socks5://localhost:{}", socks_hop.addr.port()),
            format!("http://[::1]:{}", http_hop.addr.port()),
        ],
    };
    let mut opens = JoinSet::new();
    for _ in 0..4 {
        let (l, s) = (link.clone(), spec.clone());
        opens.spawn(async move { open_tunnel_with(&l, &s).await });
    }
    let mut ids = BTreeSet::new();
    let mut reused = 0usize;
    let mut db_listen = String::new();
    while let Some(res) = opens.join_next().await {
        let env = res.unwrap();
        assert_eq!(env.code, ResponseCode::Ok, "{env:?}");
        if env.facts["reused"] == json!(true) {
            reused += 1;
        }
        db_listen = env.facts["listen_addr"].as_str().unwrap().into();
        ids.insert(env.facts["tunnel_id"].as_str().unwrap().to_string());
    }
    assert_eq!((ids.len(), reused), (1, 3));
    echo_tcp(&db_listen, b"sen-pg-multihop-pre-wake").await;

    let total_chunks = run_sen_transfer_16way(h, &link, dest_dir).await;
    (db_listen, reused, total_chunks)
}

async fn run_sen_transfer_16way(h: &DaemonHandle, link: &LinkCoreClient, dest_dir: &Path) -> usize {
    let local_peer = h.runtime.mesh.read().await.identity().node_id().to_string();
    let (chunk_size, total_chunks) = (64 * 1024usize, 32usize);
    let payload: Vec<u8> = (0..(chunk_size * total_chunks))
        .map(|i| (((i * 59) ^ (i >> 5) ^ (i >> 12)) & 0xFF) as u8)
        .collect();
    let expected_sha = sha256_hex(&payload);
    let offer = transfer_offer(
        link,
        &TransferOfferParams {
            peer_id: "peer-a1".into(),
            circle_id: Some("circle-alpha".into()),
            file_name: Some("sen-w88a-2mib.bin".into()),
            total_bytes: Some(payload.len() as u64),
            chunk_size: Some(chunk_size as u32),
            file_sha256: Some(expected_sha.clone()),
            qos_class: Some("object_stream".into()),
            ttl_secs: Some(600),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(offer.code, ResponseCode::Ok, "{offer:?}");
    let tid = offer.facts["transfer_id"].as_str().unwrap().to_string();
    let exp = offer.facts["expires_at_ms"].as_u64().unwrap();
    let acc = transfer_accept(
        link,
        &TransferAcceptParams {
            transfer_id: tid.clone(),
            dest_dir: dest_dir.to_str().unwrap().into(),
            overwrite: Some(false),
            circle_mac: Some(offer.facts["circle_mac"].as_str().unwrap().into()),
        },
    )
    .await;
    assert_eq!(acc.code, ResponseCode::Ok, "{acc:?}");

    let ids = ("circle-alpha", tid.as_str(), local_peer.as_str());
    let even: Vec<u32> = (0..total_chunks as u32).step_by(2).collect();
    assert_eq!(
        upload_batch(h, link, ids, &even, chunk_size, &payload, exp).await,
        0
    );

    let resumed = transfer_accept(
        link,
        &TransferAcceptParams {
            transfer_id: tid.clone(),
            dest_dir: dest_dir.to_str().unwrap().into(),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        (
            resumed.code,
            &resumed.facts["resumed"],
            &resumed.facts["received_chunks"]
        ),
        (ResponseCode::Ok, &json!(true), &json!(16))
    );
    let st = transfer_status(link, Some(&tid)).await;
    let mut missing = Vec::new();
    for r in st.facts["missing_ranges"].as_array().unwrap() {
        missing.extend((r["start"].as_u64().unwrap() as u32)..=(r["end"].as_u64().unwrap() as u32));
    }
    assert_eq!(missing.len(), 16);
    assert_eq!(
        upload_batch(h, link, ids, &missing, chunk_size, &payload, exp).await,
        1
    );
    assert!(!has_part_files(dest_dir));
    let written = fs::read(dest_dir.join("sen-w88a-2mib.bin")).unwrap();
    assert_eq!(sha256_hex(&written), expected_sha);
    total_chunks
}

async fn upload_batch(
    h: &DaemonHandle,
    link: &LinkCoreClient,
    ids: (&str, &str, &str),
    indices: &[u32],
    chunk_size: usize,
    payload: &[u8],
    exp: u64,
) -> usize {
    let mut set = JoinSet::new();
    for &idx in indices {
        let start = (idx as usize) * chunk_size;
        let slice = &payload[start..start + chunk_size];
        let p = make_signed_chunk_params(h, ids, idx, start as u64, slice, exp).await;
        let l = link.clone();
        set.spawn(async move { transfer_chunk(&l, &p).await });
    }
    let mut winners = 0usize;
    while let Some(res) = set.join_next().await {
        let r = res.unwrap();
        assert_eq!(r.code, ResponseCode::Ok, "{r:?}");
        if r.facts["completed"] == json!(true) {
            winners += 1;
        }
    }
    winners
}

/// Client 4 (`jvs`): dual-circle E2EE `sync.*` (0 cross-circle leak, fail-closed MAC/revoke).
pub async fn run_jvs_sync_client(h: &DaemonHandle, link: &LinkCoreClient) -> usize {
    for (circle, target, tag) in [
        ("circle-alpha", "peer-a1", "alpha"),
        ("circle-beta", "peer-b1", "beta"),
    ] {
        for i in 0..4usize {
            let ct = encode_standard_base64(format!("jvs-e2ee-{tag}-secret-{i}").as_bytes());
            let r = sync_send(
                link,
                &SyncSendParams {
                    topic: "jvs.state.v1".into(),
                    circle_id: Some(circle.into()),
                    target_peer_id: Some(target.into()),
                    msg_id: format!("jvs-{tag}-{i}"),
                    ciphertext_b64: ct,
                    ttl_sec: Some(300),
                    require_online: Some(true),
                },
            )
            .await;
            assert_eq!(r.code, ResponseCode::Ok, "{r:?}");
        }
    }
    let cross = sync_send(
        link,
        &SyncSendParams {
            topic: "jvs.state.v1".into(),
            circle_id: Some("circle-alpha".into()),
            target_peer_id: Some("peer-b1".into()),
            msg_id: "jvs-cross-deny".into(),
            ciphertext_b64: encode_standard_base64(b"cross-forbidden"),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(cross.code, ResponseCode::Unauthorized);

    for (circle, sender, wrong, prefix) in [
        ("circle-alpha", "peer-a1", "circle-beta", "jvs-alpha-"),
        ("circle-beta", "peer-b1", "circle-alpha", "jvs-beta-"),
    ] {
        let out = h
            .runtime
            .sync_pipe
            .take_outbox_packets(circle, "jvs.state.v1")
            .await;
        assert_eq!(out.len(), 4);
        let mut forged = mk_sync_env(
            circle,
            "jvs.state.v1",
            sender,
            &format!("{prefix}forged"),
            out[0].epoch,
            out[0].ciphertext.as_b64_str(),
        );
        forged.circle_mac = Some(auth_sync_mac(h, wrong, &forged).await);
        assert_eq!(
            ingest_sync(h, forged).await,
            Err(ResponseCode::Unauthorized)
        );
        for pkt in &out {
            let mut env = mk_sync_env(
                circle,
                &pkt.topic,
                sender,
                &pkt.msg_id,
                pkt.epoch,
                pkt.ciphertext.as_b64_str(),
            );
            env.wire_seq = Some(pkt.wire_seq);
            env.circle_mac = Some(auth_sync_mac(h, circle, &env).await);
            assert!(ingest_sync(h, env).await.is_ok());
        }
        let rec = sync_recv(
            link,
            &SyncRecvParams {
                topic: "jvs.state.v1".into(),
                circle_id: Some(circle.into()),
                limit: Some(16),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(
            (rec.code, &rec.facts["count"]),
            (ResponseCode::Ok, &json!(4))
        );
        for env in rec.facts["envelopes"].as_array().unwrap() {
            assert!(env["msg_id"].as_str().unwrap().starts_with(prefix));
        }
        let up_to = rec.facts["next_cursor"].as_u64().unwrap();
        let ack = sync_ack(
            link,
            &SyncAckParams {
                topic: "jvs.state.v1".into(),
                circle_id: Some(circle.into()),
                up_to_seq: Some(up_to),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(ack.code, ResponseCode::Ok);
    }
    8
}
