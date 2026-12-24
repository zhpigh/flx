//! Isolated `0600` UDS daemon & real loopback TCP/HTTP/CONNECT/UDP helpers for Wave 86A E2E.

use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use flx_daemon::{DaemonClient, DaemonConfig, DaemonHandle, start_daemon};
use tokio::io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::task::JoinHandle;

pub fn unique_tmp_dir(tag: &str) -> PathBuf {
    let dir = PathBuf::from(format!(
        "/tmp/flx-w86a-{tag}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

pub async fn spawn_isolated_daemon(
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
    assert!(!handle.runtime.allow_loopback_sub_fetch());
    let token = fs::read_to_string(&tok_file).unwrap().trim().to_string();
    let client = DaemonClient::new(&sock, token, Some("en".into()));
    (dir, handle, client)
}

pub async fn spawn_http_sub_server(body: String) -> (SocketAddr, JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            let b = body.clone();
            tokio::spawn(async move {
                let mut req = [0u8; 2048];
                let _ = s.read(&mut req).await;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nSubscription-Userinfo: upload=1024; download=2048; total=1048576; expire=2000000000\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}",
                    b.len()
                );
                let _ = s.write_all(resp.as_bytes()).await;
            });
        }
    });
    (addr, task)
}

pub async fn read_http_head(stream: &mut TcpStream) -> Option<String> {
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

pub async fn spawn_real_http_target() -> (SocketAddr, Arc<AtomicUsize>, JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let hc = Arc::clone(&hits);
    let task = tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            let h = Arc::clone(&hc);
            tokio::spawn(async move {
                let Some(head) = read_http_head(&mut s).await else {
                    return;
                };
                let path = head
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                h.fetch_add(1, Ordering::Relaxed);
                let body = format!("OK:{path}");
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = s.write_all(resp.as_bytes()).await;
            });
        }
    });
    (addr, hits, task)
}

pub async fn spawn_real_echo_target() -> (SocketAddr, JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 512];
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

pub async fn spawn_real_connect_hop(
    allowed_ports: Vec<u16>,
) -> (SocketAddr, Arc<AtomicUsize>, JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let hc = Arc::clone(&hits);
    let task = tokio::spawn(async move {
        while let Ok((mut client, _)) = listener.accept().await {
            let h = Arc::clone(&hc);
            let ports = allowed_ports.clone();
            tokio::spawn(async move {
                let Some(head) = read_http_head(&mut client).await else {
                    return;
                };
                let mut parts = head.lines().next().unwrap_or("").split_whitespace();
                let (Some(method), Some(auth)) = (parts.next(), parts.next()) else {
                    return;
                };
                let port = auth
                    .rsplit_once(':')
                    .and_then(|(_, p)| p.parse::<u16>().ok());
                if !method.eq_ignore_ascii_case("CONNECT")
                    || port.is_none_or(|p| !ports.contains(&p))
                {
                    let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
                    return;
                }
                let Ok(mut up) = TcpStream::connect(("127.0.0.1", port.unwrap())).await else {
                    let _ = client.write_all(b"HTTP/1.1 502 Bad Gateway\r\n\r\n").await;
                    return;
                };
                h.fetch_add(1, Ordering::Relaxed);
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
    (addr, hits, task)
}

pub async fn http_get_via_mixed(mixed: SocketAddr, host: &str, port: u16, path: &str) -> String {
    let mut s = TcpStream::connect(mixed).await.unwrap();
    let req = format!(
        "GET http://{host}:{port}{path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n"
    );
    s.write_all(req.as_bytes()).await.unwrap();
    let mut out = Vec::new();
    s.read_to_end(&mut out).await.unwrap();
    String::from_utf8_lossy(&out).into_owned()
}

pub async fn open_connect_stream(mixed: SocketAddr, host: &str, port: u16) -> (String, TcpStream) {
    let mut s = TcpStream::connect(mixed).await.unwrap();
    let req = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n");
    s.write_all(req.as_bytes()).await.unwrap();
    let head = read_http_head(&mut s).await.unwrap_or_default();
    (head, s)
}

pub struct ToggleableUdpPath {
    pub entry_addr: SocketAddr,
    blackhole: Arc<AtomicBool>,
    task: JoinHandle<()>,
}

impl ToggleableUdpPath {
    pub async fn start_loopback(peer_addr: SocketAddr, delay_ms: u64) -> Self {
        let front = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let back = Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap());
        let entry_addr = front.local_addr().unwrap();
        let blackhole = Arc::new(AtomicBool::new(false));
        let (f, b, bh) = (
            Arc::clone(&front),
            Arc::clone(&back),
            Arc::clone(&blackhole),
        );
        let task = tokio::spawn(async move {
            let mut client: Option<SocketAddr> = None;
            let (mut fb, mut bb) = ([0u8; 4096], [0u8; 4096]);
            loop {
                tokio::select! {
                    r = f.recv_from(&mut fb) => {
                        let Ok((n, src)) = r else { break };
                        client = Some(src);
                        if !bh.load(Ordering::Acquire) {
                            let (pkt, bk, bh2) = (fb[..n].to_vec(), Arc::clone(&b), Arc::clone(&bh));
                            tokio::spawn(async move {
                                if delay_ms > 0 { tokio::time::sleep(Duration::from_millis(delay_ms)).await; }
                                if !bh2.load(Ordering::Acquire) { let _ = bk.send_to(&pkt, peer_addr).await; }
                            });
                        }
                    }
                    r = b.recv_from(&mut bb) => {
                        let Ok((n, _)) = r else { break };
                        if let Some(dst) = client && !bh.load(Ordering::Acquire) {
                            let (pkt, fr, bh2) = (bb[..n].to_vec(), Arc::clone(&f), Arc::clone(&bh));
                            tokio::spawn(async move {
                                if delay_ms > 0 { tokio::time::sleep(Duration::from_millis(delay_ms)).await; }
                                if !bh2.load(Ordering::Acquire) { let _ = fr.send_to(&pkt, dst).await; }
                            });
                        }
                    }
                }
            }
        });
        Self {
            entry_addr,
            blackhole,
            task,
        }
    }

    pub fn set_blackhole(&self, drop_all: bool) {
        self.blackhole.store(drop_all, Ordering::Release);
    }
}

impl Drop for ToggleableUdpPath {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub async fn wait_until<F, Fut>(max_wait: Duration, mut pred: F) -> bool
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let deadline = Instant::now() + max_wait;
    while Instant::now() < deadline {
        if pred().await {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(12)).await;
    }
    false
}
