//! Wave 90B zero-mock helpers for concurrent `sen` multiplexed `reuse_key` long-lived tunnels
//! (SSH / DB multi-hop / OSS) and `mgo` real-time stream (`RealtimeAv` + FEC + UDP probe)
//! running simultaneously across live Wi-Fi <-> 5G `network.roam` events.

use std::collections::BTreeSet;
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use flx_capture::{InMemorySysProxyDriver, ProxyEndpoint, ProxySnapshot};
use flx_daemon::link_core::{
    LinkCoreClient, StreamFecEncodeParams, StreamFecRecoverParams, StreamFecRecoverShard,
    StreamFeedbackParams, StreamOpenParams, StreamProbeParams, StreamRecvParams, StreamSendParams,
    StreamStatusParams, TunnelOpenParams, open_tunnel_with, stream_fec_encode, stream_fec_recover,
    stream_feedback, stream_open, stream_probe, stream_recv, stream_send, stream_status,
};
use flx_daemon::{
    DaemonConfig, DaemonHandle, decode_strict_base64, encode_standard_base64,
    start_daemon_with_sysproxy_driver,
};
use flx_i18n::ResponseCode;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{oneshot, watch};
use tokio::task::JoinSet;

pub fn pre_flx_snapshot() -> ProxySnapshot {
    let ep = ProxyEndpoint {
        host: "127.0.0.1".into(),
        port: 7897,
        bypass: vec!["127.0.0.1".into(), "localhost".into()],
    };
    ProxySnapshot {
        http: Some(ep.clone()),
        https: Some(ep.clone()),
        socks: Some(ep),
        captured_at_ms: 1_700_000_000_000,
    }
}

pub async fn spawn_isolated_daemon_0600(
    dir: &Path,
    driver: Arc<InMemorySysProxyDriver>,
) -> (DaemonHandle, PathBuf, String) {
    let sock = dir.join("flx.sock");
    let tok_file = dir.join("flx.token");
    let h = start_daemon_with_sysproxy_driver(
        DaemonConfig {
            socket_path: sock.clone(),
            token_file: tok_file.clone(),
            profile_path: Some(dir.join("profile.json")),
            confirm_window: Duration::from_secs(10),
            token_ttl: Duration::from_secs(600),
            mixed_listen_addr: Some("127.0.0.1:0".parse().unwrap()),
        },
        driver,
    )
    .await
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::symlink_metadata(&sock).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "flx.sock must be 0600, got {mode:o}");
    }
    let tok = fs::read_to_string(&tok_file).unwrap().trim().to_string();
    (h, sock, tok)
}

/// Fire `concurrency` parallel `tunnel.open` RPCs with identical `reuse_key` and assert exact
/// deduplication: 1 allocated `tunnel_id` + `concurrency - 1` `reused == true` hits.
pub async fn open_shared_reuse_tunnel(
    link: &LinkCoreClient,
    params: &TunnelOpenParams,
    concurrency: usize,
) -> (String, String, usize) {
    let mut opens = JoinSet::new();
    for _ in 0..concurrency {
        let (l, p) = (link.clone(), params.clone());
        opens.spawn(async move { open_tunnel_with(&l, &p).await });
    }
    let mut ids = BTreeSet::new();
    let mut listen_addrs = BTreeSet::new();
    let mut reused_hits = 0usize;
    while let Some(res) = opens.join_next().await {
        let env = res.unwrap();
        assert_eq!(env.code, ResponseCode::Ok, "{env:?}");
        if env.facts["reused"] == json!(true) {
            reused_hits += 1;
        }
        assert!(
            env.facts["keepalive_secs"].as_u64().is_some(),
            "long-lived tunnel must have keepalive_secs enabled: {env:?}"
        );
        ids.insert(env.facts["tunnel_id"].as_str().unwrap().to_string());
        listen_addrs.insert(env.facts["listen_addr"].as_str().unwrap().to_string());
    }
    assert_eq!(ids.len(), 1, "reuse_key must deduplicate to 1 tunnel_id");
    assert_eq!(listen_addrs.len(), 1);
    assert_eq!(reused_hits, concurrency - 1);
    (
        ids.into_iter().next().unwrap(),
        listen_addrs.into_iter().next().unwrap(),
        reused_hits,
    )
}

/// Hold a single persistent TCP connection open across live `network.roam` events while
/// continuously streaming deterministic binary chunks and verifying 100% byte-exact echo.
pub async fn stream_persistent_tcp_across_roam(
    listen_addr: String,
    stream_seed: u64,
    pre_chunks: usize,
    post_chunks: usize,
    ready_tx: oneshot::Sender<()>,
    mut roam_done_rx: watch::Receiver<bool>,
) -> (usize, usize) {
    let mut stream = TcpStream::connect(&listen_addr).await.unwrap();
    stream.set_nodelay(true).unwrap();

    let mut total_chunks = 0usize;
    let mut total_bytes = 0usize;
    let chunk_size = 2_048usize;

    let pump_chunk = |idx: usize| -> Vec<u8> {
        (0..chunk_size)
            .map(|j| {
                ((stream_seed
                    .wrapping_mul(31)
                    .wrapping_add((idx as u64).wrapping_mul(17))
                    .wrapping_add((j as u64).wrapping_mul(13)))
                    & 0xFF) as u8
            })
            .collect()
    };

    for i in 0..pre_chunks {
        let payload = pump_chunk(i);
        stream.write_all(&payload).await.unwrap();
        let mut echoed = vec![0u8; payload.len()];
        stream.read_exact(&mut echoed).await.unwrap();
        assert_eq!(echoed, payload, "pre-roam byte mismatch on chunk {i}");
        total_chunks += 1;
        total_bytes += payload.len();
    }

    let _ = ready_tx.send(());

    // Keep actively streaming bytes WHILE network.roam transitions execute!
    let mut mid_idx = pre_chunks;
    while !*roam_done_rx.borrow() {
        let payload = pump_chunk(mid_idx);
        stream.write_all(&payload).await.unwrap();
        let mut echoed = vec![0u8; payload.len()];
        stream.read_exact(&mut echoed).await.unwrap();
        assert_eq!(echoed, payload, "mid-roam byte mismatch on chunk {mid_idx}");
        total_chunks += 1;
        total_bytes += payload.len();
        mid_idx += 1;
        tokio::select! {
            _ = roam_done_rx.changed() => {}
            _ = tokio::time::sleep(Duration::from_millis(8)) => {}
        }
    }

    for k in 0..post_chunks {
        let idx = mid_idx + k;
        let payload = pump_chunk(idx);
        stream.write_all(&payload).await.unwrap();
        let mut echoed = vec![0u8; payload.len()];
        stream.read_exact(&mut echoed).await.unwrap();
        assert_eq!(echoed, payload, "post-roam byte mismatch on chunk {idx}");
        total_chunks += 1;
        total_bytes += payload.len();
    }
    let _ = stream.shutdown().await;
    (total_chunks, total_bytes)
}

/// Run `mgo` real-time `datagram_hybrid` stream (`RealtimeAv` + 10% loss GF(256) FEC + real UDP
/// probe + signaling control frames) concurrently across live Wi-Fi <-> 5G `network.roam` events.
pub async fn run_mgo_stream_across_roam(
    link: LinkCoreClient,
    udp_target: SocketAddr,
    ready_tx: oneshot::Sender<()>,
    mut roam_done_rx: watch::Receiver<bool>,
) -> (String, usize, usize, u64, u64) {
    let sid = "strm-mgo-w90b".to_string();
    let open = stream_open(
        &link,
        &StreamOpenParams {
            peer_id: "peer-a1".into(),
            circle_id: Some("circle-alpha".into()),
            stream_id: Some(sid.clone()),
            transport_mode: Some("datagram_hybrid".into()),
            owner_app: Some("mgo".into()),
            ttl_secs: Some(600),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(
        (open.code, &open.facts["fec_enabled"]),
        (ResponseCode::Ok, &json!(true))
    );

    // 10% loss ABR feedback -> GF(256) FEC redundancy >= 25%.
    let fb = stream_feedback(
        &link,
        &StreamFeedbackParams {
            stream_id: sid.clone(),
            rtt_ms: 88,
            jitter_ms: Some(18),
            loss_rate_bps: 1_000,
            acked_bytes: Some(320_000),
            window_ms: Some(1_000),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(fb.code, ResponseCode::Ok, "{fb:?}");
    assert!(fb.facts["abr"]["fec_redundancy_bps"].as_u64().unwrap() >= 2_500);

    // 10 blocks x 10 frames (100 frames) with 10% deterministic loss -> 100.0% recovery.
    let mut fec_ok = 0usize;
    for blk in 0..10usize {
        let orig: Vec<Vec<u8>> = (0..10usize)
            .map(|f| {
                (0..(96 + f * 11))
                    .map(|j| ((blk * 37 + f * 19 + j * 5) & 0xFF) as u8)
                    .collect()
            })
            .collect();
        let enc = stream_fec_encode(
            &link,
            &StreamFecEncodeParams {
                stream_id: sid.clone(),
                frames_b64: orig.iter().map(|v| encode_standard_base64(v)).collect(),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(enc.code, ResponseCode::Ok, "{enc:?}");
        let k = enc.facts["data_shards"].as_u64().unwrap() as usize;
        let m = enc.facts["parity_shards"].as_u64().unwrap() as usize;
        let drop_idx = blk % k;
        let surviving: Vec<StreamFecRecoverShard> = enc.facts["shards"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| s["shard_index"].as_u64().unwrap() as usize != drop_idx)
            .map(|s| StreamFecRecoverShard {
                shard_index: s["shard_index"].as_u64().unwrap() as usize,
                payload_b64: s["payload_b64"].as_str().unwrap().to_string(),
                circle_mac: s["circle_mac"].as_str().unwrap().to_string(),
            })
            .collect();
        let rec = stream_fec_recover(
            &link,
            &StreamFecRecoverParams {
                stream_id: sid.clone(),
                block_id: enc.facts["block_id"].as_u64().unwrap(),
                data_shards: k,
                parity_shards: m,
                shards: surviving,
                sender_peer_id: Some(enc.facts["sender_peer_id"].as_str().unwrap().into()),
                direction: Some("outbound".into()),
                expires_at_ms: Some(enc.facts["expires_at_ms"].as_u64().unwrap()),
                max_age_ms: None,
            },
        )
        .await;
        assert_eq!(
            (rec.code, &rec.facts["recovered"]),
            (ResponseCode::Ok, &json!(true))
        );
        let got: Vec<Vec<u8>> = rec.facts["frames_b64"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| decode_strict_base64(v.as_str().unwrap()).unwrap())
            .collect();
        assert_eq!(got, orig);
        fec_ok += got.len();
    }

    // Real UDP loopback path probe (< 15ms p99).
    let pr = stream_probe(
        &link,
        &StreamProbeParams {
            stream_id: sid.clone(),
            target: udp_target.to_string(),
            count: Some(12),
            timeout_ms: Some(200),
            acked_bytes: Some(4_000_000),
            window_ms: Some(1_000),
            lan_available: Some(true),
            p2p_available: Some(true),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(pr.code, ResponseCode::Ok, "{pr:?}");
    let p99_ms = pr.facts["probe"]["p99_rtt_ms"].as_u64().unwrap();
    assert!(p99_ms < 15, "mgo UDP probe p99 >= 15ms: {p99_ms}ms");

    // Enqueue signaling control frames BEFORE roam so we prove 0-drop across roam.
    for seq in 1..=6u64 {
        let r = stream_send(
            &link,
            &StreamSendParams {
                stream_id: sid.clone(),
                lane: "signaling".into(),
                seq,
                payload_b64: encode_standard_base64(format!("mgo-ctrl-w90b-{seq}").as_bytes()),
                max_age_ms: Some(30_000),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(r.code, ResponseCode::Ok, "{r:?}");
    }

    let _ = ready_tx.send(());
    while !*roam_done_rx.borrow() {
        if roam_done_rx.changed().await.is_err() {
            break;
        }
    }

    let recv = stream_recv(
        &link,
        &StreamRecvParams {
            stream_id: sid.clone(),
            lane: Some("signaling".into()),
            limit: Some(16),
        },
    )
    .await;
    assert_eq!(
        (recv.code, &recv.facts["count"]),
        (ResponseCode::Ok, &json!(6))
    );
    let st = stream_status(
        &link,
        &StreamStatusParams {
            stream_id: Some(sid.clone()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(st.code, ResponseCode::Ok, "{st:?}");
    assert_eq!(st.facts["dropped_expired"], json!(0));
    let roam_epoch = st.facts["roam_epoch"].as_u64().unwrap();
    assert!(roam_epoch >= 2, "stream roam_epoch must advance: {st:?}");
    (sid, fec_ok, 100, p99_ms, roam_epoch)
}
