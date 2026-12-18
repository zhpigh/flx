//! Wave 82A zero-mock simultaneous 4-pipe L1 high-concurrency stress E2E (`tokio::join!`):
//! - `stream.*`: 4-lane QoS WFQ anti-starvation + pure-integer EWMA ABR + 10% deterministic loss
//!   FEC encode/recover (100.0% byte-exact recovery) + real UDP loopback probe (`p99 < 15ms`).
//! - `transfer.*`: 16-way concurrent chunked resumable transfer (16 chunks -> interrupt -> bitmap
//!   `missing_ranges` -> 16-way resume -> 100% SHA-256 & `0600` cleanup).
//! - `sync.*`: Dual-circle (`circle-alpha` / `circle-beta`) concurrent opaque ciphertext passthrough,
//!   0 cross-circle leakage, and immediate fail-closed peer revocation.
//! - `tunnel.*`: Real loopback SOCKS5 + HTTP CONNECT multi-hop `database_long_lived` tunnel with
//!   `reuse_key` deduplication, 8-way concurrent binary echo, close & `max_idle_secs` reap.

#[path = "support/wave82a_pipe_stream_xfer.rs"]
mod pipe_stream;
#[path = "support/wave82a_pipe_sync_tunnel.rs"]
mod pipe_sync_tunnel;
#[path = "support/wave82a_four_pipes.rs"]
mod support;

use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Instant;

use flx_daemon::link_core::{
    LinkCoreClient, TransferAcceptParams, TransferOfferParams, transfer_accept, transfer_chunk,
    transfer_offer, transfer_status,
};
use flx_daemon::{DaemonHandle, sha256_hex};
use flx_i18n::ResponseCode;
use flx_mesh::UdpProbeResponder;
use pipe_stream::stress_stream_pipe;
use pipe_sync_tunnel::{stress_sync_pipe, stress_tunnel_pipe};
use serde_json::json;
use support::{
    add_circle_peer, has_part_files, make_signed_chunk_params, spawn_daemon_0600,
    spawn_real_echo_server, spawn_real_http_connect_hop, spawn_real_socks5_hop,
};
use tokio::task::JoinSet;

async fn upload_chunk_batch(
    h: &DaemonHandle,
    link: &LinkCoreClient,
    ids: (&str, &str, &str),
    indices: &[u32],
    chunk_size: usize,
    payload: &[u8],
    exp: u64,
) -> usize {
    let mut batch = JoinSet::new();
    for &idx in indices {
        let start = (idx as usize) * chunk_size;
        let p = make_signed_chunk_params(
            h,
            ids,
            idx,
            start as u64,
            &payload[start..start + chunk_size],
            exp,
        )
        .await;
        let l = link.clone();
        batch.spawn(async move { transfer_chunk(&l, &p).await });
    }
    let mut winners = 0usize;
    while let Some(res) = batch.join_next().await {
        let r = res.unwrap();
        assert_eq!(r.code, ResponseCode::Ok, "{r:?}");
        if r.facts["completed"] == json!(true) {
            winners += 1;
            assert_eq!(r.facts["state"], json!("completed"));
        }
    }
    winners
}

async fn stress_transfer_pipe(
    h: &DaemonHandle,
    link: &LinkCoreClient,
    dest_dir: &Path,
) -> (usize, f64) {
    let local_peer = h.runtime.mesh.read().await.identity().node_id().to_string();
    let (chunk_size, total_chunks) = (128 * 1024usize, 32usize);
    let total_bytes = chunk_size * total_chunks;
    let (payload, expected_sha) = tokio::task::spawn_blocking(move || {
        let data: Vec<u8> = (0..total_bytes)
            .map(|i| (((i * 67) ^ (i >> 4) ^ (i >> 11)) & 0xFF) as u8)
            .collect();
        let sha = sha256_hex(&data);
        (data, sha)
    })
    .await
    .unwrap();

    let offer = transfer_offer(
        link,
        &TransferOfferParams {
            peer_id: "peer-a1".into(),
            circle_id: Some("circle-alpha".into()),
            file_name: Some("stress-4mib.bin".into()),
            total_bytes: Some(total_bytes as u64),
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
    assert!(has_part_files(dest_dir));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let part = dest_dir.join(format!(".flx-part.{tid}.{}", std::process::id()));
        assert_eq!(
            fs::symlink_metadata(&part).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    // Phase 1: 16-way concurrent upload of first half (even chunks 0, 2, ..., 30).
    let started = Instant::now();
    let even: Vec<u32> = (0..total_chunks as u32).step_by(2).collect();
    let ids = ("circle-alpha", tid.as_str(), local_peer.as_str());
    assert_eq!(
        upload_chunk_batch(h, link, ids, &even, chunk_size, &payload, exp).await,
        0
    );

    // Simulate interruption -> resume accept + inspect bitmap missing_ranges.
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
    assert_eq!(st.code, ResponseCode::Ok);
    let mut missing = Vec::new();
    for r in st.facts["missing_ranges"].as_array().unwrap() {
        missing.extend((r["start"].as_u64().unwrap() as u32)..=(r["end"].as_u64().unwrap() as u32));
    }
    assert_eq!(missing.len(), 16);
    assert!(missing.iter().all(|idx| idx % 2 == 1));

    // Phase 2: 16-way concurrent upload of ONLY the 16 missing chunks from bitmap.
    let winners = upload_chunk_batch(h, link, ids, &missing, chunk_size, &payload, exp).await;
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(winners, 1);
    assert!(!has_part_files(dest_dir));
    let final_path = dest_dir.join("stress-4mib.bin");
    let (actual_sha, bytes_match) = tokio::task::spawn_blocking(move || {
        let written = fs::read(final_path).unwrap();
        let sha = sha256_hex(&written);
        let ok = written == payload;
        (sha, ok)
    })
    .await
    .unwrap();
    assert_eq!(actual_sha, expected_sha);
    assert!(bytes_match);
    (total_chunks, elapsed_ms)
}

#[tokio::test]
async fn wave82a_four_pipes_zero_mock_simultaneous_concurrent_stress_e2e() {
    let (h, client, link, dir, _sock) = spawn_daemon_0600("four-pipes").await;

    // Verify production SSRF guards default to OFF before enabling test-only loopback flags.
    assert!(!h.runtime.allow_loopback_sub_fetch());
    assert!(!h.runtime.tunnels.allow_loopback());
    assert!(!h.runtime.tunnels.allow_loopback_hops());
    assert!(!h.runtime.stream_pipe.allow_loopback_probe());
    h.runtime.set_allow_loopback_sub_fetch_for_test(true);
    h.runtime.tunnels.set_allow_loopback_for_test(true);
    h.runtime.tunnels.set_allow_loopback_hops_for_test(true);
    h.runtime.tunnels.set_min_max_idle_secs_for_test(1);
    h.runtime
        .stream_pipe
        .set_allow_loopback_probe_for_test(true);

    add_circle_peer(&h, "circle-alpha", "peer-a1", "alpha-mac").await;
    add_circle_peer(&h, "circle-alpha", "peer-a2", "alpha-ios").await;
    add_circle_peer(&h, "circle-beta", "peer-b1", "beta-mac").await;
    add_circle_peer(&h, "circle-beta", "peer-b2", "beta-linux").await;

    let udp_responder = UdpProbeResponder::start_loopback().await.unwrap();
    let (echo_addr, echo_hits, echo_task) = spawn_real_echo_server().await;
    let socks_hop = spawn_real_socks5_hop(IpAddr::V4(Ipv4Addr::LOCALHOST)).await;
    let http_hop = spawn_real_http_connect_hop(IpAddr::V6(Ipv6Addr::LOCALHOST)).await;
    let dest_dir = dir.join("transfer-dest");
    fs::create_dir_all(&dest_dir).unwrap();

    // Run ALL FOUR L1 PIPES simultaneously via tokio::join!
    let started = Instant::now();
    let (
        (fec_ok, fec_total, udp_p99_ms),
        (chunks_ok, xfer_ms),
        sync_msgs,
        (reuse_hits, tun_streams),
    ) = tokio::join!(
        stress_stream_pipe(&link, udp_responder.listen_addr),
        stress_transfer_pipe(&h, &link, &dest_dir),
        stress_sync_pipe(&h, &client, &link),
        stress_tunnel_pipe(&link, echo_addr, &socks_hop, &http_hop),
    );
    let wall_ms = started.elapsed().as_secs_f64() * 1000.0;

    assert_eq!(fec_ok, fec_total);
    assert!(udp_p99_ms < 15);
    assert_eq!(chunks_ok, 32);
    assert_eq!(sync_msgs, 16);
    assert_eq!(reuse_hits, 5);
    assert_eq!(tun_streams, 8);
    assert!(echo_hits.load(Ordering::Relaxed) >= 9);

    eprintln!(
        "[wave82a] 4-pipe simultaneous stress PASS in {wall_ms:.1}ms | \
         stream FEC={fec_ok}/{fec_total} (100.0%) UDP_p99={udp_p99_ms}ms | \
         transfer 16+16={chunks_ok} chunks ({xfer_ms:.1}ms, 100% SHA-256) | \
         sync dual-circle={sync_msgs} msgs (0 leak, revoke fail-closed) | \
         tunnel multihop reuse_hits={reuse_hits} streams={tun_streams} idle_reap=ok"
    );

    socks_hop.task.abort();
    http_hop.task.abort();
    echo_task.abort();
    h.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
