//! Zero-mock local HTTP ETag/304 provider server, real SOCKS5/HTTP CONNECT jump hops,
//! TCP echo server, and isolated `flx-daemon` launcher for Wave 89A E2E tests.

use std::collections::HashMap;
use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use flx_daemon::link_core::LinkCoreClient;
use flx_daemon::{DaemonConfig, DaemonHandle, start_daemon};
use tokio::io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

#[derive(Clone)]
pub struct RoutePayload {
    pub status_override: Option<&'static str>,
    pub etag: String,
    pub body: Vec<u8>,
}

pub struct EtagProviderServer {
    pub addr: SocketAddr,
    pub routes: Arc<Mutex<HashMap<String, RoutePayload>>>,
    pub hits_200: Arc<AtomicUsize>,
    pub hits_304: Arc<AtomicUsize>,
    pub hits_err: Arc<AtomicUsize>,
    pub seen_if_none_match: Arc<Mutex<Vec<String>>>,
    pub task: JoinHandle<()>,
}

impl EtagProviderServer {
    pub fn set_route(&self, path: &str, etag: &str, body: &[u8]) {
        self.routes.lock().unwrap().insert(
            path.to_string(),
            RoutePayload {
                status_override: None,
                etag: etag.to_string(),
                body: body.to_vec(),
            },
        );
    }

    pub fn set_error_route(&self, path: &str, status: &'static str, body: &[u8]) {
        self.routes.lock().unwrap().insert(
            path.to_string(),
            RoutePayload {
                status_override: Some(status),
                etag: String::new(),
                body: body.to_vec(),
            },
        );
    }
}

pub async fn spawn_etag_provider_server() -> EtagProviderServer {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let routes = Arc::new(Mutex::new(HashMap::<String, RoutePayload>::new()));
    let hits_200 = Arc::new(AtomicUsize::new(0));
    let hits_304 = Arc::new(AtomicUsize::new(0));
    let hits_err = Arc::new(AtomicUsize::new(0));
    let seen_inm = Arc::new(Mutex::new(Vec::<String>::new()));

    let (r_c, h200, h304, herr, inm_c) = (
        Arc::clone(&routes),
        Arc::clone(&hits_200),
        Arc::clone(&hits_304),
        Arc::clone(&hits_err),
        Arc::clone(&seen_inm),
    );
    let task = tokio::spawn(async move {
        while let Ok((mut sock, _)) = listener.accept().await {
            let (routes, h200, h304, herr, inm_c) = (
                Arc::clone(&r_c),
                Arc::clone(&h200),
                Arc::clone(&h304),
                Arc::clone(&herr),
                Arc::clone(&inm_c),
            );
            tokio::spawn(async move {
                let mut req = [0u8; 4096];
                let Ok(Ok(n)) =
                    tokio::time::timeout(Duration::from_secs(2), sock.read(&mut req)).await
                else {
                    return;
                };
                if n == 0 {
                    return;
                }
                let text = String::from_utf8_lossy(&req[..n]);
                let first = text.lines().next().unwrap_or("");
                let raw_target = first.split_whitespace().nth(1).unwrap_or("/");
                let path = raw_target.split('?').next().unwrap_or("/");
                let inm = text.lines().skip(1).find_map(|line| {
                    let (k, v) = line.split_once(':')?;
                    k.trim()
                        .eq_ignore_ascii_case("if-none-match")
                        .then(|| v.trim().to_string())
                });
                if let Some(ref val) = inm {
                    inm_c.lock().unwrap().push(val.clone());
                }
                let route_opt = routes.lock().unwrap().get(path).cloned();
                let Some(route) = route_opt else {
                    herr.fetch_add(1, Ordering::Relaxed);
                    let _ = sock
                        .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                        .await;
                    return;
                };
                if let Some(err_status) = route.status_override {
                    herr.fetch_add(1, Ordering::Relaxed);
                    let hdr = format!(
                        "HTTP/1.1 {err_status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        route.body.len()
                    );
                    let _ = sock.write_all(hdr.as_bytes()).await;
                    let _ = sock.write_all(&route.body).await;
                    return;
                }
                if inm.as_deref() == Some(route.etag.as_str()) {
                    h304.fetch_add(1, Ordering::Relaxed);
                    let hdr = format!(
                        "HTTP/1.1 304 Not Modified\r\nETag: {}\r\nConnection: close\r\n\r\n",
                        route.etag
                    );
                    let _ = sock.write_all(hdr.as_bytes()).await;
                    return;
                }
                h200.fetch_add(1, Ordering::Relaxed);
                let hdr = format!(
                    "HTTP/1.1 200 OK\r\nETag: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    route.etag,
                    route.body.len()
                );
                let _ = sock.write_all(hdr.as_bytes()).await;
                let _ = sock.write_all(&route.body).await;
            });
        }
    });

    EtagProviderServer {
        addr,
        routes,
        hits_200,
        hits_304,
        hits_err,
        seen_if_none_match: seen_inm,
        task,
    }
}

pub struct HopTelemetry {
    pub addr: SocketAddr,
    pub hits: Arc<AtomicUsize>,
    pub forwarded_targets: Arc<Mutex<Vec<String>>>,
    pub task: JoinHandle<()>,
}

pub fn unique_tmp_dir(tag: &str) -> PathBuf {
    let dir = PathBuf::from(format!(
        "/tmp/flx-w89a-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

pub async fn spawn_daemon(tag: &str) -> (DaemonHandle, LinkCoreClient, PathBuf) {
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
    let link = LinkCoreClient::new(&sock, token, Some("en".into()));
    (handle, link, dir)
}

pub async fn spawn_real_echo_server() -> (SocketAddr, Arc<AtomicUsize>, JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_c = Arc::clone(&hits);
    let task = tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            hits_c.fetch_add(1, Ordering::Relaxed);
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
    (addr, hits, task)
}

pub async fn spawn_real_socks5_hop(bind_ip: IpAddr) -> HopTelemetry {
    let listener = TcpListener::bind(SocketAddr::new(bind_ip, 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let targets = Arc::new(Mutex::new(Vec::new()));
    let (h_c, t_c) = (Arc::clone(&hits), Arc::clone(&targets));
    let task = tokio::spawn(async move {
        while let Ok((mut client, _)) = listener.accept().await {
            let (h, t) = (Arc::clone(&h_c), Arc::clone(&t_c));
            tokio::spawn(async move {
                let mut greet = [0u8; 2];
                if client.read_exact(&mut greet).await.is_err() || greet[0] != 0x05 {
                    return;
                }
                let mut methods = vec![0u8; greet[1] as usize];
                if client.read_exact(&mut methods).await.is_err()
                    || client.write_all(&[0x05, 0x00]).await.is_err()
                {
                    return;
                }
                let mut req = [0u8; 4];
                if client.read_exact(&mut req).await.is_err() || req[0] != 0x05 || req[1] != 0x01 {
                    return;
                }
                let dest = match req[3] {
                    0x01 => {
                        let (mut ip, mut port) = ([0u8; 4], [0u8; 2]);
                        if client.read_exact(&mut ip).await.is_err()
                            || client.read_exact(&mut port).await.is_err()
                        {
                            return;
                        }
                        SocketAddr::new(IpAddr::V4(Ipv4Addr::from(ip)), u16::from_be_bytes(port))
                            .to_string()
                    }
                    0x04 => {
                        let (mut ip, mut port) = ([0u8; 16], [0u8; 2]);
                        if client.read_exact(&mut ip).await.is_err()
                            || client.read_exact(&mut port).await.is_err()
                        {
                            return;
                        }
                        SocketAddr::new(IpAddr::V6(Ipv6Addr::from(ip)), u16::from_be_bytes(port))
                            .to_string()
                    }
                    0x03 => {
                        let mut len = [0u8; 1];
                        if client.read_exact(&mut len).await.is_err() {
                            return;
                        }
                        let (mut dom, mut port) = (vec![0u8; len[0] as usize], [0u8; 2]);
                        if client.read_exact(&mut dom).await.is_err()
                            || client.read_exact(&mut port).await.is_err()
                        {
                            return;
                        }
                        format!(
                            "{}:{}",
                            String::from_utf8_lossy(&dom),
                            u16::from_be_bytes(port)
                        )
                    }
                    _ => return,
                };
                let Ok(mut up) = TcpStream::connect(&dest).await else {
                    let _ = client
                        .write_all(&[0x05, 0x05, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                        .await;
                    return;
                };
                h.fetch_add(1, Ordering::Relaxed);
                t.lock().unwrap().push(dest);
                if client
                    .write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 0])
                    .await
                    .is_ok()
                {
                    let _ = copy_bidirectional(&mut client, &mut up).await;
                }
            });
        }
    });
    HopTelemetry {
        addr,
        hits,
        forwarded_targets: targets,
        task,
    }
}

pub async fn spawn_real_http_connect_hop(bind_ip: IpAddr) -> HopTelemetry {
    let listener = TcpListener::bind(SocketAddr::new(bind_ip, 0))
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let targets = Arc::new(Mutex::new(Vec::new()));
    let (h_c, t_c) = (Arc::clone(&hits), Arc::clone(&targets));
    let task = tokio::spawn(async move {
        while let Ok((mut client, _)) = listener.accept().await {
            let (h, t) = (Arc::clone(&h_c), Arc::clone(&t_c));
            tokio::spawn(async move {
                let (mut buf, mut b) = (Vec::with_capacity(256), [0u8; 1]);
                while buf.len() < 4096 {
                    if client.read_exact(&mut b).await.is_err() {
                        return;
                    }
                    buf.push(b[0]);
                    if buf.ends_with(b"\r\n\r\n") {
                        break;
                    }
                }
                let head = String::from_utf8_lossy(&buf);
                let mut parts = head.lines().next().unwrap_or("").split_whitespace();
                let (Some("CONNECT"), Some(authority)) = (parts.next(), parts.next()) else {
                    let _ = client.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n").await;
                    return;
                };
                let Ok(mut up) = TcpStream::connect(authority).await else {
                    let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
                    return;
                };
                h.fetch_add(1, Ordering::Relaxed);
                t.lock().unwrap().push(authority.to_string());
                if client
                    .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                    .await
                    .is_ok()
                {
                    let _ = copy_bidirectional(&mut client, &mut up).await;
                }
            });
        }
    });
    HopTelemetry {
        addr,
        hits,
        forwarded_targets: targets,
        task,
    }
}
