use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use flx_core::{Actor, OutboundNode, OutboundProtocol};
use flx_daemon::link_core::LinkCoreClient;
use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use flx_i18n::ResponseCode;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Debug, Clone)]
pub struct HttpSubReply {
    pub status_line: String,
    pub extra_headers: String,
    pub body: String,
}

impl HttpSubReply {
    pub fn ok_yaml(body: &str) -> Self {
        Self {
            status_line: "HTTP/1.1 200 OK".to_string(),
            extra_headers: "Content-Type: text/yaml\r\n".to_string(),
            body: body.to_string(),
        }
    }

    pub fn status_only(status_line: &str, body: &str) -> Self {
        Self {
            status_line: status_line.to_string(),
            extra_headers: "Content-Type: text/plain\r\n".to_string(),
            body: body.to_string(),
        }
    }

    pub fn redirect(location: &str) -> Self {
        Self {
            status_line: "HTTP/1.1 302 Found".to_string(),
            extra_headers: format!("Location: {location}\r\n"),
            body: String::new(),
        }
    }
}

pub fn make_node(name: &str, protocol: OutboundProtocol, group: &str) -> OutboundNode {
    OutboundNode {
        name: name.to_string(),
        protocol,
        server: "198.51.100.20".to_string(),
        port: 443,
        credential_ref: Some("demo-pass".to_string()),
        group: Some(group.to_string()),
        transport_options: BTreeMap::new(),
        last_rtt_ms: None,
    }
}

pub async fn spawn_w74_daemon(tag: &str) -> (PathBuf, DaemonHandle, DaemonClient, LinkCoreClient) {
    let dir = std::env::temp_dir().join(format!("flx-w74-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sock = dir.join("flx.sock");
    let tok_file = dir.join("flx.token");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok_file.clone(),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(5),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: None,
    })
    .await
    .unwrap();
    let client = DaemonClient::new(&sock, handle.token.clone(), Some("en".to_string()));
    let link = LinkCoreClient::from_token_file(&sock, &tok_file, Some("en".to_string())).unwrap();
    (dir, handle, client, link)
}

pub async fn spawn_mutable_sub_server(
    initial: HttpSubReply,
) -> (SocketAddr, Arc<Mutex<HttpSubReply>>) {
    let state = Arc::new(Mutex::new(initial));
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let bg = Arc::clone(&state);
    tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let reply = bg.lock().unwrap().clone();
            tokio::spawn(async move {
                let mut req = [0u8; 2048];
                let _ = sock.read(&mut req).await;
                let resp = format!(
                    "{}\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                    reply.status_line,
                    reply.extra_headers,
                    reply.body.len(),
                    reply.body
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });
    (addr, state)
}

pub async fn seed_failover_pool(handle: &DaemonHandle, client: &DaemonClient) {
    let actor = Actor::Human("w74-test".into());
    handle
        .control_plane
        .import_nodes(
            &actor,
            vec![
                make_node("hk-dead", OutboundProtocol::Shadowsocks, "pool-hk"),
                make_node("hk-slow", OutboundProtocol::Trojan, "pool-hk"),
                make_node("hk-fast", OutboundProtocol::Vless, "pool-hk"),
                make_node("hk-snell", OutboundProtocol::Snell, "pool-hk"),
                make_node("us-outside", OutboundProtocol::Shadowsocks, "pool-us"),
            ],
            "seed wave74 failover nodes",
        )
        .await;
    let grp = client
        .call(
            "group.upsert",
            json!({
                "group_id": "pool-hk",
                "name": "HK Strict Pool",
                "enabled": true,
                "node_ids": ["hk-dead", "hk-slow", "hk-fast", "hk-snell"],
                "strategy": "fastest",
                "outage_policy": "strict_hold",
                "actor_kind": "human"
            }),
        )
        .await;
    assert_eq!(grp.code, ResponseCode::Ok, "{grp:?}");
    let sel = client
        .call(
            "node.select",
            json!({ "outbound": "hk-dead", "actor_kind": "human" }),
        )
        .await;
    assert_eq!(sel.code, ResponseCode::Ok);
}

pub async fn assert_wave74_negative_matrix(client: &DaemonClient) {
    for (method, valid_base) in [
        ("sub.schedule_set", json!({ "sub_id": "x" })),
        ("sub.schedule_status", json!({})),
        ("sub.schedule_tick", json!({})),
        ("health.failover_status", json!({})),
        ("health.evaluate_failover", json!({})),
    ] {
        let mut with_extra = valid_base.clone();
        with_extra["evil_extra"] = json!(true);
        let unk = client.call(method, with_extra).await;
        assert_eq!(
            unk.code,
            ResponseCode::InvalidArgument,
            "deny_unknown failed for {method}"
        );

        let mut untrusted = valid_base;
        untrusted["trust"] = json!("untrusted_external");
        let rej = client.call(method, untrusted).await;
        assert_eq!(
            rej.code,
            ResponseCode::Unauthorized,
            "untrusted_external failed for {method}"
        );
    }
    let trim_bad = client
        .call("health.failover_status", json!({ "group": " pool-hk " }))
        .await;
    assert_eq!(trim_bad.code, ResponseCode::InvalidArgument);

    let ai_set = client
        .call(
            "sub.schedule_set",
            json!({ "sub_id": "x", "actor_kind": "ai" }),
        )
        .await;
    assert_eq!(ai_set.code, ResponseCode::Unauthorized);

    let ai_tick = client
        .call("sub.schedule_tick", json!({ "actor_kind": "ai" }))
        .await;
    assert_eq!(ai_tick.code, ResponseCode::Unauthorized);
}
