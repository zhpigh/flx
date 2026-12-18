//! Shared zero-mock fixtures for Wave 60 E2E tests.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use flx_core::{
    Actor, OutagePolicy, OutboundGroupSpec, OutboundGroupStrategy, OutboundNode, OutboundProtocol,
};
use flx_daemon::link_core::{ConnListParams, LinkCoreClient, conn_close, conn_list};
use flx_daemon::{ConnOpenSpec, DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub fn unique_tmp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "flx-w60-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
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
    let token = std::fs::read_to_string(&tok_file)
        .unwrap()
        .trim()
        .to_string();
    let client = DaemonClient::new(&sock, token.clone(), Some("en".into()));
    let link = LinkCoreClient::new(&sock, token, Some("en".into()));
    (handle, client, link, dir)
}

pub async fn spawn_real_echo_server() -> (SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                while let Ok(n) = stream.read(&mut buf).await {
                    if n == 0 || stream.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    (addr, task)
}

pub fn make_spec(
    host: &str,
    outbound: &str,
    rule_type: &str,
    circle_id: Option<&str>,
) -> ConnOpenSpec {
    ConnOpenSpec {
        network: "tcp".to_string(),
        host: host.to_string(),
        port: 443,
        rule_type: rule_type.to_string(),
        rule_payload: host.to_string(),
        group: Some("auto-jp".to_string()),
        outbound: outbound.to_string(),
        circle_id: circle_id.map(str::to_string),
    }
}

pub async fn seed_roam_circles_and_strict_group(handle: &DaemonHandle) -> OutboundNode {
    let human = Actor::Human("owner".into());
    {
        let mut circles = handle.runtime.wave31.circles.write().await;
        circles.create_circle("work", "Work", &human).unwrap();
        circles.create_circle("family", "Family", &human).unwrap();
        circles
            .add_peer("work", "peer-work-ok", "laptop", &human)
            .unwrap();
        circles
            .add_peer("work", "peer-work-revoked", "old-phone", &human)
            .unwrap();
        circles
            .add_peer("family", "peer-fam-ok", "tablet", &human)
            .unwrap();
    }
    let _ = handle
        .runtime
        .sync_pipe
        .revoke_peer("peer-work-revoked")
        .await;
    let us_quic = OutboundNode::new(
        "us-quic",
        OutboundProtocol::Hysteria2,
        "203.0.113.10",
        443,
        None,
        BTreeMap::new(),
    );
    let _ = handle
        .control_plane
        .import_nodes(&human, vec![us_quic.clone()], "w60-roam")
        .await;
    {
        let mut groups = handle.runtime.wave31.groups.write().await;
        groups
            .upsert_group(OutboundGroupSpec {
                group_id: "sg-strict".into(),
                name: "SG Strict".into(),
                enabled: true,
                node_ids: vec!["sg-missing".into()],
                strategy: OutboundGroupStrategy::Fastest,
                outage_policy: OutagePolicy::StrictHold,
                bindings: Vec::new(),
            })
            .unwrap();
    }
    us_quic
}

pub async fn assert_isolated_proxy_conn_tracked_and_cancelled(
    client: &DaemonClient,
    link: &LinkCoreClient,
    echo_addr: SocketAddr,
) {
    let created = client
        .call(
            "isolated_proxy.create",
            json!({ "outbound": "direct", "ttl_secs": 30, "actor_kind": "human", "actor_id": "owner" }),
        )
        .await;
    assert_eq!(created.code, ResponseCode::Ok, "{created:?}");
    let listen = created.facts["proxy"]["listen_addr"]
        .as_str()
        .unwrap()
        .to_string();

    let mut proxy = TcpStream::connect(&listen).await.unwrap();
    let req = format!(
        "CONNECT 127.0.0.1:{} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n",
        echo_addr.port(),
        echo_addr.port()
    );
    proxy.write_all(req.as_bytes()).await.unwrap();
    let mut hdr = vec![0u8; 64];
    let n = proxy.read(&mut hdr).await.unwrap();
    assert!(String::from_utf8_lossy(&hdr[..n]).contains("200 Connection Established"));

    proxy.write_all(b"iso-proxy-ping").await.unwrap();
    let mut pong = [0u8; 14];
    proxy.read_exact(&mut pong).await.unwrap();
    assert_eq!(&pong, b"iso-proxy-ping");

    let active = conn_list(
        link,
        &ConnListParams {
            rule_type: Some("ISOLATED_PROXY".into()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(active.code, ResponseCode::Ok);
    assert_eq!(active.facts["count"], 1);
    let iso_id = active.facts["connections"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        active.facts["connections"][0]["upload_bytes"]
            .as_u64()
            .unwrap()
            >= 14
    );
    assert!(
        active.facts["connections"][0]["download_bytes"]
            .as_u64()
            .unwrap()
            >= 14
    );

    let closed = conn_close(link, &iso_id).await;
    assert_eq!(closed.code, ResponseCode::Ok);
    assert_eq!(closed.facts["closed"], true);
    let mut eof_buf = [0u8; 4];
    let eof = tokio::time::timeout(Duration::from_secs(2), proxy.read(&mut eof_buf))
        .await
        .expect("isolated proxy stream must abort after conn.close");
    assert!(matches!(eof, Ok(0) | Err(_)), "{eof:?}");
}
