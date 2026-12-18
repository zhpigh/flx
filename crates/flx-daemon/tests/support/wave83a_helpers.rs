//! Shared helpers for Wave 83A zero-mock ecosystem multi-tunnel, failover, and rollback E2E.

use std::fs;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use flx_capture::{InMemorySysProxyDriver, ProxyEndpoint, ProxySnapshot};
use flx_daemon::link_core::{
    LinkCoreClient, StreamOpenParams, StreamRecvParams, StreamSendParams, SyncAckParams,
    SyncRecvParams, SyncSendParams, TunnelOpenParams, open_tunnel_with, stream_open, stream_recv,
    stream_send, sync_ack, sync_recv, sync_send,
};
use flx_daemon::{
    DaemonClient, DaemonConfig, DaemonHandle, encode_standard_base64,
    start_daemon_with_sysproxy_driver,
};
use flx_i18n::ResponseCode;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::support::{auth_sync_mac, ingest_sync, mk_sync_env};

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

pub async fn spawn_isolated_daemon(
    dir: &Path,
    driver: Arc<InMemorySysProxyDriver>,
) -> (DaemonHandle, DaemonClient, LinkCoreClient) {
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
    let tok = fs::read_to_string(&tok_file).unwrap().trim().to_string();
    let client = DaemonClient::new(&sock, tok.clone(), Some("en".into()));
    let link = LinkCoreClient::new(&sock, tok, Some("en".into()));
    (h, client, link)
}

pub async fn echo_roundtrip(listen_addr: &str, payload: &[u8]) {
    let mut s = TcpStream::connect(listen_addr).await.unwrap();
    s.write_all(payload).await.unwrap();
    let mut buf = vec![0u8; payload.len()];
    s.read_exact(&mut buf).await.unwrap();
    assert_eq!(buf, payload);
}

pub async fn spawn_sub_http_server(body: String) -> (SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let mut req_buf = [0u8; 1024];
            let _ = s.read(&mut req_buf).await;
            let _ = s.write_all(resp.as_bytes()).await;
            let _ = s.shutdown().await;
        }
    });
    (addr, task)
}

pub async fn run_four_ecosystem_clients(
    h: &DaemonHandle,
    link: &LinkCoreClient,
    echo_addr: SocketAddr,
    socks_addr: SocketAddr,
    http_addr: SocketAddr,
) {
    let mgo_task = async {
        let av = open_tunnel_with(
            link,
            &TunnelOpenParams {
                target_host: echo_addr.ip().to_string(),
                target_port: echo_addr.port(),
                via: Some("direct".into()),
                ttl_secs: Some(300),
                owner_app: Some("mgo".into()),
                qos_class: Some("realtime_av".into()),
                reuse_key: Some("mgo-av-live".into()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(av.code, ResponseCode::Ok, "{av:?}");
        let ssh = open_tunnel_with(
            link,
            &TunnelOpenParams {
                target_host: echo_addr.ip().to_string(),
                target_port: echo_addr.port(),
                via: Some("direct".into()),
                ttl_secs: Some(300),
                owner_app: Some("mgo".into()),
                qos_class: Some("control_tunnel".into()),
                reuse_key: Some("mgo-ssh-ctl".into()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(ssh.code, ResponseCode::Ok, "{ssh:?}");
        echo_roundtrip(
            av.facts["listen_addr"].as_str().unwrap(),
            b"mgo-av-frame-001",
        )
        .await;
        echo_roundtrip(
            ssh.facts["listen_addr"].as_str().unwrap(),
            b"mgo-ssh-pkt-002",
        )
        .await;
    };

    let sen_task = async {
        let spec = TunnelOpenParams {
            target_host: echo_addr.ip().to_string(),
            target_port: echo_addr.port(),
            via: Some("direct".into()),
            ttl_secs: Some(300),
            owner_app: Some("sen".into()),
            qos_class: Some("database_long_lived".into()),
            keepalive_secs: Some(30),
            max_idle_secs: Some(300),
            reuse_key: Some("sen-db-prod".into()),
            via_hops: vec![
                format!("socks5://{socks_addr}"),
                format!("http://{http_addr}"),
            ],
        };
        let first = open_tunnel_with(link, &spec).await;
        assert_eq!(first.code, ResponseCode::Ok, "{first:?}");
        let second = open_tunnel_with(link, &spec).await;
        assert_eq!(second.code, ResponseCode::Ok, "{second:?}");
        assert_eq!(second.facts["reused"], json!(true));
        assert_eq!(first.facts["tunnel_id"], second.facts["tunnel_id"]);
        echo_roundtrip(
            first.facts["listen_addr"].as_str().unwrap(),
            b"sen-sql-query-003",
        )
        .await;
    };

    let emo_task = async {
        let ct = encode_standard_base64(b"emo-e2ee-circle-secret-payload-xyz");
        let sent = sync_send(
            link,
            &SyncSendParams {
                topic: "emo.people.v1".into(),
                circle_id: Some("personal".into()),
                target_peer_id: Some("peer-emo-1".into()),
                msg_id: "emo-msg-1".into(),
                ciphertext_b64: ct.clone(),
                ttl_sec: Some(300),
                require_online: Some(true),
            },
        )
        .await;
        assert_eq!(sent.code, ResponseCode::Ok, "{sent:?}");
        let mut env = mk_sync_env(
            "personal",
            "emo.people.v1",
            "peer-emo-1",
            "emo-in-1",
            1,
            &ct,
        );
        env.circle_mac = Some(auth_sync_mac(h, "personal", &env).await);
        assert!(ingest_sync(h, env).await.is_ok());
        let recvd = sync_recv(
            link,
            &SyncRecvParams {
                topic: "emo.people.v1".into(),
                circle_id: Some("personal".into()),
                limit: Some(10),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(recvd.facts["count"], json!(1));
        assert_eq!(
            sync_ack(
                link,
                &SyncAckParams {
                    topic: "emo.people.v1".into(),
                    circle_id: Some("personal".into()),
                    up_to_seq: Some(1),
                    msg_ids: Vec::new(),
                },
            )
            .await
            .code,
            ResponseCode::Ok
        );
    };

    let ori_task = async {
        let opened = stream_open(
            link,
            &StreamOpenParams {
                peer_id: "peer-ori-1".into(),
                circle_id: Some("personal".into()),
                owner_app: Some("ori".into()),
                ttl_secs: Some(300),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(opened.code, ResponseCode::Ok, "{opened:?}");
        let sid = opened.facts["stream_id"].as_str().unwrap().to_string();
        let sent = stream_send(
            link,
            &StreamSendParams {
                stream_id: sid.clone(),
                lane: "control_tunnel".into(),
                seq: 1,
                payload_b64: encode_standard_base64(b"ori-interactive-delta"),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(sent.code, ResponseCode::Ok, "{sent:?}");
        assert_eq!(
            stream_recv(
                link,
                &StreamRecvParams {
                    stream_id: sid,
                    lane: None,
                    limit: Some(4),
                },
            )
            .await
            .code,
            ResponseCode::Ok
        );
    };

    tokio::join!(mgo_task, sen_task, emo_task, ori_task);
}
