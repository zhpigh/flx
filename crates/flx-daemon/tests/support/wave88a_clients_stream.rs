//! Wave 88A helpers for isolated daemon startup and `ori` / `mgo` L1 clients.

use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use flx_capture::{InMemorySysProxyDriver, ProxyEndpoint, ProxySnapshot};
use flx_daemon::link_core::{
    LinkCoreClient, StreamFecEncodeParams, StreamFecRecoverParams, StreamFecRecoverShard,
    StreamFeedbackParams, StreamOpenParams, StreamProbeParams, StreamRecvParams, StreamSendParams,
    TunnelOpenParams, open_tunnel_with, stream_fec_encode, stream_fec_recover, stream_feedback,
    stream_open, stream_probe, stream_recv, stream_send,
};
use flx_daemon::{
    DaemonConfig, DaemonHandle, decode_strict_base64, encode_standard_base64,
    start_daemon_with_sysproxy_driver,
};
use flx_i18n::ResponseCode;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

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

pub async fn echo_tcp(addr: &str, payload: &[u8]) {
    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(payload).await.unwrap();
    let mut got = vec![0u8; payload.len()];
    s.read_exact(&mut got).await.unwrap();
    assert_eq!(got, payload);
}

/// Client 1 (`ori`): `stream.*` on `Interactive` lane (`control_tunnel`) low-latency real-time flow.
pub async fn run_ori_client(link: LinkCoreClient) -> (String, u64, usize) {
    let open = stream_open(
        &link,
        &StreamOpenParams {
            peer_id: "peer-a1".into(),
            circle_id: Some("circle-alpha".into()),
            stream_id: Some("strm-ori-interactive".into()),
            owner_app: Some("ori".into()),
            ttl_secs: Some(600),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(open.code, ResponseCode::Ok, "{open:?}");

    let t0 = Instant::now();
    for seq in 1..=8u64 {
        let r = stream_send(
            &link,
            &StreamSendParams {
                stream_id: "strm-ori-interactive".into(),
                lane: "Interactive".into(),
                seq,
                payload_b64: encode_standard_base64(format!("ori-delta-{seq}").as_bytes()),
                max_age_ms: Some(30_000),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(r.code, ResponseCode::Ok, "{r:?}");
        assert_eq!(r.facts["lane"], json!("control_tunnel"));
    }
    let page = stream_recv(
        &link,
        &StreamRecvParams {
            stream_id: "strm-ori-interactive".into(),
            lane: Some("interactive".into()),
            limit: Some(8),
        },
    )
    .await;
    let rtt_ms = t0.elapsed().as_millis() as u64;
    assert_eq!(
        (page.code, &page.facts["count"]),
        (ResponseCode::Ok, &json!(8))
    );
    assert!(
        rtt_ms < 200,
        "ori interactive roundtrip too slow: {rtt_ms}ms"
    );

    // Queue 4 reliable Interactive control frames BEFORE wake/switch to verify 0-drop survival.
    for seq in 101..=104u64 {
        let r = stream_send(
            &link,
            &StreamSendParams {
                stream_id: "strm-ori-interactive".into(),
                lane: "Interactive".into(),
                seq,
                payload_b64: encode_standard_base64(format!("ori-ctrl-survive-{seq}").as_bytes()),
                max_age_ms: Some(30_000),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(r.code, ResponseCode::Ok, "{r:?}");
    }
    ("strm-ori-interactive".into(), rtt_ms, 4)
}

/// Client 2 (`mgo`): `stream.*` (`RealtimeAv` + GF(256) FEC 10% loss 100% recovery + UDP probe)
/// + SSH (`control_tunnel`) & RDP (`realtime_av`) `tunnel.*`.
pub async fn run_mgo_client(
    link: LinkCoreClient,
    echo_addr: SocketAddr,
    udp_target: SocketAddr,
) -> (String, String, String, usize, usize, u64) {
    let open = stream_open(
        &link,
        &StreamOpenParams {
            peer_id: "peer-a1".into(),
            circle_id: Some("circle-alpha".into()),
            stream_id: Some("strm-mgo-av".into()),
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

    for seq in 1..=6u64 {
        let r = stream_send(
            &link,
            &StreamSendParams {
                stream_id: "strm-mgo-av".into(),
                lane: "realtime_av".into(),
                seq,
                payload_b64: encode_standard_base64(format!("mgo-frame-{seq}").as_bytes()),
                max_age_ms: Some(15_000),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(r.code, ResponseCode::Ok);
    }
    for seq in 501..=503u64 {
        let r = stream_send(
            &link,
            &StreamSendParams {
                stream_id: "strm-mgo-av".into(),
                lane: "signaling".into(),
                seq,
                payload_b64: encode_standard_base64(format!("mgo-sig-survive-{seq}").as_bytes()),
                max_age_ms: Some(30_000),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(r.code, ResponseCode::Ok);
    }

    let fec_ok = run_mgo_fec_10pct_loss(&link).await;
    let p99_ms = run_mgo_udp_probe(&link, udp_target).await;
    let (ssh_addr, rdp_addr) = open_mgo_ssh_rdp_tunnels(&link, echo_addr).await;
    (
        "strm-mgo-av".into(),
        ssh_addr,
        rdp_addr,
        fec_ok,
        100,
        p99_ms,
    )
}

async fn run_mgo_fec_10pct_loss(link: &LinkCoreClient) -> usize {
    let fb = stream_feedback(
        link,
        &StreamFeedbackParams {
            stream_id: "strm-mgo-av".into(),
            rtt_ms: 95,
            jitter_ms: Some(22),
            loss_rate_bps: 1_000,
            acked_bytes: Some(300_000),
            window_ms: Some(1_000),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(fb.code, ResponseCode::Ok, "{fb:?}");
    assert!(fb.facts["abr"]["fec_redundancy_bps"].as_u64().unwrap() >= 2_500);

    let mut fec_ok = 0usize;
    for blk in 0..10usize {
        let orig: Vec<Vec<u8>> = (0..10usize)
            .map(|f| {
                (0..(80 + f * 13))
                    .map(|j| ((blk * 43 + f * 19 + j * 7) & 0xFF) as u8)
                    .collect()
            })
            .collect();
        let enc = stream_fec_encode(
            link,
            &StreamFecEncodeParams {
                stream_id: "strm-mgo-av".into(),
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
            link,
            &StreamFecRecoverParams {
                stream_id: "strm-mgo-av".into(),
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
    fec_ok
}

async fn run_mgo_udp_probe(link: &LinkCoreClient, udp_target: SocketAddr) -> u64 {
    let pr = stream_probe(
        link,
        &StreamProbeParams {
            stream_id: "strm-mgo-av".into(),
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
    let p99 = pr.facts["probe"]["p99_rtt_ms"].as_u64().unwrap();
    assert!(p99 < 15, "mgo UDP probe p99={p99}ms");
    p99
}

async fn open_mgo_ssh_rdp_tunnels(
    link: &LinkCoreClient,
    echo_addr: SocketAddr,
) -> (String, String) {
    let ssh = open_tunnel_with(
        link,
        &TunnelOpenParams {
            target_host: echo_addr.ip().to_string(),
            target_port: echo_addr.port(),
            via: Some("direct".into()),
            ttl_secs: Some(300),
            owner_app: Some("mgo".into()),
            qos_class: Some("control_tunnel".into()),
            reuse_key: Some("mgo-ssh-w88a".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(ssh.code, ResponseCode::Ok, "{ssh:?}");
    let ssh_addr = ssh.facts["listen_addr"].as_str().unwrap().to_string();
    echo_tcp(&ssh_addr, b"mgo-ssh-session-frame").await;

    let rdp = open_tunnel_with(
        link,
        &TunnelOpenParams {
            target_host: echo_addr.ip().to_string(),
            target_port: echo_addr.port(),
            via: Some("direct".into()),
            ttl_secs: Some(300),
            owner_app: Some("mgo".into()),
            qos_class: Some("realtime_av".into()),
            reuse_key: Some("mgo-rdp-w88a".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(rdp.code, ResponseCode::Ok, "{rdp:?}");
    let rdp_addr = rdp.facts["listen_addr"].as_str().unwrap().to_string();
    echo_tcp(&rdp_addr, b"mgo-rdp-frame-stream").await;
    (ssh_addr, rdp_addr)
}
