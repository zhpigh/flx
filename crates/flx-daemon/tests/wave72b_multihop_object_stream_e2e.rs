//! Wave 72B zero-mock real UDS + TCP + Disk E2E tests:
//! 1. `tunnel` `max_idle_secs` active idle reaping + kernel `SO_KEEPALIVE` + fresh `reuse_key`.
//! 2. `tunnel` real multi-hop TCP passthrough (SOCKS5 + HTTP CONNECT jump chains, 0 L7 parsing)
//!    + fail-closed SSRF / NAT64 / `.local` / >4 hops / loop negative matrix.
//! 3. `transfer_pipe` `object_stream` 16-concurrent out-of-order 4 MiB high-throughput transfer
//!    with real MB/s measurement, whole-file SHA-256 verification, `.flx-part.*` cleanup & `0600`.

#[path = "support/wave72b_helpers.rs"]
mod support;

use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use flx_daemon::link_core::{
    TransferAcceptParams, TransferOfferParams, TunnelOpenParams, close_tunnel, list_tunnels,
    open_tunnel_with, transfer_accept, transfer_chunk, transfer_offer, transfer_status,
};
use flx_daemon::{DEFAULT_PIPE_CHUNK_BYTES, OBJECT_STREAM_MAX_INFLIGHT_CHUNKS, sha256_hex};
use flx_i18n::ResponseCode;
use serde_json::json;
use support::{
    add_circle_peer, assert_invalid_multihop_ssrf_matrix, has_part_files, make_signed_chunk_params,
    spawn_daemon, spawn_real_echo_server, spawn_real_http_connect_hop, spawn_real_socks5_hop,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::task::JoinSet;

#[tokio::test]
async fn wave72b_tunnel_keepalive_idle_reap_and_reuse_key_freshness_e2e() {
    let (echo_addr, _echo_hits, echo_task) = spawn_real_echo_server().await;
    let (h, _client, link, dir) = spawn_daemon("idle-reap").await;
    h.runtime.tunnels.set_allow_loopback_for_test(true);
    h.runtime.tunnels.set_min_max_idle_secs_for_test(1);

    let req = TunnelOpenParams {
        target_host: "127.0.0.1".into(),
        target_port: echo_addr.port(),
        via: Some("direct".into()),
        ttl_secs: Some(300),
        owner_app: Some("sen".into()),
        qos_class: Some("database_long_lived".into()),
        keepalive_secs: Some(15),
        max_idle_secs: Some(1),
        reuse_key: Some("w72b-db-idle".into()),
        via_hops: Vec::new(),
    };
    let first = open_tunnel_with(&link, &req).await;
    assert_eq!(first.code, ResponseCode::Ok, "{first:?}");
    assert_eq!(first.facts["reused"], json!(false));
    assert_eq!(first.facts["keepalive_secs"], json!(15));
    assert_eq!(first.facts["max_idle_secs"], json!(1));
    let first_id = first.facts["tunnel_id"].as_str().unwrap().to_string();
    let first_listen = first.facts["listen_addr"].as_str().unwrap().to_string();
    let mut prev_activity = first.facts["last_activity_ms"].as_u64().unwrap();
    assert!(prev_activity > 0);

    // 1. Active traffic across > 1.3s keeps refreshing `last_activity_ms` and prevents idle reap.
    let mut tcp = TcpStream::connect(&first_listen).await.unwrap();
    for round in 0..4u8 {
        tokio::time::sleep(Duration::from_millis(350)).await;
        let msg = [0xA0u8 + round; 32];
        tcp.write_all(&msg).await.unwrap();
        let mut echoed = [0u8; 32];
        tcp.read_exact(&mut echoed).await.unwrap();
        assert_eq!(echoed, msg);
    }
    let active_list = list_tunnels(&link).await;
    assert_eq!(active_list.code, ResponseCode::Ok);
    assert_eq!(active_list.facts["count"], json!(1));
    assert_eq!(active_list.facts["idle_reaped"], json!(0));
    let cur_activity = active_list.facts["tunnels"][0]["last_activity_ms"]
        .as_u64()
        .unwrap();
    assert!(
        cur_activity > prev_activity,
        "expected last_activity_ms to advance: {prev_activity} -> {cur_activity}"
    );
    prev_activity = cur_activity;

    // Healthy live tunnel is reused via `reuse_key`.
    let reused = open_tunnel_with(&link, &req).await;
    assert_eq!(reused.code, ResponseCode::Ok, "{reused:?}");
    assert_eq!(reused.facts["reused"], json!(true));
    assert_eq!(reused.facts["tunnel_id"], json!(first_id));
    assert!(reused.facts["last_activity_ms"].as_u64().unwrap() >= prev_activity);

    // 2. Drop client connection and remain idle > max_idle_secs (1s) -> auto-reaped.
    drop(tcp);
    tokio::time::sleep(Duration::from_millis(1400)).await;

    let after_idle = list_tunnels(&link).await;
    assert_eq!(after_idle.code, ResponseCode::Ok, "{after_idle:?}");
    assert_eq!(after_idle.facts["count"], json!(0));
    assert_eq!(after_idle.facts["idle_reaped"], json!(1));
    assert!(
        TcpStream::connect(&first_listen).await.is_err(),
        "reaped listener must refuse new connections"
    );

    // 3. Reopening with the same `reuse_key` must allocate a brand-new tunnel (`reused == false`).
    let recreated = open_tunnel_with(&link, &req).await;
    assert_eq!(recreated.code, ResponseCode::Ok, "{recreated:?}");
    assert_eq!(recreated.facts["reused"], json!(false));
    let second_id = recreated.facts["tunnel_id"].as_str().unwrap().to_string();
    let second_listen = recreated.facts["listen_addr"].as_str().unwrap().to_string();
    assert_ne!(second_id, first_id);

    let mut tcp2 = TcpStream::connect(&second_listen).await.unwrap();
    tcp2.write_all(b"fresh-handle").await.unwrap();
    let mut got2 = [0u8; 12];
    tcp2.read_exact(&mut got2).await.unwrap();
    assert_eq!(&got2, b"fresh-handle");
    drop(tcp2);

    let _ = close_tunnel(&link, &second_id).await;
    echo_task.abort();
    h.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave72b_tunnel_real_multihop_passthrough_and_ssrf_negatives_e2e() {
    let (echo_addr, echo_hits, echo_task) = spawn_real_echo_server().await;
    let hop1 = spawn_real_socks5_hop(IpAddr::V4(Ipv4Addr::LOCALHOST)).await;
    let hop2 = spawn_real_socks5_hop(IpAddr::V6(Ipv6Addr::LOCALHOST)).await;
    let hop3_http = spawn_real_http_connect_hop(IpAddr::V4(Ipv4Addr::LOCALHOST)).await;

    let (h, _client, link, dir) = spawn_daemon("multihop").await;
    let _ = add_circle_peer(&h, "personal", "peer-home", "home", true).await;
    let work_fqdn = add_circle_peer(&h, "work", "peer-work", "jump", true).await;

    // 1. Default production fail-closed SSRF / NAT64 / .local / >4 hops / loop / cross-circle checks.
    assert!(!h.runtime.tunnels.allow_loopback_hops());
    assert_invalid_multihop_ssrf_matrix(&link, hop1.addr.port(), &work_fqdn).await;

    // 2. Enable explicit test loopback hop forwarding and verify real 2-hop SOCKS5 chain:
    //    client -> flx tunnel -> hop1 (localhost:p1) -> hop2 ([::1]:p2) -> echo (127.0.0.1:pe).
    h.runtime.tunnels.set_allow_loopback_for_test(true);
    h.runtime.tunnels.set_allow_loopback_hops_for_test(true);

    let hop1_spec = format!("localhost:{}", hop1.addr.port());
    let hop2_spec = format!("[::1]:{}", hop2.addr.port());
    let chained = open_tunnel_with(
        &link,
        &TunnelOpenParams {
            target_host: "127.0.0.1".into(),
            target_port: echo_addr.port(),
            via: Some("direct".into()),
            ttl_secs: Some(300),
            owner_app: Some("sen".into()),
            qos_class: Some("database_long_lived".into()),
            via_hops: vec![hop1_spec.clone(), hop2_spec.clone()],
            ..Default::default()
        },
    )
    .await;
    assert_eq!(chained.code, ResponseCode::Ok, "{chained:?}");
    assert_eq!(chained.facts["via_hops"], json!([hop1_spec, hop2_spec]));
    let chained_id = chained.facts["tunnel_id"].as_str().unwrap().to_string();
    let chained_listen = chained.facts["listen_addr"].as_str().unwrap().to_string();

    // Send raw non-HTTP binary bytes (0..=255 repeated) to verify zero L7 protocol parsing.
    let payload: Vec<u8> = (0..8192usize).map(|i| (i & 0xFF) as u8).collect();
    let mut s = TcpStream::connect(&chained_listen).await.unwrap();
    s.write_all(&payload).await.unwrap();
    let mut echoed = vec![0u8; payload.len()];
    s.read_exact(&mut echoed).await.unwrap();
    assert_eq!(echoed, payload);
    drop(s);

    assert_eq!(hop1.hits.load(Ordering::Relaxed), 1);
    assert_eq!(hop2.hits.load(Ordering::Relaxed), 1);
    assert_eq!(echo_hits.load(Ordering::Relaxed), 1);
    assert_eq!(
        hop1.forwarded_targets.lock().unwrap().as_slice(),
        &[hop2.addr.to_string()]
    );
    assert_eq!(
        hop2.forwarded_targets.lock().unwrap().as_slice(),
        &[echo_addr.to_string()]
    );

    let list_after = list_tunnels(&link).await;
    let item = &list_after.facts["tunnels"][0];
    assert!(item["bytes_tx"].as_u64().unwrap() >= payload.len() as u64);
    assert!(item["bytes_rx"].as_u64().unwrap() >= payload.len() as u64);

    // 3. Verify plain `host:port` automatic fallback to HTTP CONNECT hop.
    let http_hop_spec = format!("localhost:{}", hop3_http.addr.port());
    let http_tun = open_tunnel_with(
        &link,
        &TunnelOpenParams {
            target_host: "127.0.0.1".into(),
            target_port: echo_addr.port(),
            via: Some("direct".into()),
            ttl_secs: Some(300),
            owner_app: Some("sen".into()),
            via_hops: vec![http_hop_spec],
            ..Default::default()
        },
    )
    .await;
    assert_eq!(http_tun.code, ResponseCode::Ok, "{http_tun:?}");
    let http_id = http_tun.facts["tunnel_id"].as_str().unwrap().to_string();
    let http_listen = http_tun.facts["listen_addr"].as_str().unwrap().to_string();
    let mut hs = TcpStream::connect(&http_listen).await.unwrap();
    let bin_msg = [0x00u8, 0xFF, 0x13, 0x37, 0xFE, 0xED, 0xFA, 0xCE];
    hs.write_all(&bin_msg).await.unwrap();
    let mut hgot = [0u8; 8];
    hs.read_exact(&mut hgot).await.unwrap();
    assert_eq!(hgot, bin_msg);
    drop(hs);

    assert_eq!(hop3_http.hits.load(Ordering::Relaxed), 1);
    assert_eq!(echo_hits.load(Ordering::Relaxed), 2);
    assert_eq!(
        hop3_http.forwarded_targets.lock().unwrap().as_slice(),
        &[echo_addr.to_string()]
    );

    let _ = close_tunnel(&link, &chained_id).await;
    let _ = close_tunnel(&link, &http_id).await;
    hop1.task.abort();
    hop2.task.abort();
    hop3_http.task.abort();
    echo_task.abort();
    h.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn wave72b_transfer_pipe_object_stream_16_concurrent_4mib_throughput_e2e() {
    let (h, _client, link, dir) = spawn_daemon("objstream-4m").await;
    let local_peer = h.runtime.mesh.read().await.identity().node_id().to_string();
    let _ = add_circle_peer(&h, "personal", "peer-oss", "oss-node", true).await;

    let dest_dir = dir.join("dest");
    fs::create_dir_all(&dest_dir).unwrap();

    // 4 MiB payload = 16 chunks * 256 KiB (DEFAULT_PIPE_CHUNK_BYTES).
    let chunk_size = DEFAULT_PIPE_CHUNK_BYTES as usize;
    let total_chunks = OBJECT_STREAM_MAX_INFLIGHT_CHUNKS;
    assert_eq!(total_chunks, 16);
    let total_bytes = chunk_size * total_chunks;
    assert_eq!(total_bytes, 4 * 1024 * 1024);

    let payload: Vec<u8> = (0..total_bytes)
        .map(|i| (((i * 73) ^ (i >> 5) ^ (i >> 11)) & 0xFF) as u8)
        .collect();
    let expected_sha = sha256_hex(&payload);

    let offer = transfer_offer(
        &link,
        &TransferOfferParams {
            peer_id: "peer-oss".into(),
            file_name: Some("blob-4mib.bin".into()),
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
    assert_eq!(offer.facts["qos_class"], json!("object_stream"));
    assert_eq!(offer.facts["max_inflight_chunks"], json!(16));
    assert_eq!(offer.facts["total_chunks"], json!(16));
    let tid = offer.facts["transfer_id"].as_str().unwrap().to_string();
    let exp = offer.facts["expires_at_ms"].as_u64().unwrap();

    let acc = transfer_accept(
        &link,
        &TransferAcceptParams {
            transfer_id: tid.clone(),
            dest_dir: dest_dir.to_str().unwrap().into(),
            overwrite: Some(false),
            circle_mac: Some(offer.facts["circle_mac"].as_str().unwrap().into()),
        },
    )
    .await;
    assert_eq!(acc.code, ResponseCode::Ok, "{acc:?}");
    assert_eq!(acc.facts["state"], json!("active"));
    assert!(has_part_files(&dest_dir));

    // Pre-sign all 16 chunks and submit ALL 16 simultaneously in deterministic out-of-order burst.
    let order: [u32; 16] = [11, 3, 15, 0, 7, 14, 2, 9, 13, 5, 1, 10, 6, 12, 4, 8];
    let mut signed = Vec::with_capacity(16);
    for idx in order {
        let start = (idx as usize) * chunk_size;
        let params = make_signed_chunk_params(
            &h,
            ("personal", &tid, &local_peer),
            idx,
            start as u64,
            &payload[start..start + chunk_size],
            exp,
        )
        .await;
        signed.push(params);
    }

    let started = Instant::now();
    let mut tasks = JoinSet::new();
    for params in signed {
        let link_c = link.clone();
        tasks.spawn(async move { transfer_chunk(&link_c, &params).await });
    }
    let mut completed_winners = 0usize;
    while let Some(joined) = tasks.join_next().await {
        let receipt = joined.unwrap();
        assert_eq!(receipt.code, ResponseCode::Ok, "{receipt:?}");
        if receipt.facts["completed"] == json!(true) {
            completed_winners += 1;
            assert_eq!(receipt.facts["state"], json!("completed"));
            assert_eq!(receipt.facts["final_file_name"], json!("blob-4mib.bin"));
        }
    }
    let elapsed = started.elapsed();
    assert_eq!(completed_winners, 1);

    let throughput_mbs = (total_bytes as f64 / (1024.0 * 1024.0)) / elapsed.as_secs_f64().max(1e-6);
    eprintln!(
        "[wave72b] object_stream 16-concurrent 4 MiB E2E completed in {:.2} ms ({:.2} MB/s)",
        elapsed.as_secs_f64() * 1000.0,
        throughput_mbs
    );
    assert!(throughput_mbs > 0.0);

    // Assert zero leftover `.flx-part.*`, exact SHA-256, exact bytes, and `0600` file permissions.
    assert!(
        !has_part_files(&dest_dir),
        ".flx-part.* must be completely removed after publish"
    );
    let final_path = dest_dir.join("blob-4mib.bin");
    let written = fs::read(&final_path).unwrap();
    assert_eq!(written.len(), total_bytes);
    assert_eq!(sha256_hex(&written), expected_sha);
    assert_eq!(written, payload);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::symlink_metadata(&final_path)
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "published file must keep 0600 permissions");
    }

    let st = transfer_status(&link, Some(&tid)).await;
    assert_eq!(st.code, ResponseCode::Ok);
    assert_eq!(st.facts["state"], json!("completed"));
    assert_eq!(st.facts["received_bytes"], json!(total_bytes as u64));
    assert_eq!(st.facts["progress_bps"], json!(10_000));

    h.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}
