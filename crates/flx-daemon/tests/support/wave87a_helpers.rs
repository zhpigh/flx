//! Zero-mock loopback test harness for Wave 87A 5D routing, M:N multi-exit, Geo hot-reload,
//! and `.flx` MagicDNS cross-circle isolation E2E.

use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_core::Actor;
use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

pub fn unique_tmp_dir(tag: &str) -> PathBuf {
    let dir = PathBuf::from(format!(
        "/tmp/flx-w87a-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

pub async fn spawn_w87a_daemon(
    tag: &str,
    with_mixed: bool,
) -> (PathBuf, DaemonHandle, DaemonClient) {
    let dir = unique_tmp_dir(tag);
    let sock = dir.join("flx.sock");
    let tok_file = dir.join("flx.token");
    let handle = start_daemon(DaemonConfig {
        socket_path: sock.clone(),
        token_file: tok_file.clone(),
        profile_path: Some(dir.join("profile.json")),
        confirm_window: Duration::from_secs(10),
        token_ttl: Duration::from_secs(600),
        mixed_listen_addr: with_mixed
            .then_some(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)),
    })
    .await
    .unwrap();
    let token = fs::read_to_string(&tok_file).unwrap().trim().to_string();
    let client = DaemonClient::new(&sock, token, Some("en".into()));
    (dir, handle, client)
}

async fn read_http_head(stream: &mut TcpStream) -> Option<String> {
    let mut buf = Vec::with_capacity(512);
    let mut b = [0u8; 1];
    while buf.len() < 8192 {
        match stream.read(&mut b).await {
            Ok(0) | Err(_) => return None,
            Ok(_) => {
                buf.push(b[0]);
                if buf.ends_with(b"\r\n\r\n") {
                    return Some(String::from_utf8_lossy(&buf).into_owned());
                }
            }
        }
    }
    None
}

/// Real loopback HTTP + interactive line-echo target server bound strictly to `127.0.0.1:0`.
pub async fn spawn_dual_target() -> (SocketAddr, Arc<AtomicUsize>, JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_c = Arc::clone(&hits);
    let task = tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            let h = Arc::clone(&hits_c);
            tokio::spawn(async move {
                let mut peek = [0u8; 5];
                let Ok(n) = s.peek(&mut peek).await else {
                    return;
                };
                if n >= 5 && &peek == b"ECHO:" {
                    h.fetch_add(1, Ordering::Relaxed);
                    let (r, mut w) = s.into_split();
                    let mut lines = BufReader::new(r).lines();
                    while let Ok(Some(line)) = lines.next_line().await {
                        let body = line.strip_prefix("ECHO:").unwrap_or(&line);
                        if w.write_all(format!("PONG:{body}\n").as_bytes())
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                    return;
                }
                let Some(head) = read_http_head(&mut s).await else {
                    return;
                };
                let path = head
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                h.fetch_add(1, Ordering::Relaxed);
                let body = format!("TARGET_OK:{path}");
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = s.write_all(resp.as_bytes()).await;
                let _ = s.shutdown().await;
            });
        }
    });
    (addr, hits, task)
}

/// Real loopback HTTP CONNECT upstream hop bound strictly to `127.0.0.1:0`.
pub async fn spawn_upstream_hop(
    target_addr: SocketAddr,
) -> (SocketAddr, Arc<AtomicUsize>, JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_c = Arc::clone(&hits);
    let task = tokio::spawn(async move {
        while let Ok((mut client, _)) = listener.accept().await {
            let h = Arc::clone(&hits_c);
            tokio::spawn(async move {
                let Some(head) = read_http_head(&mut client).await else {
                    return;
                };
                let mut parts = head.lines().next().unwrap_or("").split_whitespace();
                let (Some(method), Some(authority)) = (parts.next(), parts.next()) else {
                    return;
                };
                if !method.eq_ignore_ascii_case("CONNECT") {
                    let _ = client
                        .write_all(b"HTTP/1.1 405 Method Not Allowed\r\n\r\n")
                        .await;
                    return;
                }
                let req_port = authority
                    .rsplit_once(':')
                    .and_then(|(_, p)| p.parse::<u16>().ok());
                if req_port != Some(target_addr.port()) {
                    let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
                    return;
                }
                let Ok(mut upstream) = TcpStream::connect(target_addr).await else {
                    let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
                    return;
                };
                h.fetch_add(1, Ordering::Relaxed);
                if client
                    .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                    .await
                    .is_err()
                {
                    return;
                }
                let _ = copy_bidirectional(&mut client, &mut upstream).await;
            });
        }
    });
    (addr, hits, task)
}

pub async fn spawn_geo_http_server(status: &'static str, body: Arc<Vec<u8>>) -> SocketAddr {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        for _ in 0..4 {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let body = Arc::clone(&body);
            tokio::spawn(async move {
                let mut req = [0u8; 2048];
                let _ = tokio::time::timeout(Duration::from_secs(2), sock.read(&mut req)).await;
                let hdr = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = sock.write_all(hdr.as_bytes()).await;
                let _ = sock.write_all(&body).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    addr
}

pub async fn http_get_via_mixed(mixed: SocketAddr, host: &str, port: u16, path: &str) -> String {
    let mut stream = TcpStream::connect(mixed).await.unwrap();
    let req = format!(
        "GET http://{host}:{port}{path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut resp = Vec::new();
    stream.read_to_end(&mut resp).await.unwrap();
    String::from_utf8_lossy(&resp).into_owned()
}

pub async fn open_connect_tunnel(mixed: SocketAddr, host: &str, port: u16) -> TcpStream {
    let mut stream = TcpStream::connect(mixed).await.unwrap();
    let req = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n");
    stream.write_all(req.as_bytes()).await.unwrap();
    let head = read_http_head(&mut stream).await.unwrap_or_default();
    assert!(
        head.starts_with("HTTP/1.1 200"),
        "CONNECT {host}:{port} failed: {head}"
    );
    stream
}

pub async fn echo_line(stream: &mut TcpStream, msg: &str) -> Option<String> {
    if stream
        .write_all(format!("ECHO:{msg}\n").as_bytes())
        .await
        .is_err()
    {
        return None;
    }
    let mut buf = Vec::new();
    let mut b = [0u8; 1];
    loop {
        match tokio::time::timeout(Duration::from_secs(2), stream.read(&mut b)).await {
            Ok(Ok(0)) | Ok(Err(_)) | Err(_) => return None,
            Ok(Ok(_)) => {
                if b[0] == b'\n' {
                    return Some(String::from_utf8_lossy(&buf).into_owned());
                }
                buf.push(b[0]);
            }
        }
    }
}

pub async fn seed_circle_peer(
    handle: &DaemonHandle,
    circle_id: &str,
    peer_id: &str,
    device_name: &str,
) -> (String, Ipv4Addr) {
    let owner = Actor::Human("owner".into());
    let mut c = handle.runtime.wave31.circles.write().await;
    if c.get_circle(circle_id).is_none() {
        c.create_circle(circle_id, circle_id, &owner).unwrap();
    }
    let peer = c.add_peer(circle_id, peer_id, device_name, &owner).unwrap();
    (peer.fqdn, peer.virtual_ip)
}

pub async fn upsert_rule(
    client: &DaemonClient,
    id: &str,
    condition: Value,
    outbound: &str,
) -> flx_i18n::ResponseEnvelope {
    client
        .call(
            "rules.set",
            json!({
                "actor_kind": "human",
                "actor_id": "owner",
                "action": "upsert",
                "id": id,
                "condition": condition,
                "outbound": outbound,
                "enabled": true,
            }),
        )
        .await
}
