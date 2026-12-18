//! Shared harness and negative security control assertions for Wave 71 E2E tests.

use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::Actor;
use flx_daemon::link_core::{
    LinkCoreClient, StreamOpenParams, TunnelOpenParams, open_tunnel_with, stream_open,
};
use flx_daemon::{
    DaemonClient, DaemonConfig, DaemonHandle, MAX_TUNNEL_HOPS, sha256_hex, start_daemon,
};
use flx_i18n::{MessageKey, ResponseCode};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

pub fn unique_tmp_dir(tag: &str) -> PathBuf {
    let dir = PathBuf::from(format!(
        "/tmp/flx-w71-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

pub async fn spawn_daemon(tag: &str) -> (DaemonHandle, DaemonClient, LinkCoreClient, PathBuf) {
    let dir = unique_tmp_dir(tag);
    let sock = dir.join("flx.sock");
    let tok_file = dir.join("flx.token");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok_file.clone(),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(10),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let token = fs::read_to_string(&tok_file).unwrap().trim().to_string();
    let client = DaemonClient::new(&sock, token.clone(), Some("en".into()));
    let link = LinkCoreClient::new(&sock, token, Some("en".into()));
    (handle, client, link, dir)
}

pub async fn add_circle_peer(
    h: &DaemonHandle,
    circle_id: &str,
    peer_id: &str,
    device_name: &str,
    online: bool,
) -> String {
    let owner = Actor::Human("owner".into());
    let mut c = h.runtime.wave31.circles.write().await;
    if c.get_circle(circle_id).is_none() {
        c.create_circle(circle_id, circle_id, &owner).unwrap();
    }
    let peer = c.add_peer(circle_id, peer_id, device_name, &owner).unwrap();
    if !online {
        c.disconnect_peer(circle_id, peer_id, &owner).unwrap();
    }
    peer.fqdn
}

pub async fn spawn_real_echo_server() -> (SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                while let Ok(n) = s.read(&mut buf).await {
                    if n == 0 || s.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    (addr, task)
}

pub async fn run_negative_security_matrix() {
    let (h, client, link, dir) = spawn_daemon("neg-sec").await;
    let _ = add_circle_peer(&h, "personal", "peer-sec", "sec", true).await;

    let open = stream_open(
        &link,
        &StreamOpenParams {
            peer_id: "peer-sec".into(),
            stream_id: Some("strm-sec-1".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(open.code, ResponseCode::Ok);

    // 1. Unknown fields rejected fail-closed.
    for (method, params) in [
        (
            "stream.feedback",
            json!({ "stream_id": "strm-sec-1", "rtt_ms": 10, "loss_rate_bps": 0, "sneaky": 1 }),
        ),
        (
            "tunnel.open",
            json!({ "target": "198.51.100.10:443", "unknown_hop_flag": true }),
        ),
        (
            "transfer.offer",
            json!({
                "peer_id": "peer-sec",
                "file_name": "a.bin",
                "total_bytes": 64,
                "file_sha256": sha256_hex(b"a"),
                "bogus_key": 1
            }),
        ),
    ] {
        let r = client.call(method, params).await;
        assert_eq!(r.code, ResponseCode::InvalidArgument, "{method} {r:?}");
    }

    // 2. untrusted_external rejected fail-closed with UNAUTHORIZED.
    for (method, params) in [
        (
            "stream.feedback",
            json!({ "stream_id": "strm-sec-1", "rtt_ms": 10, "loss_rate_bps": 0, "trust": "untrusted_external" }),
        ),
        (
            "tunnel.open",
            json!({ "target": "198.51.100.10:443", "qos_class": "database_long_lived", "trust": "untrusted_external" }),
        ),
        (
            "transfer.offer",
            json!({
                "peer_id": "peer-sec",
                "file_name": "a.bin",
                "total_bytes": 64,
                "file_sha256": sha256_hex(b"a"),
                "qos_class": "object_stream",
                "trust": "untrusted_external"
            }),
        ),
    ] {
        let r = client.call(method, params).await;
        assert_eq!(r.code, ResponseCode::Unauthorized, "{method} {r:?}");
    }

    // 3. Out-of-bounds loss_rate_bps > 10000, keepalive_secs, max_idle_secs, invalid transport_mode.
    for (method, params) in [
        (
            "stream.feedback",
            json!({ "stream_id": "strm-sec-1", "rtt_ms": 10, "loss_rate_bps": 10_001 }),
        ),
        (
            "stream.open",
            json!({ "peer_id": "peer-sec", "transport_mode": "raw_udp_magic" }),
        ),
        (
            "tunnel.open",
            json!({ "target": "198.51.100.10:443", "keepalive_secs": 2 }),
        ),
        (
            "tunnel.open",
            json!({ "target": "198.51.100.10:443", "max_idle_secs": 10 }),
        ),
    ] {
        let r = client.call(method, params).await;
        assert_eq!(r.code, ResponseCode::InvalidArgument, "{method} {r:?}");
    }

    // 4. Revoked peer immediately rejects subsequent stream.feedback.
    let _ = h.runtime.stream_pipe.revoke_peer("peer-sec").await;
    let rev = client
        .call(
            "stream.feedback",
            json!({ "stream_id": "strm-sec-1", "rtt_ms": 10, "loss_rate_bps": 0 }),
        )
        .await;
    assert_eq!(rev.code, ResponseCode::Unauthorized, "{rev:?}");

    h.shutdown().await;
    let _ = fs::remove_dir_all(&dir);
}

pub async fn assert_invalid_multihop_matrix(
    link: &LinkCoreClient,
    work_fqdn: &str,
    offline_fqdn: &str,
) {
    assert_eq!(MAX_TUNNEL_HOPS, 4);
    let work_hop = format!("{work_fqdn}:22");
    let off_hop = format!("{offline_fqdn}:22");
    for (hops, expect_ssrf) in [
        (
            vec![
                "198.51.100.1:22",
                "198.51.100.2:22",
                "198.51.100.3:22",
                "198.51.100.4:22",
                "198.51.100.5:22",
            ],
            false,
        ),
        (vec!["127.0.0.1:22"], true),
        (vec!["[64:ff9b::c000:201]:22"], true),
        (vec!["0x7f000001:22"], false),
        (vec!["jump.local:22"], true),
        (vec![work_hop.as_str()], true),
        (vec![off_hop.as_str()], true),
        (vec!["198.51.100.1:22", "198.51.100.1:2222"], false),
        (vec!["198.51.100.50:5432"], false),
    ] {
        let resp = open_tunnel_with(
            link,
            &TunnelOpenParams {
                target_host: "198.51.100.50".into(),
                target_port: 5432,
                via: Some("circle:personal".into()),
                owner_app: Some("sen".into()),
                via_hops: hops.iter().map(|s| (*s).to_string()).collect(),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(
            resp.code,
            ResponseCode::InvalidArgument,
            "hops={hops:?} resp={resp:?}"
        );
        if expect_ssrf {
            assert_eq!(
                resp.message_key,
                MessageKey::ErrSubSsrfBlocked,
                "expected SSRF block for hops={hops:?}, got {resp:?}"
            );
        }
    }
}
